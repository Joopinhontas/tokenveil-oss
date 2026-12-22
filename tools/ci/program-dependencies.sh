#!/usr/bin/env bash
# Refuses a TLS library other than ring in the tokenveil program.
# cargo-deny cannot tell it apart from the build tools: the build script of
# ort-sys uses aws-lc-rs to download ONNX Runtime, and nothing of it is shipped.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# The server runs on Linux. The program of a workstation is built without it.
for target in {x86_64,aarch64}-unknown-linux-gnu x86_64-pc-windows-msvc aarch64-apple-darwin; do
  features=--all-features
  [[ $target == *linux* ]] || features=--no-default-features
  # Normal dependencies only: those of build scripts and tests are not shipped.
  crates=$(cargo tree --locked --package tokenveil "$features" --edges normal \
    --target "$target" --prefix none --no-dedupe --format '{p}')
  grep -q '^ring v' <<<"$crates" || { echo "$target: ring not found, the check is broken" >&2; exit 1; }
  if found=$(grep -E '^(aws-lc-(rs|sys|fips-sys)|openssl(-sys)?|native-tls|boring(-sys)?) v' <<<"$crates" | sort -u); then
    echo "$target: not allowed in the program: ${found//$'\n'/, }" >&2
    exit 1
  fi
  echo "$target: $(sort -u <<<"$crates" | wc -l) crates, TLS with ring only"
done
