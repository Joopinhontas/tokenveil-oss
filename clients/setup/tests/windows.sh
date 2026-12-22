#!/usr/bin/env bash
# Runs windows.ps1. On Linux: in a container without network, with PowerShell for Linux. The commands
# that the clients start need a real Windows, so this checks everything else. On Windows, from Git
# Bash: `windows.sh here`, with the PowerShell of the system, then the recent one.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
scripts=$(mktemp -d)
trap 'rm -f "$scripts"/*.ps1; rmdir "$scripts"' EXIT
for client in claude-code codex; do
  for action in connect disconnect; do
    (cd "$here/.." && cargo run --quiet --example script -- "$client" windows "$action" http://127.0.0.1:18650/gateway) \
      >"$scripts/$client-$action.ps1"
  done
done
if [[ ${1:-} == here ]]; then
  for shell in powershell pwsh; do
    "$shell" -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$here/windows.ps1")" "$(cygpath -w "$scripts")"
  done
  exit
fi
chmod -R a+rX "$scripts"
docker run --rm --network none --volume "$scripts:/scripts:ro" --volume "$here:/tests:ro" \
  mcr.microsoft.com/powershell:7.5-debian-12 pwsh -NoProfile -File /tests/windows.ps1 /scripts
