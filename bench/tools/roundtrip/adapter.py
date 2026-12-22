"""pii-roundtrip adapter: JSONL on stdin, JSONL on stdout, spans in UTF-8 bytes.

Default Engine() (Models: GLiNER Guard Omni + GLiNER2-PII, rules with checksums), spans of
Engine.spans() = what anonymize() would replace. The tool only knows "ru" and English ("en-GB",
which also covers US formats): every text, French included, goes through "en-GB".
The spans have no score: 1.0.
"""
import json
import sys

from pii_roundtrip import Engine

engine = Engine()


def byte_table(text):
    if text.isascii():
        return None
    table, acc = [0] * (len(text) + 1), 0
    for i, ch in enumerate(text):
        table[i] = acc
        acc += len(ch.encode("utf-8"))
    table[len(text)] = acc
    return table


for line in sys.stdin:
    if not line.strip():
        continue
    rec = json.loads(line)
    text = rec["text"]
    spans = []
    try:
        found = engine.spans(text, "en-GB")
        table = byte_table(text)
        for s in sorted(found, key=lambda s: (s.start, s.end)):
            a, b = (s.start, s.end) if table is None else (table[s.start], table[s.end])
            spans.append([a, b, s.type, 1.0])
    except Exception as exc:
        print(f"erreur id={rec.get('id')}: {type(exc).__name__}: {str(exc)[:80]}", file=sys.stderr)
    sys.stdout.write(json.dumps({"id": rec["id"], "mapping": {}, "output": text, "spans": spans},
                                ensure_ascii=False) + "\n")
    sys.stdout.flush()
