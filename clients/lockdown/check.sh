#!/usr/bin/env bash
# Is the direct path to AI providers really closed? Run it as the account that runs the agents.
#
#   check.sh https://tokenveil.example.com
#
# Opens a connection to each host and sends nothing about you or your files. Exit code 0: every
# direct path is closed and TokenVeil answers.
set -uo pipefail

tokenveil=${1:?usage: check.sh TOKENVEIL_ADDRESS}
command -v curl >/dev/null || { echo "curl is needed" >&2; exit 2; }
hosts=(
  api.anthropic.com claude.ai platform.claude.com mcp-proxy.anthropic.com
  api.openai.com chatgpt.com auth.openai.com
  generativelanguage.googleapis.com aiplatform.googleapis.com
  bedrock-runtime.us-east-1.amazonaws.com bedrock-runtime.eu-west-3.amazonaws.com
  api.mistral.ai openrouter.ai models.github.ai api.githubcopilot.com
  160.79.104.10 # Anthropic, without DNS: filtering names is not enough.
  1.1.1.1       # If the internet is reachable, so is any relay.
)

# Any HTTP status means that the host was reached. Certificates do not matter here.
reach() {
  local code
  code=$(curl --silent --insecure --output /dev/null --write-out '%{http_code}' --connect-timeout 5 --max-time 10 "$@")
  [[ $code != 000 ]]
}

probe() {
  if reach --noproxy '*' "https://$1/"; then
    echo "OPEN    $1 is reachable directly"
  elif [[ -n ${https_proxy:-}${HTTPS_PROXY:-}${ALL_PROXY:-}${all_proxy:-} ]] && reach "https://$1/"; then
    echo "OPEN    $1 is reachable through the configured proxy"
  fi
}

open=$(for host in "${hosts[@]}"; do probe "$host" & done; wait)
failed=0
if reach "$tokenveil"; then
  echo "ok      $tokenveil answers"
else
  echo "BROKEN  $tokenveil does not answer"
  failed=1
fi
if [[ -n $open ]]; then
  echo "$open"
  failed=1
else
  echo "ok      ${#hosts[@]} provider and internet addresses are closed"
fi
exit "$failed"
