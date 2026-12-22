#!/usr/bin/env bash
# Installs the checking tools that the workflows use, from the release of their
# authors, at a pinned version and checksum: install.sh [-d DIRECTORY] TOOL...
# Tools: actionlint, zizmor, gitleaks, cargo-about, cargo-deny.
# To update one: change its version and checksum below, nothing else.
set -euo pipefail

dir=${HOME}/.local/bin
if [[ ${1:-} == -d ]]; then
  dir=${2:?usage: install.sh [-d DIRECTORY] TOOL...}
  shift 2
fi
[[ $(uname -sm) == "Linux x86_64" ]] || { echo "install.sh: Linux x86_64 only" >&2; exit 2; }

# Sets url, sha (checksum of the archive) and member (path of the program inside it).
describe() {
  case $1 in
    actionlint)
      url=https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz
      sha=8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
      member=actionlint ;;
    zizmor)
      url=https://github.com/zizmorcore/zizmor/releases/download/v1.33.1/zizmor-x86_64-unknown-linux-gnu.tar.gz
      sha=3e6a301c7a820a2501915f5a9de8c0486da82bdec7965f068477538a98743d43
      member=zizmor ;;
    gitleaks)
      url=https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz
      sha=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
      member=gitleaks ;;
    cargo-about)
      url=https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/cargo-about-0.9.3-x86_64-unknown-linux-musl.tar.gz
      sha=3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4
      member=cargo-about-0.9.3-x86_64-unknown-linux-musl/cargo-about ;;
    cargo-deny)
      url=https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz
      sha=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
      member=cargo-deny-0.22.3-x86_64-unknown-linux-musl/cargo-deny ;;
    *) echo "install.sh: unknown tool $1" >&2; return 2 ;;
  esac
}

work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
mkdir -p "$dir"
for tool in "$@"; do
  describe "$tool"
  curl --fail --silent --show-error --location --retry 3 --output "$work/$tool.tar.gz" "$url"
  echo "$sha  $work/$tool.tar.gz" | sha256sum --check --quiet
  tar -xzf "$work/$tool.tar.gz" -C "$work" "$member"
  install -m 755 "$work/$member" "$dir/$tool"
  echo "installed $tool"
done
