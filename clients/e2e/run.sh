#!/usr/bin/env bash
# Leak test with the real Claude Code and Codex, in a container without any network.
#
#   clients/e2e/run.sh              through the TokenVeil gateway
#   clients/e2e/run.sh --direct     without a gateway: proves that the search finds every value
#   add `--only LANE` to run one lane
#
# TV_MODELS, a directory filled by tools/models/fetch.sh, runs the real detection engine instead of
# one that knows every planted value.
# TV_SERVER, the tokenveil program built from crates/tokenveil, goes further: the company lanes run
# through `tokenveil serve` and `tokenveil setup`. It needs TV_MODELS.
# TV_CLAUDE is the claude executable, TV_CODEX the directory holding bin/codex, TV_OUT keeps the captures.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
image=tokenveil-clients-e2e:dev

lockdown=
if [[ ${1:-} == --lockdown ]]; then # clients/lockdown/test.sh
  lockdown=yes
  shift
fi

claude=${TV_CLAUDE:-$(readlink -f "$(command -v claude)")}
codex=${TV_CODEX:-}
if [[ -z $codex ]]; then
  package=$(dirname "$(dirname "$(readlink -f "$(command -v codex)")")")
  codex=$(dirname "$(dirname "$(find "$package" -path '*/bin/codex' -type f -size +1M | head -n 1)")")
fi
[[ -f $claude && -f $codex/bin/codex ]] || { echo "set TV_CLAUDE and TV_CODEX" >&2; exit 2; }

build() { # directory, cargo options
  (cd "$1" && cargo build --quiet "${@:2}" >&2 &&
    cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')
}
connect=$(build "$here/../setup" --example connect)/debug/examples/connect
gateway=$(build "$here/gateway")/debug/e2e-gateway

docker image inspect "$image" >/dev/null 2>&1 || docker build --quiet --tag "$image" "$here/image" >/dev/null

out=${TV_OUT:-$(mktemp -d)}
# The container user must be able to write here, whatever the caller's uid.
chmod 777 "$out"
echo "captures: $out"
options=(--cap-drop ALL --security-opt no-new-privileges)
command=(python3 /e2e/suite.py "$@")
if [[ -n ${TV_SERVER:-} ]]; then
  : "${TV_MODELS:?TV_SERVER needs TV_MODELS}"
  options+=(--volume "$(readlink -f "$TV_SERVER"):/opt/tokenveil:ro")
fi
if [[ -n ${TV_MODELS:-} ]]; then
  options+=(--volume "$(readlink -f "$TV_MODELS"):/opt/models:ro" --env TV_MODELS=/opt/models)
fi
if [[ -n $lockdown ]]; then
  # NET_ADMIN concerns the network of the container only, which holds nothing but fake hosts.
  options=(--user root --cap-add NET_ADMIN --volume "$here/../lockdown:/lockdown:ro")
  command=(python3 /lockdown/test.py)
fi
exec docker run --rm --init --network none --dns 127.0.0.1 --cpus 3 --memory 6g "${options[@]}" \
  --volume "$claude:/opt/clients/claude:ro" --volume "$codex:/opt/clients/codex:ro" \
  --volume "$connect:/opt/connect:ro" --volume "$gateway:/opt/gateway:ro" \
  --volume "$here:/e2e:ro" --volume "$out:/out" \
  --env PYTHONDONTWRITEBYTECODE=1 --env PYTHONPATH=/e2e:/e2e/mock \
  "$image" "${command[@]}"
