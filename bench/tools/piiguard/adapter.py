"""PII Guard adapter: JSONL on stdin, JSONL on stdout, spans in UTF-8 bytes.

Detection of the `fast` mode (the product default, what its gateway does): detectors
`rules` + `ner` (stack.default_detector_names), DetectionPipeline resolution, then the default
policies (PolicySet.from_settings): only the spans to mask are kept (ORGANIZATION,
COMPANY_ID_HU and STAMP are `keep` by default, so not masked).
The tool does not detect the language (default `hu`): it is given fr or en, detected per
text with lingua (fr and en packs shipped with the tool).
"""
import json
import sys

from lingua import Language, LanguageDetectorBuilder

from pii_guard.config import get_settings
from pii_guard.detect import stack
from pii_guard.detect.pipeline import DetectionPipeline
from pii_guard.gateway.config import GatewayConfig
from pii_guard.gateway.detection import gateway_policies

settings = get_settings()
policies = gateway_policies(settings, GatewayConfig())
names = stack.default_detector_names(settings)
print("detecteurs:", names, file=sys.stderr)
detectors = [stack.CheckedDetector(d) for d in stack.build_detectors(names, settings)]
pipeline = DetectionPipeline(detectors, keep_types=policies.keep_types)
lang_detector = LanguageDetectorBuilder.from_languages(Language.FRENCH, Language.ENGLISH).build()


def pick(text):
    return "fr" if lang_detector.detect_language_of(text) == Language.FRENCH else "en"


def byte_table(text):
    if text.isascii():
        return None
    table, acc = [0] * (len(text) + 1), 0
    for i, ch in enumerate(text):
        table[i] = acc
        acc += len(ch.encode("utf-8"))
    table[len(text)] = acc
    return table


def main():
    recs = [json.loads(l) for l in sys.stdin if l.strip()]
    results = [None] * len(recs)
    by_lang = {"fr": [], "en": []}
    for i, r in enumerate(recs):
        by_lang[pick(r["text"])].append(i)
    for lang, idx in by_lang.items():
        for k in range(0, len(idx), 16):
            chunk = idx[k:k + 16]
            texts = [recs[i]["text"] for i in chunk]
            try:
                found = pipeline.detect_many(texts, lang)
            except Exception as exc:
                print(f"erreur lot {lang}: {type(exc).__name__}, repli texte par texte", file=sys.stderr)
                found = []
                for t in texts:
                    try:
                        found.append(pipeline.detect(t, lang))
                    except Exception as exc2:
                        print(f"erreur texte: {type(exc2).__name__}", file=sys.stderr)
                        found.append([])
            for i, spans in zip(chunk, found):
                results[i] = spans
    for r, spans in zip(recs, results):
        text = r["text"]
        table = byte_table(text)
        masked = policies.apply(spans).masked
        out = []
        for sp in sorted(masked, key=lambda s: (s.start, s.end)):
            s, e = (sp.start, sp.end) if table is None else (table[sp.start], table[sp.end])
            out.append([s, e, sp.entity_type.value, round(float(sp.score), 4)])
        sys.stdout.write(json.dumps({"id": r["id"], "mapping": {}, "output": text, "spans": out},
                                    ensure_ascii=False) + "\n")


main()
