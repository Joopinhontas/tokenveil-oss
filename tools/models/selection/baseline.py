"""Run the Python engine (spaCy + Presidio) on a corpus and write its spans.

Runs inside the image of the Python application, which is not shipped here:

docker run --rm -i --network none --cpus 3 -v "$PY_REPO/src:/src:ro" \
  -v "$PWD:/here:ro" --entrypoint python tokenveil-tokenveil \
  /here/baseline.py match < ner.jsonl > spacy.jsonl

The argument is the analysis language: `fr`, `en`, or `match` (language of the
case, the most favourable setting; English for a language the engine lacks).
"""

import json
import re
import sys
import time

sys.path.insert(0, "/src")
from tokenveil.anon_engine import AnonSession, get_analyzer  # noqa: E402

TOKEN = re.compile(r"<[A-Z][A-Z0-9_]*_\d+>")


def spans(session, text):
    """Recover the masked ranges by walking the output next to the input."""
    out = session.anonymize(text)
    found, source, cursor = [], 0, 0
    for match in TOKEN.finditer(out):
        value = session.token_to_value.get(match[0])
        if value is None:
            continue
        source += match.start() - cursor
        if text[source:source + len(value)].casefold() != value.casefold():
            raise SystemExit("alignment lost")
        found.append([source, source + len(value), match[0][1:-1].rsplit("_", 1)[0]])
        source += len(value)
        cursor = match.end()
    return found


def main():
    language = sys.argv[1]
    cases = [json.loads(line) for line in sys.stdin]
    get_analyzer()
    AnonSession("fr").anonymize("Bonjour Luc"), AnonSession("en").anonymize("Hello Luke")
    start = time.perf_counter()
    for case in cases:
        session = AnonSession(language if language != "match" else "fr" if case["lang"] == "fr" else "en")
        print(json.dumps({"id": case["id"], "spans": spans(session, case["text"])}))
    seconds = time.perf_counter() - start
    size = sum(len(c["text"].encode()) for c in cases)
    print(f"{size / 1000 / seconds:.1f} KB/s", file=sys.stderr)


if __name__ == "__main__":
    main()
