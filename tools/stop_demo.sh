#!/usr/bin/env bash
set -euo pipefail

if pgrep -f '/opt/homebrew/opt/ollama/bin/ollama serve' >/dev/null; then
  pkill -f '/opt/homebrew/opt/ollama/bin/ollama serve' || true
fi
echo "Tachy Console demo server runs in the current terminal. Press Ctrl-C there to stop it."
