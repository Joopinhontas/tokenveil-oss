"""Label raw text with the teachers: python3 label.py MODEL_DIR... < raw.jsonl > labelled.jsonl

Adds `words`: [start, end, p(person), p(organisation), p(place)] for every word
with a non-negligible probability, averaged over the teachers.
"""

import json
import os
import re
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "selection"))
from candidates import KINDS, Model  # noqa: E402

WORD = re.compile(r"\w+")
BATCH = 16


def label(model, texts):
    """Per text: {word start: probabilities}, the mean over the word's pieces."""
    encodings = model.tokenizer.encode_batch(texts)
    columns = [[i for i, k in enumerate(model.kind) if k == kind] for kind in KINDS]
    probabilities = model.run([e.ids[:512] for e in encodings])
    result = []
    for text, encoding, p in zip(texts, encodings, probabilities):
        p = np.stack([p[:, c].sum(-1) for c in columns], -1)
        words = list(WORD.finditer(text))
        sums, counts, w = np.zeros((len(words), 3)), np.zeros(len(words)), 0
        for i, (start, end) in enumerate(encoding.offsets[:512]):
            while start < end and text[start].isspace():
                start += 1
            if start >= end:
                continue
            while w < len(words) and words[w].end() <= start:
                w += 1
            if w < len(words) and words[w].start() < end:
                sums[w] += p[i]
                counts[w] += 1
        result.append(sums / np.maximum(counts, 1)[:, None])
    return result


def main():
    models = [Model(d, int(os.environ.get("THREADS", "3"))) for d in sys.argv[1:]]
    cases = [json.loads(line) for line in sys.stdin]
    cases.sort(key=lambda c: len(c["text"]))
    for b in range(0, len(cases), BATCH):
        batch = cases[b:b + BATCH]
        texts = [c["text"] for c in batch]
        outputs = [label(m, texts) for m in models]
        for i, case in enumerate(batch):
            mean = sum(o[i] for o in outputs) / len(models)
            case["words"] = [[m.start(), m.end(), *(round(float(v), 3) for v in p)]
                             for m, p in zip(WORD.finditer(case["text"]), mean) if p.sum() > 0.02]
            sys.stdout.write(json.dumps(case, ensure_ascii=False) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
