#!/usr/bin/env bash
# Tests the lockdown recipes with the real clients, in a container without any network.
# Takes the same TV_CLAUDE and TV_CODEX as clients/e2e/run.sh.
set -euo pipefail
exec "$(dirname "${BASH_SOURCE[0]}")/../e2e/run.sh" --lockdown
