"""Score predicted spans: python3 score.py corpus.jsonl name=spans.jsonl ...

leak: share of sensitive occurrences with at least one letter or digit left in
clear. safe: share of safe fragments touched. chars: share of the non-sensitive
characters that were masked.
"""

import collections
import json
import sys


def occurrences(text, value):
    start = text.find(value)
    while start >= 0:
        end = start + len(value)
        joined = (start and text[start - 1].isalnum()) or (end < len(text) and text[end].isalnum())
        if not joined:
            yield start, end
        start = text.find(value, start + 1)


def score(cases, predictions):
    rows = collections.defaultdict(lambda: [0] * 6)
    failures = []
    for case in cases:
        text = case["text"]
        masked = [False] * len(text)
        for start, end, *_ in predictions[case["id"]]:
            masked[start:end] = [True] * (end - start)
        gold = [False] * len(text)
        keys = (case["category"], case["lang"] + " total", "total")
        for value in case["sensitive"]:
            for start, end in occurrences(text, value):
                gold[start:end] = [True] * (end - start)
                leak = any(c.isalnum() and not m for c, m in zip(text[start:end], masked[start:end]))
                if leak:
                    failures.append((case["category"], "leak", value, text))
                for key in keys:
                    rows[key][0] += 1
                    rows[key][1] += leak
        for value in case["safe"]:
            start = text.find(value)
            touched = start >= 0 and any(masked[start:start + len(value)])
            if touched:
                failures.append((case["category"], "over", value, text))
            for key in keys:
                rows[key][2] += 1
                rows[key][3] += touched
        for c, m, g in zip(text, masked, gold):
            if c.isalnum() and not g:
                for key in keys:
                    rows[key][4] += 1
                    rows[key][5] += m
    return rows, failures


def main():
    split = None
    args = sys.argv[1:]
    if args[0].startswith("--split="):
        split = args.pop(0)[8:]
    with open(args[0]) as f:
        cases = [json.loads(line) for line in f]
    cases = [c for c in cases if split in (None, c["split"])]
    tables = []
    for arg in args[1:]:
        name, path = arg.split("=", 1)
        with open(path) as f:
            predictions = {r["id"]: r["spans"] for r in map(json.loads, f)}
        tables.append((name, score(cases, predictions)[0]))
    pct = lambda a, b: f"{100 * a / b:5.1f}" if b else "    -"
    print(f"{'leak / safe / chars %':<16}" + "".join(f"{name:>20}" for name, _ in tables))
    for key in sorted(tables[0][1], key=lambda k: ("total" in k, k)):
        cells = [r[key] for _, r in tables]
        print(f"{key:<16}" + "".join(f"  {pct(c[1], c[0])} {pct(c[3], c[2])} {pct(c[5], c[4])}" for c in cells))


if __name__ == "__main__":
    main()
