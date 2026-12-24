"""Read-only Console demo format checks, shared by Python and the Rust API.

This module must work with only the standard library under python3 -IB -c.
A format marker and checksums detect mistakes and damage, never permission.
"""

from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import sys

APPLICATION_ID = 0x54444D4F  # TDMO
VERSION = 1
# SHA-256 of canonical (type, name, table, SQL) rows ordered by name. Refuse
# unrecognised tables, columns, indexes, views and triggers, even if marked.
CURRENT = (APPLICATION_ID, VERSION, "2e8a76449cdac4615944aae039605a699111ce4852990c19f3f96be07c6e956f")
_LEGACY = ((0, 0, "ea370b7ba267ca237f07a6e0dc4c5d3d1d5199b3ddfaddc5a05c2eb988766bb7"),
           (0, 0, "32217ede00bf0bb941b99916460c25a69247de09ee6f157e0663579ad0289c7c"))
_INVALID = "请指定独立的演示库。父目录须已存在，文件须为新路径或完整的 Console 演示库。"
_PACKAGE_SLOT = "914f0ae20cccdb1f64f2734fd9284d31f84e71150c477372fa6f6da1d159ed9d"


def filename(value) -> Path:
    raw = os.fspath(value)
    path = Path(raw).absolute()
    if (not raw.strip() or not raw.isprintable() or raw.startswith("-") or raw.endswith(("/", "/."))
            or raw.lower().startswith("file:") or path.name in {"", "-", ":memory:"}
            or ".." in path.parts):
        raise ValueError(_INVALID)
    # The system's /tmp and /var aliases on macOS are common mktemp roots.
    if sys.platform == "darwin" and path.parts[1] in {"tmp", "var"}:
        path = Path("/private").joinpath(*path.parts[1:])
    if path.parent.resolve(strict=True) != path.parent or not path.parent.is_dir():
        raise ValueError(_INVALID)
    return path


def _identity(path):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1
            or path.resolve(strict=True) != path):
        raise ValueError(_INVALID)
    return info.st_dev, info.st_ino


def _sidecars(path, *, active=False):
    # Never let SQLite recover a foreign hot journal or follow a sidecar link.
    for suffix in ("-wal", "-shm", "-journal"):
        other = path.with_name(path.name + suffix)
        if os.path.lexists(other):
            if not active or suffix != "-journal":
                raise ValueError(_INVALID)
            try:
                _identity(other)
            except FileNotFoundError:
                pass  # A concurrent transaction just committed.


def _schema(db):
    return tuple(tuple(row) for row in db.execute(
        "SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY name"))


def _format(db):
    return (db.execute("PRAGMA application_id").fetchone()[0],
            db.execute("PRAGMA user_version").fetchone()[0], _digest(canonical(_schema(db))))


# Live snapshots only load recent receipt columns. Audit reads also check each checkpoint.
_EVENT = "revision,event,idempotency_key,preview_id,action,target,state_digest,previous,digest"


def canonical(value) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def _digest(text: str) -> str:
    if not isinstance(text, str):
        raise ValueError("invalid journal payload")
    return hashlib.sha256(text.encode()).hexdigest()


def _verify(row, full=False):
    fields = [row[k] for k in _EVENT.split(",")[:-1]]
    if _digest(canonical(fields)) != row["digest"]:
        raise ValueError("inconsistent journal digest")
    if full and _digest(row["state"]) != row["state_digest"]:
        raise ValueError("inconsistent state digest")
    if row["revision"] == 1:
        if any(v is not None for v in fields[1:6]) or row["previous"]:
            raise ValueError("unexpected initial operation")
        return None
    event = json.loads(row["event"])
    if (event["before_revision"] != row["revision"] - 1 or event["synthetic"] is not True
            or event["allowed"] is not True or event["code"] != "allowed"
            or any(event[k] != row[k] for k in ("revision", "idempotency_key", "preview_id", "action", "target"))):
        raise ValueError("inconsistent receipt")
    affected = event["affected_run_ids"]
    if (any(type(event[k]) is not int or event[k] < 0 for k in (
            "revision", "before_revision", "before_groups", "after_groups", "affected_runs",
            "pending_gpus", "at_ms"))
            or type(affected) is not list or event["affected_runs"] != len(affected)
            or any(not re.fullmatch(r"R[0-9]{3}", name) for name in affected)
            or sorted(set(affected)) != affected
            or not re.fullmatch(r"[a-f0-9]{32}", event["preview_id"])
            or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", event["idempotency_key"])):
        raise ValueError("inconsistent event details")
    return event


def _checkpoint(row):
    state = json.loads(row["state"])
    if (type(state) is not dict or type(state["revision"]) is not int
            or state["revision"] != row["revision"]):
        raise ValueError("inconsistent state revision")
    return state


def _chain(db, initial):
    """Walk the entire committed chain. Callers must exhaust it before serving a page."""
    head = db.execute("SELECT revision,digest FROM lab_head WHERE id=1").fetchone()
    if head is None or type(head["revision"]) is not int or head["revision"] < 1:
        raise ValueError("missing journal head")
    revision, digest, expected = head["revision"], head["digest"], None
    for row in db.execute(f"SELECT {_EVENT},state FROM lab_history ORDER BY revision DESC"):
        if revision < 1 or row["revision"] != revision or row["digest"] != digest:
            raise ValueError("broken journal sequence")
        if revision == 1 and row["state"] != canonical(initial):
            raise ValueError("unexpected initial state")
        event = _verify(row, full=True)
        if event is not None:
            if expected and (event["after_layout"], event["after_groups"]) != expected:
                raise ValueError("inconsistent receipt sequence")
            expected = (event["before_layout"], event["before_groups"])
        elif expected and expected[0] != initial["layout"]:
            raise ValueError("inconsistent initial layout")
        yield head["revision"], row, event
        revision, digest = revision - 1, row["previous"]
    if revision or digest != "":
        raise ValueError("incomplete journal")


def _entry(node, raw):
    entry = json.loads(raw)
    if (not isinstance(entry, dict) or entry.keys() != {
            "node_id", "cluster_id", "node_identity", "node_agent_version", "environment_epoch",
            "capability_revision", "registration_mode", "registration_status", "registered_at_ms",
            "enrollment_sequence", "nonce_digest", "capabilities", "summary"}
            or entry["node_id"] != node or not isinstance(node, str) or not 1 <= len(node) <= 128
            or entry["registration_mode"] != "demo-node-initiated"
            or entry["registration_status"] != "registered"
            or type(entry["registered_at_ms"]) is not int
            or type(entry["enrollment_sequence"]) is not int or entry["enrollment_sequence"] < 1
            or not isinstance(entry["summary"], dict) or not isinstance(entry["capabilities"], dict)
            or canonical(entry) != raw):
        raise ValueError(_INVALID)
    return entry


def validate_connection(db, *, legacy=False, validate_state=None):
    fmt = _format(db)
    if fmt != CURRENT and not (legacy and fmt in _LEGACY):
        raise ValueError(_INVALID)
    if db.execute("PRAGMA integrity_check(1)").fetchone()[0] != "ok":
        raise ValueError(_INVALID)
    initial = {"revision": 1, "layout": "dual4", "cancelled": [],
               "nodes": [{"node": n, "state": "ready", "generation": 1} for n in range(1, 9)]}
    head = None
    for latest, row, _ in _chain(db, initial):
        state = _checkpoint(row)
        if validate_state:
            validate_state(state)
        if row["revision"] == latest:
            head = state
    record = head.get("package")
    if fmt == _LEGACY[1]:
        if record is not None:
            raise ValueError(_INVALID)
    else:
        cache = db.execute("SELECT * FROM lab_package").fetchmany(2)
        if len(cache) != int(bool(record and record["received"])):
            raise ValueError(_INVALID)
        if cache:
            item = cache[0]
            if (item["slot"] != _PACKAGE_SLOT
                    or item["attempt"] != record["attempt"] or item["updated"] != record["since"]
                    or len(item["data"]) != record["received"]
                    or hashlib.sha256(item["data"]).hexdigest() != record["observed"]):
                raise ValueError(_INVALID)
    for row in db.execute("SELECT * FROM lab_previews"):
        plan = json.loads(row["preview"])
        if (not isinstance(plan, dict) or plan.keys() != {
                "action", "target", "revision", "allowed", "code", "reason", "confirmation",
                "before_layout", "after_layout", "before_groups", "after_groups", "pending_gpus",
                "affected_runs", "affected_run_ids", "id", "issued_at_ms", "expires_at_ms"}
                or not re.fullmatch("[a-f0-9]{32}", row["id"])
                or not re.fullmatch("[a-f0-9]{64}", row["binding"])
                or not 1 <= row["revision"] <= head["revision"]
                or any(plan[key] != row[key] for key in ("id", "revision", "action", "target"))
                or any(type(plan[k]) is not int or plan[k] < 0 for k in (
                    "revision", "before_groups", "after_groups", "pending_gpus", "affected_runs"))
                or type(plan["affected_run_ids"]) is not list
                or len(plan["affected_run_ids"]) != plan["affected_runs"]
                or type(row["issued_ms"]) is not int or type(row["issued_tick"]) is not int
                or (row["dismissed_ms"] is not None and type(row["dismissed_ms"]) is not int)
                or plan["issued_at_ms"] != row["issued_ms"]
                or plan["expires_at_ms"] != row["issued_ms"] + 120_000
                or type(plan["allowed"]) is not bool or plan["allowed"] != (plan["code"] == "allowed")
                or canonical(plan) != row["preview"]):
            raise ValueError(_INVALID)
    if fmt == CURRENT:
        for node, raw in db.execute("SELECT node_id,entry FROM lab_enrollment"):
            _entry(node, raw)
    return fmt


def inspect_existing(path, *, legacy=False, validate_state=None):
    identity = _identity(path)
    _sidecars(path)
    # Immutable inspection avoids writes, journal recovery and file creation
    # even for a foreign SQLite file using WAL. Only rollback files are ours.
    with path.open("rb") as file:
        if file.read(20)[18:] != bytes((1, 1)):
            raise ValueError(_INVALID)
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        db.row_factory = sqlite3.Row
        db.execute("PRAGMA trusted_schema=OFF")
        pages = db.execute("PRAGMA page_count").fetchone()[0]
        if path.stat().st_size != pages * db.execute("PRAGMA page_size").fetchone()[0]:
            raise ValueError(_INVALID)
        fmt = validate_connection(db, legacy=legacy, validate_state=validate_state)
    _sidecars(path)
    if _identity(path) != identity:
        raise ValueError(_INVALID)
    return identity, fmt


def validate_existing(value):
    """Admit a current, already-initialized database or raise, without writes."""
    try:
        inspect_existing(filename(value))
    except (OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError,
            OverflowError, AttributeError, RecursionError) as exc:
        raise ValueError(_INVALID) from exc
