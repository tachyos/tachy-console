"""One opt-in local artifact grant. Only the Host supplies signed source ranges.

Package bytes live in a separate bounded SQLite row, not in the history or UI.
The journal owns the transaction, proposed revision, receipt and scope. This is
a synthetic grant, never a tenant login or a production artifact reference.
"""
from __future__ import annotations

import hashlib
import re
import sqlite3
from dataclasses import dataclass

TARGET = "window-1"
TOTAL, CUT = 410, 192
DIGEST = "a32f80f1091deaf482ea1c87da0b896c2a567a87226b2549141347acb0a0cf96"
PART = "3ce3967d1dc1ef0b46ea0a89cddbd2aa83e49a5e52c30863ae690946fc1541dd"
DAMAGED = "740795f87f6899e3a8548cf64574aacb015d045bdb4cc6e8da9baad7eea0c9a4"
MODEL = "sha256:ec60cda5305c3c975fca0266faa85c1a329f72c6c3a2fab0f61c7814839b09cf"
# Host-generated address covers source, version, tenant, project, policy,
# isolation domain, issuer, audience, key, subject and revocation epoch.
SLOT = "914f0ae20cccdb1f64f2734fd9284d31f84e71150c477372fa6f6da1d159ed9d"
REFERENCE = "factory-lab/window-1@sha256:" + DIGEST
_PHASES = {"paused", "quarantine", "invalid", "verified", "published", "cancelled",
           "revoked", "purged"}
_ALLOWED = {
    "pkg_start": {None, "cancelled", "invalid"},
    "pkg_resume": {"paused"},
    "pkg_fault": {"paused"},
    "pkg_verify": {"quarantine"},
    "pkg_publish": {"verified"},
    "pkg_cancel": {"paused", "quarantine", "invalid", "verified"},
    "pkg_revoke": _PHASES - {"revoked", "purged", "cancelled"},
    "pkg_purge": {"revoked"},
}
ACTIONS = frozenset(_ALLOWED)
USES = frozenset({"staged", "published", "canary", "failed", "active"})


_PRIVATE = frozenset({"package", "delivery", "held", "chunk", "parameters", "public_key_hex",
                      "signature_hex", "verified_delivery", "data_path"})


def check_projection(view):
    """Reject transfer inputs echoed by an incompatible adapter before hashing the view."""
    if type(view) is not dict or view.keys() - {
            "source", "revision", "layout", "nodes", "flow", "observed_ms", "online_gpus",
            "ready_groups", "pending_gpus", "groups", "runs", "rollout", "next_work", "command_denied"}:
        raise ValueError("unexpected projection field")
    pending = [view]
    while pending:
        item = pending.pop()
        if type(item) is dict:
            if not _PRIVATE.isdisjoint(item):
                raise ValueError("private transfer material in projection")
            pending.extend(item.values())
        elif type(item) is list:
            pending.extend(item)


def _digest(data):
    return hashlib.sha256(data).hexdigest()


class Denied(Exception):
    def __init__(self, code, reason):
        super().__init__(reason)
        self.code = code


@dataclass(frozen=True)
class Update:
    record: dict
    data: bytes
    reason: str


def validate(state):
    if "package" not in state:
        return
    record = state["package"]
    if (type(record) is not dict or record.keys() != {
            "status", "attempt", "since", "received", "total", "expected", "observed",
            "model_digest", "reference", "grant_epoch"}
            or any(type(record[k]) is not int for k in
                   ("attempt", "since", "received", "total", "grant_epoch"))
            or not 2 <= record["attempt"] <= record["since"] <= state["revision"]
            or record["total"] != TOTAL or record["expected"] != DIGEST
            or record["model_digest"] != MODEL or record["status"] not in _PHASES):
        raise ValueError("invalid package checkpoint")
    status, length = record["status"], record["received"]
    current = state.get("rollout", {}).get("phase")
    if (length not in (0, CUT, TOTAL)
            or (length == 0) != (status in ("cancelled", "purged"))
            or (status == "paused" and length != CUT)
            or (length == CUT and status not in ("paused", "revoked"))
            or not re.fullmatch("[a-f0-9]{64}", record["observed"])
            or (length == 0) != (record["observed"] == _digest(b""))
            or (length == CUT and record["observed"] != PART)
            or (length == TOTAL and record["observed"] not in (DIGEST, DAMAGED))
            or (status == "paused") != (record["attempt"] == record["since"])
            or (status in ("verified", "published") and record["observed"] != DIGEST)
            or (status == "invalid" and record["observed"] == DIGEST)
            or record["reference"] != (REFERENCE if status == "published" else "")
            or record["grant_epoch"] != (2 if status in ("revoked", "purged") else 1)
            or (current in USES and status != "published")
            or (current == "interrupted" and status not in ("published", "revoked"))):
        raise ValueError("inconsistent package checkpoint")


def _load(db, record):
    row = db.execute("SELECT attempt,updated,data FROM lab_package WHERE slot=?", (SLOT,)).fetchone()
    if not record["received"]:
        return b"" if row is None else None
    if (row is None or row["attempt"] != record["attempt"] or row["updated"] != record["since"]
            or type(row["data"]) is not bytes or len(row["data"]) != record["received"]
            or _digest(row["data"]) != record["observed"]):
        return None
    return row["data"]


def intact(db, record):
    return _load(db, record) is not None


def persist(db: sqlite3.Connection, update: Update):
    if not db.in_transaction:
        raise ValueError("package transaction required")
    record, data = update.record, update.data
    if data:
        if len(data) != record["received"] or _digest(data) != record["observed"]:
            raise ValueError("package write differs from proposed bytes")
        db.execute("INSERT OR REPLACE INTO lab_package(slot,attempt,updated,data) VALUES(?,?,?,?)",
                   (SLOT, record["attempt"], record["since"], data))
    elif record["received"]:
        # A withdrawal must remain possible even if a cache row was damaged.
        # Do not repair the missing data from the built-in source.
        if record["status"] != "revoked":
            raise ValueError("missing package")
    else:
        db.execute("DELETE FROM lab_package WHERE slot=?", (SLOT,))


def _call(projector, clock, op, data):
    try:
        reply = projector({"catalog": {"op": op, "clock": clock, "epoch": 1, "held": list(data)}})
        if (type(reply) is not dict or reply.keys() != {
                "source", "result", "slot", "epoch", "offset", "total", "chunk",
                "expected", "observed", "model_digest"}
                or reply["source"] != "tachy.factory.package.v1"
                or any(type(reply[k]) is not int for k in ("offset", "total", "epoch"))
                or reply["slot"] != SLOT or reply["epoch"] != 1 or reply["total"] != TOTAL
                or reply["model_digest"] != MODEL or reply["offset"] != len(data)
                or reply["expected"] != DIGEST or reply["observed"] != _digest(data)
                or type(reply["chunk"]) is not list
                or any(type(x) is not int or not 0 <= x <= 255 for x in reply["chunk"])):
            raise ValueError
        if op == "read":
            size = CUT if not data else TOTAL - CUT
            if reply["result"] != "range" or len(reply["chunk"]) != size:
                raise ValueError
            return bytes(reply["chunk"])
        result = "valid" if _digest(data) == DIGEST else "mismatch"
        if reply["chunk"] or reply["result"] != result or len(data) != TOTAL:
            raise ValueError
        return result
    except Exception as exc:
        raise Denied("package_unavailable", "本机受控源或签名证据不可用。请核对程序版本和暂存区。") from exc


def delivery(db, state):
    """Only consumed by a fresh Rust projection, never serialized to the client."""
    record = state["package"]
    if record["status"] != "published":
        raise Denied("package_required", "请先在模型仓库完成续传、验包并确认发布引用。")
    data = _load(db, record)
    if not data or _digest(data) != DIGEST:
        raise Denied("package_drift", "已发布的缓存与记录不符。已阻断新使用，请撤回并核对原发布。")
    return {"epoch": record["grant_epoch"], "held": list(data)}


def propose(db, state, action, projector):
    old = state.get("package", {})
    status = old.get("status")
    rollout = state.get("rollout", {}).get("phase")
    if status not in _ALLOWED[action]:
        if status in ("revoked", "purged"):
            raise Denied("package_revoked", "本轮许可已撤回，不能重用。请另开独立演练。")
        raise Denied("package_phase", "当前传输阶段不支持这一步，请在模型仓库核对最新状态。")
    if action in ("pkg_start", "pkg_purge") and rollout and rollout != "restored":
        raise Denied("package_busy", "还有发布绑定，先中止候选或核销原组并回退基线。")
    clock = state["revision"] + 1
    attempt = old.get("attempt", clock)
    data = _load(db, old) if old else b""
    if data is None and action not in ("pkg_revoke", "pkg_cancel", "pkg_purge"):
        raise Denied("package_drift", "暂存字节与上次记录不符，请先取消或撤回。")
    if action == "pkg_start":
        attempt, status = clock, "paused"
        data = _call(projector, clock, "read", b"")
        if _digest(data) != PART:
            raise Denied("package_drift", "第一段与受控源不符，未接收。")
        reason = "从签名测试源接收前 192 字节后中断。本库后续 v2 发布将只使用获准缓存。"
    elif action in ("pkg_resume", "pkg_fault"):
        chunk = _call(projector, clock, "read", data)
        if _digest(data + chunk) != DIGEST:
            raise Denied("package_drift", "来源与冻结版本不一致，已停止续传。")
        status = "quarantine"
        reason = "从偏移 192 续传余下 218 字节。完整包保留在隔离区，待独立核验。"
        if action == "pkg_fault":
            chunk = chunk[:-1] + bytes([chunk[-1] ^ 1])
            reason = "仅在本次续传末尾修改一个字节，供下一步检验摘要差异。不会修改来源。"
        data += chunk
    elif action in ("pkg_verify", "pkg_publish"):
        verdict = _call(projector, clock, "check", data)
        if verdict == "mismatch":
            status = "invalid"
            reason = "包摘要不符。只记录失败并隔离，不签出引用。可重新接收。"
        elif action == "pkg_verify":
            status = "verified"
            reason = "包与模型摘要、测试签名、范围、组件清单、许可和后端一致。尚未发布引用。"
        else:
            status = "published"
            reason = "再次核验后发布不可变引用，仅供本库 v2 灰度。不会排空节点或启用模型。"
    elif action == "pkg_cancel":
        data, status = b"", "cancelled"
        reason = "移除本轮暂存，保留审计记录。再次接收从零开始。"
    elif action == "pkg_revoke":
        status = "revoked"
        reason = "撤回本库 v2 来源许可，后续不能续传或重新发布。需要重做时请另开独立演练。"
    else:
        data, status = b"", "purged"
        reason = "移除当前缓存记录，保留撤回标记与历史摘要。该操作不保证物理擦除。"
    record = {
        "status": status, "attempt": attempt, "since": clock, "total": TOTAL,
        "received": len(data) if data is not None else old["received"],
        "observed": _digest(data) if data is not None else old["observed"],
        "expected": DIGEST, "model_digest": MODEL,
        "reference": REFERENCE if status == "published" else "",
        "grant_epoch": 2 if status in ("revoked", "purged") else 1,
    }
    return Update(record, data or b"", reason)
