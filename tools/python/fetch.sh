#!/bin/bash
# Downloads the Python of the browsers and checks it: fetch.sh DIRECTORY
# The server checks the same checksums again each time it serves a file.
set -euo pipefail
target=${1:?usage: fetch.sh DIRECTORY}
manifest=$(dirname "$0")/../../crates/tv-server/python.json
checksums() { jq -r --arg dir "$1" '.files | to_entries[] | "\(.value.sha256)  \($dir)/\(.key)"' "$manifest"; }
if checksums "$target" | sha256sum --check --status 2>/dev/null; then
  echo "ok $target"
  exit
fi
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
curl --fail --silent --show-error --location --retry 3 --output "$work/archive" "$(jq -r .source "$manifest")"
echo "$(jq -r .sha256 "$manifest")  $work/archive" | sha256sum --check --quiet
mkdir -p "$target"
jq -r '.files | keys[]' "$manifest" | while read -r file; do
  tar -xzf "$work/archive" -C "$work" "package/$file"
  install -m 644 "$work/package/$file" "$target/$file"
done
checksums "$target" | sha256sum --check --quiet
echo "ok $target"
