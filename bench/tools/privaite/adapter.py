"""PrivAiTe adapter: JSONL on stdin, JSONL on stdout, spans in UTF-8 bytes.

PIIEngine loaded with the `pii` section of the shipped config `config/privaite.openai.yaml`
(preset `onnx`: Presidio fr+en + OpenAI privacy-filter ONNX, Presidio threshold 0.4, union merge).
`inspect_text` returns the merged list exactly as the request path does (what would be
replaced). The tool takes no language: every text goes through its fr+en configuration.
"""
import asyncio
import json
import sys

from privaite.config.loader import load_config
from privaite.pii.engine import PIIEngine


def byte_table(text):
    if text.isascii():
        return None
    table, acc = [0] * (len(text) + 1), 0
    for i, ch in enumerate(text):
        table[i] = acc
        acc += len(ch.encode("utf-8"))
    table[len(text)] = acc
    return table


async def main():
    cfg = load_config("/app/config/privaite.openai.yaml")
    engine = PIIEngine(cfg.pii)
    await engine.initialize()
    print("preset:", cfg.pii.preset, "detecteurs:", [d.__class__.__name__ for d in engine.detectors],
          file=sys.stderr)
    for line in sys.stdin:
        if not line.strip():
            continue
        rec = json.loads(line)
        text = rec["text"]
        spans = []
        try:
            ents = await engine.inspect_text(text)
            table = byte_table(text)
            for e in sorted(ents, key=lambda e: (e.start, e.end)):
                s, t = (e.start, e.end) if table is None else (table[e.start], table[e.end])
                spans.append([s, t, e.entity_type, round(float(e.score), 4)])
        except Exception as exc:
            print(f"erreur id={rec.get('id')}: {type(exc).__name__}", file=sys.stderr)
        sys.stdout.write(json.dumps({"id": rec["id"], "mapping": {}, "output": text, "spans": spans},
                                    ensure_ascii=False) + "\n")
        sys.stdout.flush()


asyncio.run(main())
