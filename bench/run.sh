#!/usr/bin/env bash
# Measures TokenVeil and other open-source detectors on the blind set of bench/set.
# Usage, from the root of the repository: bench/run.sh MODELS_DIR
# MODELS_DIR is filled by tools/models/fetch.sh. Needs Docker, git and a Rust toolchain.
# Each other tool is built from a pinned commit and runs with its default settings,
# in a container without network and with 2 GB of memory.
set -euo pipefail
models=${1:?usage: bench/run.sh MODELS_DIR}
here=$(cd "$(dirname "$0")" && pwd)
work=${BENCH_WORK:-$here/.work}
mkdir -p "$work/src" "$work/results"
python3 -c '
import json, sys
for name in ("hard", "office", "agent"):
    for line in open(f"{sys.argv[1]}/set/{name}.jsonl"):
        case = json.loads(line)
        print(json.dumps({"id": case["id"], "text": case["text"]}, ensure_ascii=False))
' "$here" > "$work/input.jsonl"

# name, repository, pinned commit (empty: the tool comes from PyPI, see its Dockerfile)
tools=(
  "presidio-en||"
  "presidio-auto||"
  "piiguard|https://github.com/artemavrin/pii-guard|e962855c8b7c3b92c51c15286f962d936391db75"
  "privaite|https://github.com/crp4222/PrivAiTe|78a14da634f701bf0107630bc9e29fc06718c9eb"
  "maskwire|https://github.com/Guilherme-Ciano/maskwire|5902522402af1740b4f6dbd0aed97c72ca16b7e0"
  "roundtrip|https://github.com/beskvladimir-create/pii-roundtrip|b31098ae05fead914c5d1d1a1ed35de9695b0adb"
)

judge() { mkdir -p "$work/results/$1"; mv "$work/results/$1.res" "$work/results/$1/all.res"
  echo "== $1"; python3 "$here/judge.py" "$here/set" "$work/results/$1" | grep -- '-b:'; }

cargo run --quiet --release -p tv-engine --example detect -- "$models" < "$work/input.jsonl" > "$work/results/tokenveil.res"
judge tokenveil

for entry in "${tools[@]}"; do
  IFS='|' read -r name repo commit <<< "$entry"
  case $name in
    presidio-*) docker build -q --build-arg MODE="${name#presidio-}" -t "bench/$name" "$here/tools/presidio" > /dev/null ;;
    *)
      [ -d "$work/src/$name" ] || git clone -q "$repo" "$work/src/$name"
      git -C "$work/src/$name" checkout -q "$commit"
      docker build -q --build-context repo="$work/src/$name" -t "bench/$name" "$here/tools/$name" > /dev/null ;;
  esac
  docker run --rm -i --network none --memory 2g "bench/$name" < "$work/input.jsonl" > "$work/results/$name.res"
  judge "$name"
done
