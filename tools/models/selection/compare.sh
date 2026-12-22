#!/usr/bin/env bash
# Score candidates against the spaCy baseline.
# WORK holds m/<model>/, p/spacy_match.jsonl, ner.jsonl, mixed.txt and venv/.
# Usage: WORK=dir MODELS="a b" THRESHOLDS="0.3 0.5" ./compare.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
python=$WORK/venv/bin/python
for model in $MODELS; do
  "$python" -I "$here/candidates.py" "$WORK/m/$model" speed "$WORK/mixed.txt"
  for t in $THRESHOLDS; do
    "$python" -I "$here/candidates.py" "$WORK/m/$model" "$t" < "$WORK/ner.jsonl" > "$WORK/p/$model-$t.jsonl"
  done
done
for t in $THRESHOLDS; do
  echo "== threshold $t"
  columns=()
  for model in $MODELS; do columns+=("$model=$WORK/p/$model-$t.jsonl"); done
  python3 -I "$here/score.py" "$WORK/ner.jsonl" "spacy=$WORK/p/spacy_match.jsonl" "${columns[@]}"
done
