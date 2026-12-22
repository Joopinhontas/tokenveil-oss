#!/bin/bash
# Downloads the models of one level and checks them: fetch.sh DIRECTORY [light|default]
# "light" leaves out the large model, for a machine with little memory.
# The engine checks the same checksums again when it starts.
set -euo pipefail
target=${1:?usage: fetch.sh DIRECTORY [light|default]}
level=${2:-default}
manifest=$(dirname "$0")/../../crates/tv-engine/models.json
jq -r --arg level "$level" '.models[] | select(.levels | index($level)) | . as $m
  | .files | to_entries[]
  | [$m.name + "/" + .key, $m.source + "/resolve/" + $m.revision + "/" + .value.path, .value.sha256] | @tsv' "$manifest" |
while IFS=$'\t' read -r file url checksum; do
  if ! echo "$checksum  $target/$file" | sha256sum --check --status 2>/dev/null; then
    mkdir -p "$(dirname "$target/$file")"
    curl --fail --silent --show-error --location --retry 3 --output "$target/$file.part" "$url"
    echo "$checksum  $target/$file.part" | sha256sum --check --quiet
    mv "$target/$file.part" "$target/$file"
  fi
  echo "ok $file"
done
