#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OLLAMA_BIN="${OLLAMA_BIN:-/opt/homebrew/opt/ollama/bin/ollama}"
PORT="${TACHY_DEMO_PORT:-7316}"

if [[ ! -x "$OLLAMA_BIN" ]]; then
  echo "Ollama is not installed at $OLLAMA_BIN" >&2
  exit 1
fi

if ! curl --max-time 2 -fsS http://127.0.0.1:11434/api/tags >/dev/null 2>&1; then
  nohup "$OLLAMA_BIN" serve >"${TMPDIR:-/tmp}/tachy-ollama.log" 2>&1 &
  for _ in {1..30}; do
    curl --max-time 1 -fsS http://127.0.0.1:11434/api/tags >/dev/null 2>&1 && break
    sleep 1
  done
fi

if ! "$OLLAMA_BIN" list | awk 'NR > 1 {print $1}' | grep -qx 'qwen2.5:0.5b'; then
  "$OLLAMA_BIN" pull qwen2.5:0.5b
fi

echo "Tachy Console demo URL: http://127.0.0.1:${PORT}/"
echo "Ollama API: http://127.0.0.1:11434"
echo "Model: qwen2.5:0.5b"
exec python3 "$ROOT/tools/demo_server.py" --host 127.0.0.1 --port "$PORT"
