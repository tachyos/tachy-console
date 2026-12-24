#!/usr/bin/env bash
# Historical wrapper. Never start Ollama or select a model or database implicitly.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec "$ROOT/tools/start_factory_lab.sh" "$@"
