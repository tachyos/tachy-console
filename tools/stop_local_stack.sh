#!/usr/bin/env bash
set -euo pipefail

RUN_DIR="${TACHY_RUN_DIR:-${TMPDIR:-/tmp}/tachy-local-services}"
if [[ ! -f "$RUN_DIR/pids" ]]; then
  echo "No Tachy local stack pid file at $RUN_DIR/pids"
  exit 0
fi
while read -r pid; do
  kill "$pid" 2>/dev/null || true
done <"$RUN_DIR/pids"
echo "Stopped Tachy local control stack"
