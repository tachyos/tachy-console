#!/usr/bin/env bash
set -euo pipefail

RUN_DIR="${TACHY_RUN_DIR:-${TMPDIR:-/tmp}/tachy-local-services}"
# Ask the launching shell to stop exactly its own children. Never signal an
# arbitrary list of old or reused service PIDs.
owner="$RUN_DIR/owner"
if [[ ! -f "$owner" ]]; then
  echo "No current Tachy local stack owner. For an older launch, press Ctrl-C in its terminal."
  exit 0
fi
pid="$(<"$owner")"
if [[ -L "$owner" || ! -O "$owner" || ! "$pid" =~ ^[1-9][0-9]+$ ]] ||
    [[ "$(ps -o uid= -p "$pid" | tr -d ' ')" != "$(id -u)" ]] ||
    [[ "$(ps -o command= -p "$pid")" != *"/start_local_stack.sh"* ]]; then
  echo "Cannot verify the Tachy local stack owner. No process was stopped." >&2
  exit 1
fi
kill -TERM "$pid"
echo "Asked the Tachy local stack to stop."
