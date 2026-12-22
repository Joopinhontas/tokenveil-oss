"""Train the NER student: python3 train.py BASE_DIR LABELLED.jsonl OUT_DIR

BASE_DIR is intfloat/multilingual-e5-small. The student keeps LAYERS of its 12
blocks and only the vocabulary the corpus needs. Classes: outside, person,
organisation, place, predicted on every piece of every word.

Environment: EPOCHS, LAYERS (comma separated), THREADS, SYNTH (passages per epoch).
"""

import collections
import json
import os
import random
import re
import sys
import time

import torch
from tokenizers import Tokenizer
from torch import nn
from transformers import BertConfig, BertModel

from synth import Synth

WORD = re.compile(r"\w+")
MAX_TOKENS = 256
BATCH_TOKENS = 4096


class Student(nn.Module):
    def __init__(self, config):
        super().__init__()
        self.bert = BertModel(config, add_pooling_layer=False)
        self.head = nn.Linear(config.hidden_size, 4)

    def forward(self, input_ids, attention_mask):
        types = torch.zeros_like(input_ids)
        states = self.bert(input_ids=input_ids, attention_mask=attention_mask, token_type_ids=types)
        return self.head(states.last_hidden_state)


def load(path):
    """Labelled passages as (domain, text, [(start, end, p_person, p_org, p_place)])."""
    passages = []
    with open(path) as f:
        for line in f:
            case = json.loads(line)
            words = {(w[0], w[1]): w[2:] for w in case["words"]}
            if case["domain"] == "code":
                # The teachers call languages, crates and licences organisations:
                # masking those would make code unreadable, so only names count.
                words = {k: [p[0], 0.0, 0.0] for k, p in words.items() if p[0] > 0.5}
            for start, end, kind in case.get("gold", []):
                for m in WORD.finditer(case["text"], start, end):
                    p = words.setdefault((m.start(), m.end()), [0.0, 0.0, 0.0])
                    if sum(p) < 0.8:
                        words[m.start(), m.end()] = [0.9 * (kind == k) for k in ("PERSON", "ORGANIZATION", "LOCATION")]
            passages.append((case["domain"], case["text"], sorted((*k, *p) for k, p in words.items())))
    return passages


def harvest(passages):
    """Names the teachers are sure about, as fillers for synthetic passages."""
    found = [collections.Counter(), collections.Counter(), collections.Counter()]
    for domain, text, words in passages:
        if domain == "code":
            continue
        run = None
        for word in [*words, (len(text) + 9, 0, 0, 0, 0)]:
            kind = next((k for k in range(3) if word[2 + k] > 0.9), None)
            if run and kind == run[2] and text[run[1]:word[0]] in (" ", "-", "'"):
                run[1] = word[1]
                continue
            if run and (run[2] or " " in text[run[0]:run[1]]):
                found[run[2]][text[run[0]:run[1]]] += 1
            run = [word[0], word[1], kind] if kind is not None else None
    keep = lambda c: [v for v in c if 2 < len(v) < 40 and not any(x.isdigit() for x in v) and v[0].isupper()]
    return [keep(c) for c in found]


def augment(rng, synth, domain, text, words):
    """Replace some names, then maybe change the case of the whole passage."""
    if domain != "code" and words and rng.random() < 0.3:
        pieces, moved, cursor, size = [], [], 0, 0
        i = 0
        while i < len(words):
            j = i
            while words[i][2] > 0.8 and j + 1 < len(words) and words[j + 1][2] > 0.8 and text[words[j][1]:words[j + 1][0]] == " ":
                j += 1
            before = text[cursor:words[i][0]]
            pieces.append(before)
            size += len(before)
            if words[i][2] > 0.8 and j > i:
                value = synth.person(rng)
                moved += [(size + m.start(), size + m.end(), 0.95, 0.0, 0.0) for m in WORD.finditer(value)]
            else:
                value = text[words[i][0]:words[j][1]]
                shift = size - words[i][0]
                moved += [(w[0] + shift, w[1] + shift, *w[2:]) for w in words[i:j + 1]]
            pieces.append(value)
            size += len(value)
            cursor = words[j][1]
            i = j + 1
        text, words = "".join(pieces) + text[cursor:], moved
    if domain != "code":
        r = rng.random()
        changed = text.lower() if r < 0.2 else text.upper() if r < 0.32 else text
        if len(changed) == len(text):
            text = changed
    return text, words


def targets(encoding, text, words):
    """Soft labels per piece; pieces without a letter or digit are ignored."""
    ids, rows, weights, w = encoding.ids[:MAX_TOKENS], [], [], 0
    for start, end in encoding.offsets[:MAX_TOKENS]:
        while start < end and text[start].isspace():
            start += 1
        while w < len(words) and words[w][1] <= start:
            w += 1
        p = words[w][2:] if w < len(words) and words[w][0] < end else (0.0, 0.0, 0.0)
        rows.append((max(0.0, 1 - sum(p)), *p))
        weights.append(1.0 if any(c.isalnum() for c in text[start:end]) else 0.0)
    return ids, rows, weights


def epoch(rng, passages, synth, tokenizer, count):
    items = [augment(rng, synth, *p) for p in passages]
    for _ in range(count):
        text, spans = synth.passage(rng)
        r = rng.random()
        changed = text.lower() if r < 0.2 else text.upper() if r < 0.3 else text
        text = changed if len(changed) == len(text) else text
        hard = [(0.97, 0.0, 0.0), (0.0, 0.97, 0.0), (0.0, 0.0, 0.97)]
        items.append((text, [(m.start(), m.end(), *hard[k]) for a, b, k in spans for m in WORD.finditer(text, a, b)]))
    rows = [targets(e, t, w) for e, (t, w) in zip(tokenizer.encode_batch([t for t, _ in items]), items)]
    rows.sort(key=lambda r: len(r[0]) + rng.random() * 20)
    batches, batch = [], []
    for row in rows:
        if batch and (len(batch) + 1) * len(row[0]) > BATCH_TOKENS:
            batches.append(batch)
            batch = []
        batch.append(row)
    batches.append(batch)
    rng.shuffle(batches)
    return batches


def prune(tokenizer_path, passages, synth):
    """Keep the pieces the corpus uses, plus every single character."""
    tokenizer = Tokenizer.from_file(tokenizer_path)
    tokenizer.no_truncation()
    tokenizer.no_padding()
    rng, used = random.Random(3), collections.Counter()
    texts = [t for _, t, _ in passages]
    texts += [t.lower() for t in texts] + [t.upper() for t in texts[::2]]
    for _ in range(60000):
        text = synth.passage(rng)[0]
        texts += [text, text.lower()]
    for i in range(0, len(texts), 1000):
        for e in tokenizer.encode_batch(texts[i:i + 1000]):
            used.update(e.ids)
    state = json.loads(tokenizer.to_str())
    vocab = state["model"]["vocab"]
    special = {t["id"] for t in state["added_tokens"]}
    keep = [i for i, (piece, _) in enumerate(vocab) if i in special or used[i] > 1 or len(piece.strip("▁")) <= 1]
    position = {old: new for new, old in enumerate(keep)}
    state["model"]["vocab"] = [vocab[i] for i in keep]
    state["model"]["unk_id"] = position[state["model"]["unk_id"]]
    for token in state["added_tokens"]:
        token["id"] = position[token["id"]]
    for token in state["post_processor"]["special_tokens"].values():
        token["ids"] = [position[i] for i in token["ids"]]
    return state, keep


def main():
    base, labelled, out = sys.argv[1:4]
    os.makedirs(out, exist_ok=True)
    torch.set_num_threads(int(os.environ.get("THREADS", "4")))
    torch.manual_seed(0)
    rng = random.Random(0)
    passages = load(labelled)
    synth = Synth(*harvest(passages))
    print("fillers", len(synth.people), len(synth.orgs), len(synth.places), flush=True)

    state, keep = prune(base + "/tokenizer.json", passages, synth)
    with open(out + "/tokenizer.json", "w") as f:
        json.dump(state, f, ensure_ascii=False)
    tokenizer = Tokenizer.from_file(out + "/tokenizer.json")

    teacher = BertModel.from_pretrained(base, add_pooling_layer=False)
    layers = [int(i) for i in os.environ.get("LAYERS", "0,2,4,6,8,11").split(",")]
    config = BertConfig.from_pretrained(base, num_hidden_layers=len(layers), vocab_size=len(keep))
    model = Student(config)
    weights = {k: v for k, v in teacher.state_dict().items() if not k.startswith("encoder.layer.")}
    weights["embeddings.word_embeddings.weight"] = weights["embeddings.word_embeddings.weight"][keep]
    for new, old in enumerate(layers):
        for k, v in teacher.encoder.layer[old].state_dict().items():
            weights[f"encoder.layer.{new}.{k}"] = v
    model.bert.load_state_dict(weights)
    config.save_pretrained(out)
    print("vocabulary", len(keep), "parameters", sum(p.numel() for p in model.parameters()), flush=True)

    epochs, count = int(os.environ.get("EPOCHS", "3")), int(os.environ.get("SYNTH", "25000"))
    optimizer = torch.optim.AdamW(model.parameters(), lr=1e-4, weight_decay=0.01)
    steps, total, started = 0, None, time.time()
    for number in range(epochs):
        batches = epoch(rng, passages, synth, tokenizer, count)
        total = total or epochs * len(batches)
        running = 0.0
        for batch in batches:
            size = max(len(r[0]) for r in batch)
            pad = lambda values, fill: [v + [fill] * (size - len(v)) for v in values]
            ids = torch.tensor(pad([r[0] for r in batch], config.pad_token_id))
            gold = torch.tensor(pad([r[1] for r in batch], (1.0, 0.0, 0.0, 0.0)))
            weight = torch.tensor(pad([r[2] for r in batch], 0.0))
            mask = torch.tensor([[1] * len(r[0]) + [0] * (size - len(r[0])) for r in batch])
            progress = steps / total
            rate = min(1.0, steps / 300) * max(0.02, 1 - progress)
            for group in optimizer.param_groups:
                group["lr"] = 1.5e-4 * rate
            loss = -(gold * torch.log_softmax(model(ids, mask), -1)).sum(-1)
            loss = (loss * weight).sum() / weight.sum().clamp(min=1)
            optimizer.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            optimizer.step()
            steps += 1
            running = 0.98 * running + 0.02 * loss.item() if steps > 1 else loss.item()
            if steps % 200 == 0:
                print(f"epoch {number} step {steps}/{total} loss {running:.4f} {time.time() - started:.0f}s", flush=True)
                torch.save(model.state_dict(), out + "/state.pt.tmp")
                os.replace(out + "/state.pt.tmp", out + "/state.pt")
    torch.save(model.state_dict(), out + "/state.pt")


if __name__ == "__main__":
    main()
