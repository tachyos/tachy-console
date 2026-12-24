"""Strict, read-only adapter for canonical ``execution.evidence`` messages.

The adapter deliberately produces a bounded management projection.  It does
not grant execution permission and it never infers a consume or release event
from bytes, message arrival, or a preceding receive event.
"""
from __future__ import annotations

from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import json
import re

from management_plan import Problem, decode

SCHEMA = "tachy.connector_exec.message"
VERSION = "1.0"
MESSAGE_TYPE = "execution.evidence"
MAX_MESSAGES = 512
MAX_EVENTS = 2048
MAX_REASON = 32
ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.:/-]{0,127}", re.ASCII)
OWNER_TO_KIND = {
    "tachy-connector": "connector",
    "tachy-exec": "exec",
    "tachy-infer": "infer",
    "warp-runtime": "warp",
    "tachy-console": "console",
    "tachy-kv": "tachy-kv",
}
EVENTS = {"dispatch", "receive", "consume", "skip", "forward", "ttft", "release", "cancel", "failure"}
STATES = {"candidate", "approved", "queued", "in_flight", "visible", "consumed", "delivered", "released",
          "accepted", "consuming", "completed", "failed", "cancelled"}
QUALITIES = {"observed", "derived", "estimated", "unknown"}
TERMINAL_EVENTS = {"release", "cancel", "failure"}

TOP_KEYS = {"schema", "schema_version", "message_type", "message_id", "correlation_id", "run_id",
            "attempt_id", "deployment_epoch", "environment_epoch", "sequence", "source", "destination",
            "tenant_scope", "layout_fingerprint", "issued_at", "expires_at", "idempotency_key",
            "body_sha256", "body", "signature", "extensions"}
SOURCE_KEYS = {"owner", "instance_id"}
DESTINATION_KEYS = {"owner", "instance_id"}
SIGNATURE_KEYS = {"algorithm", "key_id", "value"}
BODY_KEYS = {"event_id", "event_kind", "state", "source", "scope", "subject", "source_revision",
             "generation", "observed_at_ms", "fact_expires_at_ms", "quality", "attempt", "event_sha256",
             "previous_event", "run_id", "attempt_id", "transfer_id", "target", "rank", "tokens", "bytes"}
SUBJECT_KEYS = {"kind", "id", "instance"}


def _fail(reason):
    return {"state": "rejected", "reason": reason}


def _id(value):
    return isinstance(value, str) and bool(ID.fullmatch(value))


def _strict(value, allowed):
    return isinstance(value, dict) and set(value).issubset(allowed)


def _canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def _digest(value):
    return "sha256:" + hashlib.sha256(_canonical(value)).hexdigest()


def _utc(value):
    if not isinstance(value, str) or not value.endswith("Z"):
        return None
    try:
        parsed = datetime.fromisoformat(value[:-1] + "+00:00")
    except (TypeError, ValueError):
        return None
    if parsed.tzinfo is None:
        return None
    return parsed.astimezone(timezone.utc)


def _owner(value, *, source=False):
    if not isinstance(value, dict) or set(value) - (SOURCE_KEYS if source else DESTINATION_KEYS):
        return None
    owner = value.get("owner")
    if owner not in OWNER_TO_KIND:
        return None
    if "instance_id" in value and value["instance_id"] is not None and not _id(value["instance_id"]):
        return None
    return owner


def _validate_message(message, now_ms):
    if not isinstance(message, dict):
        return _fail("message_type")
    unknown = set(message) - TOP_KEYS
    if unknown:
        return _fail("unknown_field")
    if message.get("schema") != SCHEMA or message.get("schema_version") != VERSION:
        return _fail("contract_version")
    if message.get("message_type") != MESSAGE_TYPE:
        return _fail("message_type")
    for key in ("message_id", "correlation_id", "run_id", "attempt_id", "idempotency_key", "layout_fingerprint"):
        if not _id(message.get(key)):
            return _fail("identity")
    if type(message.get("deployment_epoch")) is not int or message["deployment_epoch"] < 1:
        return _fail("epoch")
    if type(message.get("environment_epoch")) is not int or message["environment_epoch"] < 1:
        return _fail("epoch")
    if type(message.get("sequence")) is not int or message["sequence"] < 0:
        return _fail("sequence")
    source = message.get("source")
    destination = message.get("destination")
    owner = _owner(source, source=True)
    if owner is None or not isinstance(destination, dict) or _owner(destination) is None:
        return _fail("owner")
    tenant = message.get("tenant_scope")
    if not isinstance(tenant, dict) or not tenant or any(not _id(k) or not _id(v) for k, v in tenant.items()):
        return _fail("tenant_scope")
    issued = _utc(message.get("issued_at"))
    expires = _utc(message.get("expires_at"))
    if issued is None or expires is None or expires < issued:
        return _fail("time")
    if now_ms is not None:
        now = datetime.fromtimestamp(now_ms / 1000, tz=timezone.utc)
        if expires < now:
            return _fail("message_expired")
        if issued > now:
            return _fail("message_future")
    signature = message.get("signature")
    if not isinstance(signature, dict) or set(signature) != SIGNATURE_KEYS or not all(isinstance(signature[k], str) and signature[k] for k in signature):
        return _fail("signature")
    extensions = message.get("extensions", {})
    if not isinstance(extensions, dict):
        return _fail("extensions")
    for key in extensions:
        if not isinstance(key, str) or "." not in key or key.split(".", 1)[0] not in OWNER_TO_KIND:
            return _fail("extensions")
    body = message.get("body")
    if not isinstance(body, dict) or set(body) - BODY_KEYS:
        return _fail("body_field")
    try:
        if message.get("body_sha256") != _digest(body):
            return _fail("body_digest")
    except (TypeError, ValueError):
        return _fail("body_digest")
    return _validate_body(message, body, owner, now_ms)


def _validate_body(message, body, owner, now_ms):
    required = ("event_id", "event_kind", "state", "source", "scope", "subject", "source_revision",
                "generation", "observed_at_ms", "fact_expires_at_ms", "quality", "attempt", "event_sha256",
                "previous_event")
    if any(key not in body for key in required):
        return _fail("body_missing")
    if not _id(body["event_id"]) or body["event_kind"] not in EVENTS or body["state"] not in STATES:
        return _fail("body_identity")
    if body["source"] not in OWNER_TO_KIND.values() or OWNER_TO_KIND[owner] != body["source"]:
        return _fail("source_mismatch")
    if not _id(body["scope"]) or not isinstance(body["subject"], dict) or set(body["subject"]) - SUBJECT_KEYS:
        return _fail("subject")
    if body["subject"].get("kind") not in {"rank", "instance", "request", "transfer", "cell"} or not _id(body["subject"].get("id")):
        return _fail("subject")
    if body["subject"].get("instance") is not None and not _id(body["subject"]["instance"]):
        return _fail("subject")
    if not _id(body["source_revision"]) or type(body["generation"]) is not int or body["generation"] < 1:
        return _fail("generation")
    if type(body["observed_at_ms"]) is not int or type(body["fact_expires_at_ms"]) is not int:
        return _fail("fact_time")
    if body["fact_expires_at_ms"] < body["observed_at_ms"] or body["quality"] not in QUALITIES:
        return _fail("fact_time")
    if body["attempt"] != message["attempt_id"]:
        return _fail("attempt_mismatch")
    if body.get("run_id") is not None and body["run_id"] != message["run_id"]:
        return _fail("run_mismatch")
    if body.get("attempt_id") is not None and body["attempt_id"] != message["attempt_id"]:
        return _fail("attempt_mismatch")
    if body["previous_event"] is not None and not _id(body["previous_event"]):
        return _fail("previous_event")
    for key in ("rank", "tokens", "bytes"):
        if key in body and body[key] is not None and (type(body[key]) is not int or body[key] < 0):
            return _fail("body_number")
    digest_body = dict(body)
    digest_body.pop("event_sha256", None)
    if body["event_sha256"] != _digest(digest_body):
        return _fail("event_digest")
    stale = now_ms is not None and body["fact_expires_at_ms"] < now_ms
    future = now_ms is not None and body["observed_at_ms"] > now_ms
    return {"state": "stale" if stale else "future" if future else "current", "owner": owner,
            "kind": body["source"], "message": message, "body": body}


def project(raw, *, now_ms=None):
    """Validate and project a JSON array of canonical evidence messages."""
    try:
        value = decode(raw) if isinstance(raw, (bytes, bytearray)) else raw
    except Problem:
        return _fail("json")
    if not isinstance(value, list) or not value:
        return _fail("messages")
    if len(value) > MAX_MESSAGES:
        return _fail("limit")
    valid, rejected, stale, future = [], [], [], []
    seen_ids, seen_keys = {}, {}
    for message in value:
        message_id = message.get("message_id") if isinstance(message, dict) else None
        result = _validate_message(message, now_ms)
        if result["state"] == "rejected":
            rejected.append(result["reason"])
            continue
        body = result["body"]
        digest = message["body_sha256"]
        if message_id in seen_ids and seen_ids[message_id] != digest:
            rejected.append("duplicate_conflict")
            continue
        key = message["idempotency_key"]
        if key in seen_keys and seen_keys[key] != digest:
            rejected.append("idempotency_conflict")
            continue
        seen_ids[message_id] = digest
        seen_keys[key] = digest
        if result["state"] == "stale":
            stale.append(result)
        elif result["state"] == "future":
            future.append(result)
        else:
            valid.append(result)
    if len(valid) + len(stale) + len(future) > MAX_EVENTS:
        return _fail("limit")
    grouped = defaultdict(list)
    for item in valid:
        grouped[(item["message"]["run_id"], item["message"]["attempt_id"])].append(item)
    reasons = list(rejected)
    attempts = []
    for key, rows in grouped.items():
        rows.sort(key=lambda item: (item["message"]["sequence"], item["body"]["event_id"]))
        event_ids = set()
        terminals = 0
        previous = None
        sequence = None
        for row in rows:
            body = row["body"]
            if body["event_id"] in event_ids:
                reasons.append("event_duplicate")
            event_ids.add(body["event_id"])
            if sequence is not None and row["message"]["sequence"] <= sequence:
                reasons.append("sequence_rollback")
            sequence = row["message"]["sequence"]
            if previous is not None and body["previous_event"] not in (previous, None):
                reasons.append("event_chain")
            previous = body["event_id"]
            if body["event_kind"] in TERMINAL_EVENTS:
                terminals += 1
        if terminals > 1:
            reasons.append("multiple_terminal")
        attempts.append({"run_id": key[0], "attempt_id": key[1], "events": len(rows),
                         "last_event": previous, "terminal": terminals == 1,
                         "owners": sorted({row["owner"] for row in rows})})
    events = []
    for item in valid:
        body = item["body"]
        events.append({"event_id": body["event_id"], "event_kind": body["event_kind"], "state": body["state"],
                       "source": body["source"], "scope": body["scope"], "subject": body["subject"],
                       "generation": body["generation"], "observed_at_ms": body["observed_at_ms"],
                       "quality": body["quality"], "attempt": body["attempt"], "rank": body.get("rank"),
                       "tokens": body.get("tokens"), "bytes": body.get("bytes")})
    events.sort(key=lambda row: (row["observed_at_ms"], row["event_id"]))
    state = "current" if valid and not rejected and not stale and not future else "partial" if valid else "stale" if stale and not future else "rejected"
    if future and not valid:
        state = "future"
    return {"state": state, "contract": SCHEMA, "schema_version": VERSION, "message_type": MESSAGE_TYPE,
            "messages": len(value), "accepted_messages": len(valid), "events": events[:MAX_EVENTS],
            "stale_events": len(stale), "future_events": len(future), "attempts": attempts[:MAX_MESSAGES],
            "owners": sorted({row["owner"] for row in valid}), "reasons": list(dict.fromkeys(reasons))[:MAX_REASON],
            "last_event_ms": max((row["body"]["observed_at_ms"] for row in valid), default=None),
            "execution_allowed": False, "external_reuse": False}


def read(raw, *, now_ms=None):
    try:
        return project(raw, now_ms=now_ms)
    except (TypeError, ValueError, KeyError, OverflowError):
        return _fail("json")
