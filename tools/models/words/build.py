"""Builds crates/tv-engine/src/words.txt: ordinary words, seen in lowercase.

    python build.py FR.parquet EN.parquet > words.txt

Input: the FineWeb-2 (French) and FineWeb (English) extracts described in
tools/models/THIRD_PARTY.md, both ODC-By 1.0. A word is kept when the web
writes it in lowercase most of the time, so first names, surnames and places
are left out even when they are frequent.
"""

import re
import sys
from collections import Counter

import pyarrow.parquet as parquet

WORD = re.compile(r"[^\W\d_]+(?:-[^\W\d_]+)*")
LEAST_SEEN = 8
LOWERCASE_SHARE = 0.75

lower, upper = Counter(), Counter()
for path in sys.argv[1:]:
    for batch in parquet.ParquetFile(path).iter_batches(columns=["text"]):
        for text in batch.column(0).to_pylist():
            for match in WORD.finditer(text):
                word = match[0]
                if not 3 <= len(word) <= 20:
                    continue
                if word.islower():
                    lower[word] += 1
                elif word.istitle():
                    # A capital after a full stop says nothing.
                    before = text[max(0, match.start() - 2) : match.start()]
                    if before[-1:] == " " and (before[:1].islower() or before[:1] == ","):
                        upper[word.lower()] += 1
kept = [w for w, n in lower.items() if n >= LEAST_SEEN and n >= LOWERCASE_SHARE * (n + upper[w])]
print("\n".join(sorted(kept, key=lambda word: word.encode())))
