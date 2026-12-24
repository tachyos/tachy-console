#!/usr/bin/env bash
# Run the synthetic lab and read-only local overview. Never pull models or start a device.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MANIFEST="$(dirname "$ROOT")/tachy-ecosystem/tests/integration/factory-console/Cargo.toml"
if [[ "${TACHY_DEMO_PORT:-7316}" != 7316 ]]; then
  echo "Console Web 固定使用 7316。请清除旧的 TACHY_DEMO_PORT 后重新启动。" >&2
  exit 1
fi
if [[ $# != 2 || "$1" != --demo-db || -z "$2" || "$2" == -* ]]; then
  echo "Usage: $0 --demo-db PATH" >&2
  exit 1
fi
python3 -IB "$ROOT/tools/demo_database.py" "$@"
if [[ -z "${TACHY_FACTORY_LAB_BIN:-}" ]]; then
  if [[ ! -f "$MANIFEST" ]]; then
    echo "找不到同级 tachy-ecosystem 的演练工程。请按复跑清单检出相应版本。" >&2
    exit 1
  fi
  TACHY_FACTORY_LAB_BIN="$("$ROOT/tools/build_local_binary.sh" "$MANIFEST" tachy-factory-console)"
fi
[[ -x "$TACHY_FACTORY_LAB_BIN" ]] || { echo "演练程序不可用。" >&2; exit 1; }
if [[ -z "${TACHY_COST_BIN:-}" ]]; then
  TACHY_COST_BIN="$("$ROOT/tools/build_local_binary.sh" "$ROOT/Cargo.toml" tachy-cost-projection)"
fi
[[ -x "$TACHY_COST_BIN" ]] || { echo "成本试算程序不可用。" >&2; exit 1; }
if [[ -z "${TACHY_BILLING_BIN:-}" ]]; then
  TACHY_BILLING_BIN="$("$ROOT/tools/build_local_binary.sh" "$ROOT/Cargo.toml" tachy-billing-projection)"
fi
[[ -x "$TACHY_BILLING_BIN" ]] || { echo "核账试算程序不可用。" >&2; exit 1; }
if [[ -z "${TACHY_CELL_BIN:-}" ]]; then
  TACHY_CELL_BIN="$("$ROOT/tools/build_local_binary.sh" "$ROOT/tools/cell-lab/Cargo.toml" tachy-cell-lab)"
fi
[[ -x "$TACHY_CELL_BIN" ]] || { echo "提前供数与副本核对程序不可用。" >&2; exit 1; }
export TACHY_FACTORY_LAB_BIN TACHY_COST_BIN TACHY_BILLING_BIN TACHY_CELL_BIN
exec python3 -IB "$ROOT/tools/console.py" --host 127.0.0.1 --port 7316 "$@"
