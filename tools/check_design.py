#!/usr/bin/env python3
"""Offline checks for Tachy Console design contracts and prompt policy."""
from __future__ import annotations
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = (ROOT / "prompts/defaults/core_principles_reminder.md").read_text(encoding="utf-8").strip()
if not CORE:
    raise SystemExit("core principles reminder is empty")
for path in sorted((ROOT / "schema").glob("*.json")):
    json.loads(path.read_text(encoding="utf-8"))
schemas = {}
for path in sorted((ROOT / "schema").glob("*.json")):
    schemas[path.stem.rsplit(".v", 1)[0]] = json.loads(path.read_text(encoding="utf-8"))
for path in sorted((ROOT / "examples").glob("*.json")):
    example = json.loads(path.read_text(encoding="utf-8"))
    # Examples are deliberately checked against the required-key portion of
    # their versioned schema without adding a runtime dependency.
    key = path.stem.rsplit(".v", 1)[0]
    schema = schemas.get(key)
    if schema is None:
        raise SystemExit(f"{path}: no matching schema")
    missing = [name for name in schema.get("required", []) if name not in example]
    if missing:
        raise SystemExit(f"{path}: missing required fields {missing}")
    unknown = sorted(set(example) - set(schema.get("properties", {})))
    if unknown and schema.get("additionalProperties") is False:
        raise SystemExit(f"{path}: unknown fields {unknown}")
for path in sorted((ROOT / "prompts").glob("**/*.md")):
    text = path.read_text(encoding="utf-8")
    if path.name != "README.md" and not text.startswith(CORE):
        raise SystemExit(f"{path}: missing core principles reminder at prompt start")
forbidden = ("private_key", "secret_value", "gpu_pointer", "mr_handle", "qp_handle", "file_descriptor", "docker.sock", "podman.sock")
for path in sorted((ROOT / "examples").glob("*.json")):
    text = path.read_text(encoding="utf-8")
    for item in forbidden:
        if item in text:
            raise SystemExit(f"{path}: forbidden field {item}")
print("Tachy Console design checks passed")
