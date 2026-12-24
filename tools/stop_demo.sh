#!/usr/bin/env bash
set -euo pipefail
if (( $# > 1 )) || { (( $# )) && [[ "$1" != --web ]]; }; then
  echo "Usage: $0 [--web]" >&2
  exit 1
fi
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 -IB "$ROOT/tools/console.py" --stop
