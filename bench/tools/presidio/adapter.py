"""Presidio adapter: JSONL on stdin, JSONL on stdout, spans in UTF-8 bytes.

PRESIDIO_MODE=en   : everything in English (en_core_web_lg), like the LiteLLM guardrail by default.
PRESIDIO_MODE=auto : fr or en detected per text (lingua), en_core_web_lg or fr_core_news_lg.
Default Presidio settings: every entity, score_threshold=0.0, then the conflict resolution of
the anonymizer (default strategy MERGE_SIMILAR_OR_CONTAINED), as LiteLLM does
(analyzer, then anonymizer).
"""
import json
import os
import sys

from presidio_analyzer import AnalyzerEngine
from presidio_analyzer.nlp_engine import NlpEngineProvider
from presidio_anonymizer import AnonymizerEngine
from presidio_anonymizer.entities import ConflictResolutionStrategy

MODE = os.environ.get("PRESIDIO_MODE", "en")

if MODE == "auto":
    from lingua import Language, LanguageDetectorBuilder

    detector = LanguageDetectorBuilder.from_languages(Language.FRENCH, Language.ENGLISH).build()
    nlp = NlpEngineProvider(nlp_configuration={
        "nlp_engine_name": "spacy",
        "models": [
            {"lang_code": "en", "model_name": "en_core_web_lg"},
            {"lang_code": "fr", "model_name": "fr_core_news_lg"},
        ],
    }).create_engine()
    analyzer = AnalyzerEngine(nlp_engine=nlp, supported_languages=["en", "fr"])

    def pick(text):
        lang = detector.detect_language_of(text)
        return "fr" if lang == Language.FRENCH else "en"
else:
    analyzer = AnalyzerEngine()  # default: en, en_core_web_lg

    def pick(text):
        return "en"

anonymizer = AnonymizerEngine()


def char_to_byte(text):
    if text.isascii():
        return None
    table = [0] * (len(text) + 1)
    acc = 0
    for i, ch in enumerate(text):
        table[i] = acc
        acc += len(ch.encode("utf-8"))
    table[len(text)] = acc
    return table


def main():
    out = sys.stdout
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        rec = json.loads(line)
        text = rec["text"]
        spans = []
        try:
            results = analyzer.analyze(text=text, language=pick(text))
            results = anonymizer._remove_conflicts_and_get_text_manipulation_data(
                results, ConflictResolutionStrategy.MERGE_SIMILAR_OR_CONTAINED
            )
            table = char_to_byte(text)
            for r in sorted(results, key=lambda r: (r.start, r.end)):
                s, e = (r.start, r.end) if table is None else (table[r.start], table[r.end])
                spans.append([s, e, r.entity_type, round(float(r.score), 4)])
        except Exception as exc:  # signale sur stderr, le texte sort sans spans
            print(f"erreur id={rec.get('id')}: {type(exc).__name__}", file=sys.stderr)
        out.write(json.dumps({"id": rec["id"], "mapping": {}, "output": text, "spans": spans},
                             ensure_ascii=False) + "\n")
        out.flush()


main()
