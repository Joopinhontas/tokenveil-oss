"""Collect the raw training text: python3 collect.py DATA_DIR > raw.jsonl

DATA_DIR holds (see README.md for revisions): fr.parquet (FineWeb-2 French),
en.parquet (FineWeb), nemotron.parquet, gretel.parquet. Code and technical
prose come from the sources of open-source packages installed locally.
Output: {domain, lang, text, gold?}, one passage of at most 700 characters per line.
"""

import ast
import glob
import json
import os
import random
import re
import sys

import pyarrow.parquet as pq

BUDGET = {"web_fr": 5_000_000, "web_en": 3_000_000, "pii": 2_000_000, "code": 2_500_000}
GOLD = {
    "PERSON": {"first_name", "last_name", "name"},
    "ORGANIZATION": {"company_name", "company"},
    "LOCATION": {"city", "country", "state", "county", "street_address", "address"},
}
KIND = {label: kind for kind, labels in GOLD.items() for label in labels}


def passages(text, limit=700):
    """Cut on line breaks, never inside a line unless it is longer than limit."""
    block = ""
    for line in text.splitlines(keepends=True):
        while len(line) > limit:
            cut = line.rfind(" ", 0, limit) + 1 or limit
            yield line[:cut]
            line = line[cut:]
        if len(block) + len(line) > limit:
            yield block
            block = ""
        block += line
    if block.strip():
        yield block


def emit(domain, lang, text, gold=None):
    case = {"domain": domain, "lang": lang, "text": text}
    if gold:
        case["gold"] = gold
    sys.stdout.write(json.dumps(case, ensure_ascii=False) + "\n")
    return len(text)


def web(rng, path, domain, lang):
    rows = pq.read_table(path, columns=["text"])["text"].to_pylist()
    rng.shuffle(rows)
    total = 0
    for row in rows:
        chunks = [p for p in passages(row) if len(p) > 80]
        for chunk in rng.sample(chunks, min(3, len(chunks))):
            total += emit(domain, lang, chunk)
        if total > BUDGET[domain]:
            return


def pii(rng, path):
    rows = pq.read_table(path).to_pylist()
    rng.shuffle(rows)
    total = 0
    for row in rows:
        text = row["text"]
        if len(text) > 3000:
            continue
        gold = []
        if "spans" in row:
            gold = [(s["start"], s["end"], KIND[s["label"]]) for s in ast.literal_eval(row["spans"]) if s["label"] in KIND]
        else:
            for entity in ast.literal_eval(row["entities"]):
                kinds = [KIND[t] for t in entity["types"] if t in KIND]
                if kinds:
                    gold += [(m.start(), m.end(), kinds[0]) for m in re.finditer(re.escape(entity["entity"]), text)]
        position = 0
        for chunk in passages(text):
            inside = [(max(s, position) - position, min(e, position + len(chunk)) - position, k)
                      for s, e, k in gold if s < position + len(chunk) and e > position]
            total += emit("pii", "en", chunk, inside)
            position += len(chunk)
        if total > BUDGET["pii"] / 2:
            return


def code(rng):
    home = os.path.expanduser("~")
    files = []
    for pattern in (home + "/.cargo/registry/src/*/*/**/*.rs", home + "/.cargo/registry/src/*/*/*.md",
                    "/usr/lib/python3*/**/*.py", home + "/.nvm/versions/node/*/lib/node_modules/npm/**/*.md",
                    home + "/.nvm/versions/node/*/lib/node_modules/npm/**/*.js",
                    home + "/.cargo/registry/src/*/*/*.toml"):
        found = glob.glob(pattern, recursive=True)
        files += rng.sample(found, min(1200, len(found)))
    rng.shuffle(files)
    total = 0
    for path in files:
        try:
            with open(path, encoding="utf-8") as f:
                chunks = [c for c in passages(f.read(200_000)) if len(c) > 80]
        except (OSError, UnicodeDecodeError):
            continue
        for chunk in rng.sample(chunks, min(2, len(chunks))):
            total += emit("code", "en", chunk)
        if total > BUDGET["code"]:
            return


def main():
    rng = random.Random(7)
    data = sys.argv[1]
    web(rng, data + "/fr.parquet", "web_fr", "fr")
    web(rng, data + "/en.parquet", "web_en", "en")
    pii(rng, data + "/nemotron.parquet")
    pii(rng, data + "/gretel.parquet")
    code(rng)


if __name__ == "__main__":
    main()
