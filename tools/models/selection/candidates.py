"""Run ONNX token-classification candidates on a corpus and write their spans.

Usage: python3 candidates.py MODEL_DIR THRESHOLD < ner.jsonl > spans.jsonl
       python3 candidates.py MODEL_DIR speed TEXT_FILE
MODEL_DIR holds one .onnx file, config.json and tokenizer.json.
A word is sensitive when one of its pieces has P(entity) >= THRESHOLD, where
P(entity) sums the labels that mean person, organisation or place.
"""

import glob
import json
import resource
import sys
import time

import numpy as np
import onnxruntime
from tokenizers import Tokenizer

KINDS = {
    "PERSON": ("PER", "GIVEN_NAME", "SURNAME", "PERSON_NAME", "PERSON_ALIAS"),
    "ORGANIZATION": ("ORG", "ORGANIZATION_NAME", "PROPER_NAME"),
    "LOCATION": ("LOC", "CITY", "STATE", "STREET_NAME", "BUILDING_NUMBER", "POSTAL_ADDRESS", "LOCATION"),
}
WINDOW, OVERLAP = 256, 32


class Model:
    def __init__(self, directory, threads=3):
        options = onnxruntime.SessionOptions()
        options.intra_op_num_threads = threads
        self.session = onnxruntime.InferenceSession(glob.glob(directory + "/*.onnx")[0], options)
        self.inputs = {i.name for i in self.session.get_inputs()}
        self.tokenizer = Tokenizer.from_file(directory + "/tokenizer.json")
        self.tokenizer.no_truncation()
        self.tokenizer.no_padding()
        with open(directory + "/config.json") as f:
            labels = json.load(f)["id2label"]
        self.kind = [None] * len(labels)
        for i, label in labels.items():
            for kind, names in KINDS.items():
                if label[2:] in names:
                    self.kind[int(i)] = kind

    def run(self, rows):
        size = max(map(len, rows))
        ids = np.zeros((len(rows), size), np.int64)
        mask = np.zeros_like(ids)
        for i, row in enumerate(rows):
            ids[i, :len(row)] = row
            mask[i, :len(row)] = 1
        feed = {"input_ids": ids, "attention_mask": mask, "token_type_ids": np.zeros_like(ids)}
        logits = self.session.run(None, {k: v for k, v in feed.items() if k in self.inputs})[0]
        e = np.exp(logits - logits.max(-1, keepdims=True))
        return e / e.sum(-1, keepdims=True)

    def predict(self, text, threshold):
        encoding = self.tokenizer.encode(text)
        first, last = encoding.ids[0], encoding.ids[-1]
        ids, offsets = encoding.ids[1:-1], encoding.offsets[1:-1]
        scores = {k: np.zeros(len(ids)) for k in KINDS}
        windows = list(range(0, max(1, len(ids)), WINDOW - OVERLAP))
        for b in range(0, len(windows), 8):
            batch = windows[b:b + 8]
            probs = self.run([[first, *ids[s:s + WINDOW], last] for s in batch])
            for row, s in zip(probs, batch):
                n = len(ids[s:s + WINDOW])
                for kind in KINDS:
                    columns = [i for i, k in enumerate(self.kind) if k == kind]
                    if columns:
                        p = row[1:1 + n, columns].sum(-1)
                        scores[kind][s:s + n] = np.maximum(scores[kind][s:s + n], p)
        total = sum(scores.values())
        spans = []
        for i, (start, end) in enumerate(offsets):
            while start < end and text[start].isspace():
                start += 1
            if start == end or total[i] < threshold:
                continue
            while start > 0 and text[start - 1].isalnum() and text[start].isalnum():
                start -= 1
            while end < len(text) and text[end].isalnum() and text[end - 1].isalnum():
                end += 1
            kind = max(KINDS, key=lambda k: scores[k][i])
            spans.append([start, end, kind])
        return spans


def main():
    model = Model(sys.argv[1])
    if sys.argv[2] == "speed":
        with open(sys.argv[3]) as f:
            text = f.read()
        model.predict(text[:2000], 0.5)
        start = time.perf_counter()
        model.predict(text, 0.5)
        rate = len(text.encode()) / 1000 / (time.perf_counter() - start)
        prompt = text[:120]
        start = time.perf_counter()
        for _ in range(30):
            model.predict(prompt, 0.5)
        latency = (time.perf_counter() - start) / 30 * 1000
        rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024
        print(f"{sys.argv[1]:<24} {rate:6.1f} KB/s  {latency:6.1f} ms/prompt  {rss:6.0f} MB peak RSS")
        return
    for line in sys.stdin:
        case = json.loads(line)
        print(json.dumps({"id": case["id"], "spans": model.predict(case["text"], float(sys.argv[2]))}))


if __name__ == "__main__":
    main()
