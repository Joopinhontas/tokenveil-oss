#!/bin/sh
# Connects @CLIENT@ to TokenVeil, the server of your company, and puts everything back on demand.
#
# It changes @NAME@ only, and writes your TokenVeil key next to it, readable by you only. It
# installs nothing, needs no administrator rights, and sends your key to your company's server only.
#
# For a script: TOKENVEIL_KEY holds the key, TOKENVEIL_ACCOUNT is `company` or `personal`.
set -eu
umask 077

client='@CLIENT@'
gateway='@GATEWAY@'
action='@ACTION@'
directory=@DIRECTORY@

say() { printf '%s\n' "$*"; }
stop() {
  printf 'TokenVeil: %s\n' "$*" >&2
  exit 1
}
has_terminal() { (: </dev/tty >/dev/tty) 2>/dev/null; }
clean() {
  rm -f "$work/answer" "$work/key" "$work/wanted" "$work/paths" "$work/tables" "$work/now" \
    "$work/new" "$work/old" "$work/before"
  rmdir "$work"
}

# Settings of each kind of account, as "path<TAB>value". Without a value: not used by this account.
settings() {
  case $1 in
  company) cat <<'TOKENVEIL_END' ;;
@COMPANY@
TOKENVEIL_END
  personal) cat <<'TOKENVEIL_END' ;;
@PERSONAL@
TOKENVEIL_END
  esac
}

# The same for what Codex keeps in tables.
tables() {
  case $1 in
  company) cat <<'TOKENVEIL_END' ;;
@COMPANY_TABLES@
TOKENVEIL_END
  personal) cat <<'TOKENVEIL_END' ;;
@PERSONAL_TABLES@
TOKENVEIL_END
  esac
}

edit() {
  LC_ALL=C awk '
@EDITOR@
' "$@"
}

read_key() {
  if [ -n "${TOKENVEIL_KEY:-}" ]; then
    key=$TOKENVEIL_KEY
  else
    has_terminal || stop 'no terminal to ask for your key: give it in TOKENVEIL_KEY'
    printf 'Paste your TokenVeil key (it stays hidden), then press Enter: ' >/dev/tty
    trap 'stty echo </dev/tty; clean' EXIT
    stty -echo </dev/tty
    IFS= read -r key </dev/tty || key=
    stty echo </dev/tty
    trap clean EXIT
    say '' >/dev/tty
  fi
  case $key in
  '' | *[!A-Za-z0-9_-]*) stop 'this is not a TokenVeil key: copy it again from your TokenVeil page' ;;
  esac
}

# Which accounts may this person use? The answer also proves the address and the key.
# The key goes through standard input: every program can read the arguments of a command.
choose_account() {
  status=$(printf 'X-TokenVeil-Key: %s\n' "$key" |
    curl --silent --show-error --max-time 20 --output "$work/answer" --write-out '%{http_code}' \
      --header @- "$gateway/modes") || stop "$gateway does not answer"
  case $status in
  200) ;;
  401 | 403) stop 'the server does not accept this key: copy it again from your TokenVeil page' ;;
  *) stop "$gateway is not a TokenVeil server, or it has a problem (status $status)" ;;
  esac
  allowed=$(sed -n 's/.*"@FAMILY@":\[\([^]]*\)\].*/\1/p' "$work/answer")
  account=${TOKENVEIL_ACCOUNT:-}
  if [ -z "$account" ]; then
    case $allowed in
    *company*personal*)
      account=company
      if [ -z "${TOKENVEIL_KEY:-}" ]; then
        printf 'Who pays? Enter for your company, p for your own account: ' >/dev/tty
        IFS= read -r choice </dev/tty || choice=
        case $choice in [pP]*) account=personal ;; esac
      fi
      ;;
    *personal*) account=personal ;;
    *) account=company ;;
    esac
  fi
  case $account in
  company | personal) ;;
  *) stop 'TOKENVEIL_ACCOUNT is either company or personal' ;;
  esac
  case $allowed in
  *"$account"*) ;;
  *) stop "your administrator has not opened $client with the $account account" ;;
  esac
}

# In one step, so that an interruption leaves the old file or the new one. With a third word, the
# file is private before it is filled: it takes no rights from the one that it replaces.
replace() {
  rm -f "$2.tokenveil-new"
  if [ -e "$2" ] && [ -z "${3:-}" ]; then cp -p "$2" "$2.tokenveil-new"; fi
  cat "$1" >"$2.tokenveil-new"
  mv -f "$2.tokenveil-new" "$2"
}

read_file() { if [ -e "$file" ]; then cat "$file"; fi; }

change() {
  edit set "$work/wanted" "$work/now" "$1" >"$work/new" ||
    stop "$file cannot be changed safely, so nothing was changed. Correct it, then try again"
}

connect() {
  command -v curl >/dev/null 2>&1 || stop 'curl is needed'
  read_key
  choose_account
  settings "$account" >"$work/wanted"
  tables "$account" >"$work/tables"
  private=
@PREPARE@
  read_file >"$work/now"
  change "$work/tables"

  mkdir -p "$directory"
  if [ ! -e "$directory/tokenveil-written" ] && [ -e "$file" ]; then
    replace "$work/now" "$directory/tokenveil-before" private
  fi
  replace "$work/new" "$directory/tokenveil-written" private
  replace "$work/key" "$directory/tokenveil.key" private
  chmod 600 "$directory/tokenveil.key" "$directory/tokenveil-written"
  replace "$work/new" "$file" "$private"
@PROTECT@
  say "$client now goes through TokenVeil, with the $account account."
  say "Changed: $file"
  command -v @PROGRAM@ >/dev/null 2>&1 || say "$client was not found here: this will apply once it is installed."
}

disconnect() {
  [ -e "$directory/tokenveil-written" ] || stop "$client was not connected with this command"
  read_file >"$work/now"
  if cmp -s "$work/now" "$directory/tokenveil-written"; then
    if [ -e "$directory/tokenveil-before" ]; then
      replace "$directory/tokenveil-before" "$file"
    else
      rm -f "$file"
    fi
  else
    # Changed since: only our settings go, and the values they replaced come back.
    : >"$work/before"
    if [ -e "$directory/tokenveil-before" ]; then cat "$directory/tokenveil-before" >"$work/before"; fi
    settings company >"$work/paths"
    edit get "$work/paths" "$work/before" >"$work/old" || stop "$directory/tokenveil-before is damaged"
    LC_ALL=C awk -F '\t' 'FILENAME == ARGV[1] { old[$1] = $0; next } { print ($1 in old) ? old[$1] : $1 "\t" }' \
      "$work/old" "$work/paths" >"$work/wanted"
    change ''
    replace "$work/new" "$file"
  fi
  rm -f "$directory/tokenveil.key" "$directory/tokenveil-written" "$directory/tokenveil-before"
  say "$client no longer goes through TokenVeil, and your own settings are back."
}

main() {
  [ -n "$gateway" ] || stop 'your key would travel in clear: open TokenVeil with https:// and copy the command again'
  work=$(mktemp -d)
  trap clean EXIT
  trap 'exit 130' INT TERM
  file=$directory/@NAME@
  links=0
  while [ -L "$file" ]; do
    links=$((links + 1))
    [ "$links" -le 40 ] || stop "$directory/@NAME@ is a link that leads back to itself: correct it, then try again"
    target=$(readlink "$file")
    case $target in /*) file=$target ;; *) file=$(dirname "$file")/$target ;; esac
  done
  if [ -e "$directory/tokenveil-backup.json" ]; then
    stop 'this was set up with the tokenveil program: run "tokenveil uninstall @ID@" first'
  fi
  "$action"
}

# The last line starts everything: a download that was cut does nothing.
main
