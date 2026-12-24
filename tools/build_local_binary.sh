#!/usr/bin/env bash
# Print only the selected executable, including when Cargo uses a shared target.
set -euo pipefail
manifest="$1"
binary="$2"
flags=(--locked --manifest-path "$manifest" -p "$binary" --bin "$binary")
case "$binary" in
  tachy-factory-console|tachy-cell-lab|tachy-cell-report) flags+=(--release --offline) ;;
  tachy-cost-projection|tachy-billing-projection)
    flags=(--locked --manifest-path "$manifest" -p tachy-console-api --bin "$binary" --release --offline) ;;
  loom-service|warp-provider|tachy-infer-service|tachy-console-service) ;;
  *) echo "unsupported local service" >&2; exit 1 ;;
esac
cargo build "${flags[@]}" --message-format=json-render-diagnostics | python3 -Ic '
import json, sys
paths = [item["executable"] for item in map(json.loads, sys.stdin)
         if item.get("executable") and item.get("target", {}).get("name") == sys.argv[1]]
if len(paths) != 1:
    sys.exit("未得到唯一的本机程序")
print(paths[0])
' "$binary"
