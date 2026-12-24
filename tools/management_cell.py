"""Local, closed reader for compute/management joins. No authority, probe or demo source."""

import json
import os
import subprocess
from pathlib import Path

from management_plan import Problem, decode, exact, integer, require

# These are local observation envelopes, not a new SDK or wire protocol.
SPEC = {
    "agent": ("tachy.warp.agent.v1", "node_agent", "heartbeat", 65536),
    "topology": ("tachy.warp.topology.v1", "linux_topology", "topology", 131072),
    "budget": ("tachy.warp.budget.v1", "host_allowance", "capacity", 131072),
    "member": ("tachy.kv.member.v1", "member_observation", "member", 65536),
    "requirements": ("tachy.infer.requirements.v1", "approved_layout", "requirements", 32768),
    "runtime": ("tachy.infer.runtime.v1", "engine_observation", "runtime", 512 * 1024),
    "deployment": ("tachy.loom.deployment.v1", "group_decision", "deployment", 32768),
    "traces": ("tachy.console.traces.v1", "authorized_window", "window", 4 * 1024 * 1024),
}
LIMITS = {k: v[-1] for k, v in SPEC.items()}
HOST = ("agent", "budget", "topology", "member")
INSTANCE = ("runtime", "deployment", "requirements")
TOTAL = 7 * 1024 * 1024
RESULT = "tachy.console.cell.v1"


def expected(plan):
    for row in plan["nodes"]:
        for key in HOST:
            if key == "member" or row["role"] == "nodev":
                yield f"{key}.{row['id']}.json", key, row
    for row in plan["instances"]:
        for key in INSTANCE:
            yield f"{key}.{row['id']}.json", key, row
    yield "traces.json", "traces", None


def _bounded(v, depth=0):
    require(depth <= 24)
    if type(v) is dict:
        for key, item in v.items():
            _bounded(key, depth + 1)
            _bounded(item, depth + 1)
    elif type(v) is list:
        for item in v:
            _bounded(item, depth + 1)
    elif isinstance(v, str):
        require(len(v) <= 512)
        try:
            v.encode("utf-8")
        except UnicodeError:
            raise Problem("format") from None
    elif v is not None and type(v) is not bool:
        require(integer(v))


def envelope(data, kind, target, now, ttl):
    _, source, key, _ = SPEC[kind]
    fields = f"schema cluster domain generation observed_at_ms source {key}"
    if kind in HOST:
        fields += " node"
        require(data.get("node") == target["id"], "identity")
    elif kind in INSTANCE:
        fields += " instance model"
        require(
            data.get("instance") == target["id"] and data.get("model") == target["model"], "identity"
        )
    exact(data, fields)
    stamp = data["observed_at_ms"]
    require(data["source"] == source, "source")
    require(integer(stamp, 1), "window")
    require(stamp <= now, "future")
    body = data[key]
    require(type(body) is dict)
    approved = kind == "requirements" or (kind == "budget" and "valid_until_ms" in body)
    if not approved and now - stamp > ttl:
        return {"state": "stale", "timestamp": stamp}
    _bounded(body)
    if approved:
        require(integer(body.get("valid_until_ms"), stamp + 1), "window")
        if now >= body["valid_until_ms"]:
            return {"state": "stale", "timestamp": stamp}
    if kind == "topology":
        require(integer(body.get("until_ms"), stamp + 1), "window")
        if now >= body["until_ms"]:
            return {"state": "stale", "timestamp": stamp}
    if kind == "agent":
        require(integer(body.get("expires_ms"), stamp + 1), "window")
        if now >= body["expires_ms"]:
            return {"state": "stale", "timestamp": stamp}
    frame = {"kind": kind, "body": body, "at": stamp, "target": target["id"] if target else ""}
    return {"state": "current", "timestamp": stamp, "frame": frame}


def _scope(operations):
    if operations.get("state") != "current":
        return None
    op = operations["data"]
    projects = {p["id"]: p["tenant"] for p in op["projects"]}
    return {
        "issuer": op["issuer"],
        "revision": op["revision"],
        "observed_at_ms": op["observed_at_ms"],
        "runs": [{**r, "tenant": projects[r["project"]]} for r in op["runs"]],
    }


def binary():
    override = os.environ.get("TACHY_CELL_REPORT_BIN")
    if override is not None:
        return Path(override)
    target = Path(__file__).resolve().parent / "cell-report" / "target"
    return Path(os.environ.get("CARGO_TARGET_DIR", target)) / "release" / "tachy-cell-report"


def project(plan, now, frames, *, physical=None, ring=False, scope=None):
    fallback = {
        "schema": RESULT,
        "state": "unavailable",
        "execution_allowed": False,
        "external_reuse": False,
    }
    program = binary()
    if not program.is_absolute() or not program.is_file():
        return fallback
    if (
        len(plan["instances"]) > 32
        or any(i["tp"] * i["pp"] > 32 for i in plan["instances"])
        or sum(i["tp"] * i["pp"] for i in plan["instances"]) > 128
    ):
        return {**fallback, "state": "over_limit"}
    request = {
        "now_ms": now,
        "plan": plan,
        "frames": frames,
        "physical": physical or {},
        "ring": ring,
        "operations": scope,
    }
    try:
        payload = json.dumps(request, separators=(",", ":"), allow_nan=False).encode()
        if len(payload) > 8 * 1024 * 1024:
            return {**fallback, "state": "over_limit"}
        child = subprocess.run(
            [str(program)],
            input=payload,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env={},
            timeout=4,
            check=False,
        )
        require(child.returncode == 0 and len(child.stdout) <= 12 * 1024 * 1024)
        result = decode(child.stdout)
        require(
            type(result) is dict
            and result.get("schema") == RESULT
            and result.get("now_ms") == now
            and result.get("execution_allowed") is False
            and result.get("external_reuse") is False
        )
        return result
    except (OSError, ValueError, subprocess.TimeoutExpired, RecursionError):
        return fallback


def validate_body(plan, name, result, now):
    require(result["state"] == "current", "只接收当前观测")
    report = project(plan, now, {name: result["frame"]})
    require(report.get("state") == "available", "计算联合核对程序不可用或清单过大")
    require(not report["rejected"], "观测内容未通过组件检查")


def report(plan, files, hosts, domain, operator, now, ttl, history):
    """Keep only independent small summaries. Never return unchecked input to the Web."""
    frames = {}
    tracked = []
    anchors = {}
    expiry = []
    for name, kind, _ in expected(plan):
        if name not in files:
            continue
        tracked.append(name)
        frame = files[name].pop("frame", None)
        if frame:
            last = history.get(name)
            anchor = files[name].pop("continuity", None)
            if anchor:
                anchors[name] = anchor
            continuous = anchor is not None and anchor == history.get(("anchor", name))
            if last and last["at"] >= frame["at"] and _fingerprint(last) != _fingerprint(frame):
                files[name] = {"state": "rejected", "reason": "revision"}
                continue
            if (
                last
                and frame["at"] > last["at"]
                and not advances(kind, last, frame, continuous=continuous)
            ):
                files[name] = {"state": "rejected", "reason": "revision"}
                continue
            frames[name] = frame
    physical = {
        h["id"]: {
            "ram": (h["host"]["data"]["ram"] or {}).get("total_bytes"),
            "devices": {g["index"]: g["total_mib"] << 20 for g in h["host"]["data"]["gpus"] or []},
        }
        for h in hosts
        # A missing RAM sample alone must not erase a complete, matching GPU inventory.
        if h["host"]["state"] == "current"
        or (h["host"]["state"] == "partial" and h["host"].get("reason") == "partial")
    }
    ring = domain.get("state") == "current" and domain["data"]["ring"] == "consistent"
    cell = project(plan, now, frames, physical=physical, ring=ring, scope=_scope(operator))
    for name, frame in frames.items():
        if cell["state"] != "available" or name in cell["rejected"]:
            files[name] = {"state": "rejected", "reason": "component"}
        else:
            history[name] = frame
            if frame["kind"] == "agent":
                history[("anchor", name)] = anchors.get(name)
    for sample in [domain, operator, *(h["host"] for h in hosts)]:
        if sample.get("state") in ("current", "partial"):
            expiry.append(sample["timestamp"] + ttl + 1)
    if cell.get("expires_ms") is not None:
        expiry.append(cell["expires_ms"])
    cell["expires_ms"] = min(expiry, default=None)
    cell["sources"] = [{"file": name, **files[name]} for name in tracked]
    return cell, tracked


def _fingerprint(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


def advances(kind, last, next_frame, *, continuous=False):
    """Partial order inside an unchanged plan. A new session is never inferred from a late heartbeat."""
    a, b = last["body"], next_frame["body"]
    if kind == "agent":
        if a["environment"] != b.get("environment"):
            return integer(b.get("environment"), a["environment"] + 1)
        if not continuous and next_frame["at"] >= a["expires_ms"]:
            return False
        if not integer(b.get("sequence"), a["sequence"] + 1):
            return False
        # Match Warp's sticky loss rule. The exact roster stays fixed for this enrollment.
        if type(b.get("processes")) is not list or len(a["processes"]) != len(b["processes"]):
            return False
        allowed = {
            "starting": {"running", "draining", "stopped", "failed", "lost"},
            "running": {"draining", "stopped", "failed", "lost"},
            "draining": {"stopped", "failed", "lost"},
        }
        for old in a["processes"]:
            new = next(
                (
                    p
                    for p in b["processes"]
                    if type(p) is dict and p.get("instance") == old.get("instance")
                ),
                None,
            )
            if not new or new.get("epoch") != old["epoch"] or new.get("cards") != old["cards"]:
                return False
            if new.get("state") != old["state"] and new.get("state") not in tuple(
                allowed.get(old["state"], ())
            ):
                return False
        return True
    if kind == "deployment":
        if not (integer(b.get("term"), a["term"]) and integer(b.get("deployment"), a["deployment"])):
            return False
        if a["deployment"] == b["deployment"]:
            return (
                all(a[k] == b.get(k) for k in ("layout", "term", "attempt", "expires_ms"))
                and (a["decision"] == "pending" or a["decision"] == b.get("decision"))
                and _participants_advance(a["participants"], b.get("participants"))
            )
    if kind in ("requirements", "runtime"):
        return integer(b.get("deployment"), a["deployment"]) and (
            b["deployment"] > a["deployment"] or a["layout"] == b.get("layout")
        )
    if kind == "member":
        return (
            integer(b.get("epoch"), a["epoch"])
            and integer(b.get("ring"), a["ring"])
            and (
                b["epoch"] != a["epoch"]
                or all(b.get(k) == a.get(k) for k in ("owner", "process", "environment"))
            )
        )
    if kind in ("budget", "topology"):
        return integer(b.get("environment"), a["environment"])
    if kind == "traces":
        return (
            b.get("issuer") == a["issuer"]
            and integer(b.get("revision"), a["revision"])
            and integer(b.get("operations_at_ms"), a["operations_at_ms"])
        )
    return True


def _participants_advance(previous, current):
    # Atomically observed subsets may become more complete, but a vanished
    # participant must not erase a fence or an acknowledged release.
    if type(current) is not list or len(current) > 32:
        return False
    order = ("reserved", "prepared", "active", "fenced", "released")
    for row in previous:
        other = next((p for p in current if type(p) is dict and p.get("node") == row["node"]), None)
        if not other or row.get("phase") not in order or other.get("phase") not in order:
            return False
        if not integer(other.get("observed_at_ms"), row["observed_at_ms"]):
            return False
        if row["environment"] != other.get("environment"):
            return False
        if row.get("process") is not None and other.get("process") not in (row["process"], None):
            return False
        if order.index(other["phase"]) < order.index(row["phase"]):
            return False
    return True
