"""Run ONNX GLiNER candidates on a corpus, same usage as candidates.py.

Supports the two exported heads: `token_level` (start, end, inside) and
`markerV0` (one score per candidate span).
"""

import glob
import json
import re
import resource
import sys
import time

import numpy as np
import onnxruntime
from tokenizers import Tokenizer

LABELS = {"person": "PERSON", "organization": "ORGANIZATION", "city": "LOCATION"}
WORDS = re.compile(r"\w+(?:[-_]\w+)*|\S")
MAX_WORDS = 150


class Model:
    def __init__(self, directory, threads=3):
        options = onnxruntime.SessionOptions()
        options.intra_op_num_threads = threads
        self.session = onnxruntime.InferenceSession(glob.glob(directory + "/*.onnx")[0], options)
        self.tokenizer = Tokenizer.from_file(directory + "/tokenizer.json")
        self.tokenizer.no_truncation()
        self.tokenizer.no_padding()
        with open(directory + "/gliner_config.json") as f:
            self.config = json.load(f)
        ends = self.tokenizer.encode("a").ids
        self.first, self.last = ends[0], ends[-1]
        self.ent = self.tokenizer.token_to_id("<<ENT>>")
        self.sep = self.tokenizer.token_to_id("<<SEP>>")
        self.prompt = [self.first]
        for label in LABELS:
            self.prompt += [self.ent or self.config["class_token_index"], *self.encode(label)]
        self.prompt.append(self.sep or self.config["class_token_index"] + 1)

    def encode(self, word):
        return self.tokenizer.encode(word, add_special_tokens=False).ids

    def predict(self, text, threshold):
        words = list(WORDS.finditer(text))
        spans = []
        for s in range(0, max(1, len(words)), MAX_WORDS - 20):
            spans += self.window(words[s:s + MAX_WORDS], threshold)
        return spans

    def window(self, words, threshold):
        ids, positions = list(self.prompt), [0] * len(self.prompt)
        for n, word in enumerate(words, 1):
            pieces = self.encode(word[0])
            ids += pieces
            positions += [n] + [0] * (len(pieces) - 1)
        ids.append(self.last)
        positions.append(0)
        count = len(words)
        feed = {"input_ids": np.array([ids]), "attention_mask": np.ones((1, len(ids)), np.int64),
                "words_mask": np.array([positions]), "text_lengths": np.array([[count]])}
        width = self.config["max_width"]
        token_level = self.config["span_mode"] == "token_level"
        if not token_level:
            index = [(i, i + w) for i in range(count) for w in range(width)]
            feed["span_idx"] = np.array([index])
            feed["span_mask"] = np.array([[e < count for _, e in index]])
            feed["span_idx"] *= feed["span_mask"][..., None]
        logits = self.session.run(["logits"], feed)[0]
        scores = 1 / (1 + np.exp(-logits))
        found = []
        names = list(LABELS.values())
        for c, name in enumerate(names):
            if token_level:
                start, end, inside = (scores[0, :, c, k] for k in range(3))
                for i in np.nonzero(start > threshold)[0]:
                    for j in range(i, min(count, i + width)):
                        if inside[j] <= threshold:
                            break
                        if end[j] > threshold:
                            found.append([words[i].start(), words[j].end(), name])
            else:
                for i, w in zip(*np.nonzero(scores[0, :, :, c] > threshold)):
                    if i + w < count:
                        found.append([words[i].start(), words[i + w].end(), name])
        return found


def main():
    model = Model(sys.argv[1])
    if sys.argv[2] == "speed":
        with open(sys.argv[3]) as f:
            text = f.read()[:30000]
        model.predict(text[:2000], 0.5)
        start = time.perf_counter()
        model.predict(text, 0.5)
        rate = len(text.encode()) / 1000 / (time.perf_counter() - start)
        start = time.perf_counter()
        for _ in range(20):
            model.predict(text[:120], 0.5)
        latency = (time.perf_counter() - start) / 20 * 1000
        rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024
        print(f"{sys.argv[1]:<24} {rate:6.1f} KB/s  {latency:6.1f} ms/prompt  {rss:6.0f} MB peak RSS")
        return
    for line in sys.stdin:
        case = json.loads(line)
        print(json.dumps({"id": case["id"], "spans": model.predict(case["text"], float(sys.argv[2]))}))


if __name__ == "__main__":
    main()
