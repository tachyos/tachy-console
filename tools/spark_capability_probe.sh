#!/usr/bin/env bash
set -euo pipefail

# Read-only Spark capability probe. It intentionally does not install packages,
# copy source, start services, or mutate the remote node.
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
TARGET="${TACHY_SPARK_SSH_TARGET:-kongl@222.29.100.59}"
SSH_OPTS=(-o BatchMode=yes -o ConnectTimeout=8)

ssh "${SSH_OPTS[@]}" "$TARGET" 'set -e
  hostname
  uname -m
  /usr/local/cuda/bin/nvcc --version | tail -n 1
  nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>/dev/null || true
  docker --version 2>/dev/null || true
  test -e /sys/fs/cgroup/cgroup.controllers && echo cgroup_v2=present || true
  python3 --version
'
printf '%s\n' '--- tachy-node-register probe ---'
ssh "${SSH_OPTS[@]}" "$TARGET" 'python3 - --probe' < "$ROOT/tachy-console/tools/tachy-node-register.py"
