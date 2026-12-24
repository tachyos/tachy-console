"""Build a read-only, bounded snapshot. Never retain the previous observation on error."""
from __future__ import annotations

from collections import Counter
import os
from pathlib import Path
import time

import management_cell as cell
import management_evidence as evidence
import management_ingress as ingress
import management_profiles as profiles
import management_records as records
from management_plan import MAX_INT, Problem, decode, read_bytes, summary
from management_samples import SOURCE, TTL_MS, inspect, throughput

LIMITS = {**cell.LIMITS, **profiles.LIMITS, "link": 4096, "operations": records.LIMIT, "model":4096, "host": 65536, "pool": 4096, "domain": 16384, "connector": 4096, "candidate": 4096, "evidence": 4 * 1024 * 1024, **dict.fromkeys(SOURCE, 4096)}
MAX_ENTRIES = 1280

# Stable management reason vocabulary consumed by Console and offline reports.
# Values are intentionally short identifiers. Human labels remain in the UI.
READINESS_REASONS = {
    "unknown", "stale", "member_unavailable", "count_missing",
    "count_incompatible", "generation_mismatch", "layout_mismatch",
    "precision_mismatch", "state_incomplete", "budget_exceeded",
    "waiting_release", "consumption_unobserved", "execution_not_authorized",
    "local_fallback_only", "not_registered",
}


def readiness_report(cell, observations, budget, *, scope, domain_name, generation, planned_members, observed_at_ms, expires_at_ms):
    """Return a bounded, source-neutral readiness summary for management clients.

    This is a summary of evidence already present in the read-only snapshot. It
    never upgrades an unknown value, and it never imports demo or synthetic data.
    """
    state = cell.get("state", "unknown") if isinstance(cell, dict) else "unknown"
    reasons = []
    counts = {"planned_members": planned_members, "observed_members": 0, "instances": 0, "ranks": 0, "requests": 0}
    if state != "available":
        reasons.append("unknown" if state in ("missing", "disabled", "unavailable") else "stale")
    domain = observations.get("domain") if isinstance(observations, dict) else None
    if not isinstance(domain, dict) or domain.get("state") != "current":
        reasons.append("member_unavailable")
    if budget is None:
        reasons.append("unknown")
    observed_evidence = observations.get("evidence") if isinstance(observations, dict) else None
    if not isinstance(observed_evidence, dict) or observed_evidence.get("state") in (None, "missing", "rejected", "stale", "future", "partial"):
        reasons.append("consumption_unobserved")
    if isinstance(cell, dict):
        nodes = cell.get("nodes") or []
        instances = cell.get("instances") or []
        counts["planned_members"] = max(counts["planned_members"], len(nodes))
        counts["observed_members"] = sum(1 for node in nodes if isinstance(node.get("member"), dict))
        counts["instances"] = len(instances)
        for view in instances:
            workers = view.get("workers") or []
            counts["ranks"] += len(workers)
            diagnosis = view.get("diagnosis") or {}
            if diagnosis.get("targets_ready") is False:
                reasons.extend(str(x) for x in diagnosis.get("reasons") or [] if str(x) in READINESS_REASONS)
            for worker in workers:
                for key in ("reason",):
                    value = worker.get(key)
                    if value in READINESS_REASONS:
                        reasons.append(value)
                for group in worker.get("groups") or []:
                    value = group.get("reason")
                    if value in READINESS_REASONS:
                        reasons.append(value)
    if isinstance(observed_evidence, dict) and observed_evidence.get("state") == "current":
        counts["requests"] = len(observed_evidence.get("attempts") or [])
    # Preserve first-seen order while bounding the response.
    unique = list(dict.fromkeys(reasons))[:16]
    domain_data = (observations.get("domain") or {}).get("data") if isinstance(observations, dict) else None
    revision = (domain_data or {}).get("source_revision") or (domain_data or {}).get("revision") or "unknown"
    if not isinstance(revision, str):
        revision = str(revision)
    if len(revision) < 7:
        revision = "unknown"
    source = {"kind": "console", "revision": revision, "generation": generation,
              "observed_at_ms": observed_at_ms, "expires_at_ms": expires_at_ms}
    return {
        "schema": "tachy.console.readiness.v1",
        "contract": "tachy.cell-readiness/v1",
        "mode": "management",
        "synthetic": False,
        "subject": {"kind": "cell", "id": scope, "cluster": scope, "domain": domain_name},
        "state": "ready" if state == "available" and not unique else "pending",
        "reasons": unique,
        "counts": counts,
        "scope": scope,
        "domain": domain_name,
        "generation": generation,
        "source": source,
        "source_revision": revision,
        "source_state": "unknown" if revision == "unknown" else "current",
        "observed_at_ms": observed_at_ms,
        "expires_at_ms": expires_at_ms,
        "execution_allowed": False,
        "external_reuse": False,
    }


def open_directory(path):
    return os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)


def expected(plan):
    yield from cell.expected(plan)
    yield "operations.json", "operations", None
    yield "domain.json", "domain", None
    yield "evidence.json", "evidence", None
    for row in plan["nodes"]:
        for key in ("host", "link", "pool"):
            yield f'{key}.{row["id"]}.json', key, row
    for row in plan["models"]:
        yield f'model.{row["id"]}.json', "model", row
        for kind in profiles.OBJECTIVES:
            yield f'{kind}.{row["id"]}.json', kind, row
    for row in plan["instances"]:
        for key in ("connector", "candidate", *SOURCE):
            yield f'{key}.{row["id"]}.json', key, row


def _read(fd, filename, kind, target, plan, now, sizes):
    try:
        raw = read_bytes(filename, LIMITS[kind], directory=fd)
        if kind in profiles.OBJECTIVES:
            sizes["history"] += len(raw)
            if sizes["history"] > 16*1024*1024:
                return {"state": "rejected", "reason": "limit"}
        if kind in cell.SPEC:
            sizes["cell"] += len(raw)
            if sizes["cell"] > cell.TOTAL:
                return {"state": "rejected", "reason": "limit"}
        data = decode(raw)
    except FileNotFoundError:
        return {"state": "missing"}
    except (OSError, Problem):
        return {"state": "rejected", "reason": "file"}
    if kind == "evidence":
        return evidence.read(raw, now_ms=now)
    sample = inspect(data, kind, target, plan, now)
    if kind == "agent" and "frame" in sample:
        sample["continuity"] = ingress.origin(fd, filename, raw)
    return sample


def _scan(plan, path, now):
    info = {"state": "disabled", "unrecognized": 0}
    observed = {}
    if path is None:
        return info, observed
    try:
        fd = open_directory(path)
        try:
            sizes = {"cell": 0, "history": 0}
            wanted = {name: (kind, item) for name, kind, item in expected(plan)}
            # Exact names prevent a case-insensitive volume from aliasing identifiers.
            with os.scandir(fd) as entries:
                for index, entry in enumerate(entries):
                    if index >= MAX_ENTRIES:
                        return {"state": "over_limit", "unrecognized": 0}, {}
                    filename = entry.name
                    if filename in wanted:
                        kind, item = wanted[filename]
                        observed[filename] = _read(fd, filename, kind, item, plan, now, sizes)
                    elif not filename.startswith("."):
                        info["unrecognized"] += 1
            if sizes["history"] > 16*1024*1024:
                for name in observed:
                    if wanted[name][0] in profiles.OBJECTIVES:
                        observed[name] = {"state": "rejected", "reason": "limit"}
            if sizes["cell"] > cell.TOTAL:
                for name in observed:
                    if wanted[name][0] in cell.SPEC:
                        observed[name] = {"state": "rejected", "reason": "limit"}
            info["state"] = "configured"
        finally:
            os.close(fd)
    except OSError:
        info["state"] = "unavailable"
        observed.clear()
    return info, observed


def _aggregate(instances):
    rows = [row["live"]["data"] for row in instances if row["live"]["state"] == "current"]
    result = dict(observed_instances=len(rows), output_tps=None, tps_per_gpu=None, elapsed_ms=None,
                  state="no_instances" if not instances else "incomplete")
    if rows and len(rows) == len(instances):
        if len({r["model"] for r in rows}) != 1:
            result["state"] = "mixed_models"
            return result
        intervals = {(r["start_ms"], r["end_ms"]) for r in rows}
        if len(intervals) != 1:
            result["state"] = "unaligned"
            return result
        start, end = intervals.pop()
        total = sum(r["metrics"]["output_tokens"] for r in rows)
        if total > MAX_INT:
            result["state"] = "over_limit"
            return result
        cards = sum(r["gpus"] for r in rows)
        result.update(output_tps=throughput(total, end - start), tps_per_gpu=throughput(total, end - start, cards),
                      elapsed_ms=end - start, state="current")
    return result


def connector_budget(totals):
    """One scheduler per instance, one worker per card. No session is opened.

    TachyKV 68dddbf4, src/slice/tachykv_vllm_connector.py:_open_channels
    and src/client/tachykv_client.c:connect_common. GPU sessions supply an external
    buffer. CPU sessions register the full default TKV_MAX_KEYS region.
    """
    if (totals["nodev"], totals["kvbox"]) != (4, 2):
        return None
    members = totals["hosts"]  # Ring members with weight zero also have channels.
    stride = (4 * 1024 * 1024 + 512 + 4095) & ~4095
    gpu = members * (64 * stride + 4096)
    host = members * (4096 * stride + 64)
    workers = totals["allocated_gpus"]
    schedulers = totals["instances"]
    count = workers + schedulers
    assigned = (dict(workers=workers, schedulers=schedulers, sessions_per_member=count,
                     sessions=count * members, gpu_bytes=workers * gpu, host_bytes=schedulers * host)
                if schedulers else None)
    return dict(source="tachykv-68dddbf4", per_worker_gpu_bytes=gpu, per_scheduler_host_bytes=host,
                assigned=assigned)


def snapshot(plan, path: Path | None, *, now=None, previous=None, history=None):
    now = time.time_ns() // 1_000_000 if now is None else now
    directory, files = _scan(plan, path, now)
    missing = "missing" if directory["state"] == "configured" else directory["state"]
    status = Counter()
    checks = []

    def sample(kind, row=None):
        name = f'{kind}.{row["id"]}.json' if row else f"{kind}.json"
        result = files.get(name, {"state": missing})
        status[result["state"]] += 1
        if result["state"] in ("stale", "partial", "error", "rejected"):
            checks.append({"file": name, "state": result["state"], "reason": result.get("reason")})
        return result

    operations = files.get("operations.json", {}).get("data")
    if (operations is not None and previous is not None and previous["generation"] == plan["generation"]
            and previous != operations and not records.advances(previous, operations)):
        files["operations.json"] = dict(state="rejected", reason="revision")
    operator = sample("operations")
    domain = sample("domain")
    hosts = [{"id": n["id"], "host": sample("host", n), "link": sample("link", n), "pool": sample("pool", n)} for n in plan["nodes"]]
    models = [{"id": m["id"], "config": sample("model", m)} for m in plan["models"]]
    engines = [{"id": i["id"], **{k: sample(k, i) for k in ("connector", "candidate", *SOURCE)}} for i in plan["instances"]]
    measured = [r["host"]["data"] for r in hosts if r["host"]["state"] in ("partial", "current")]
    counts = dict(hosts_with_ram=sum(h["ram"] is not None for h in measured),
                  visible_gpus=sum(len(h["gpus"] or []) for h in measured),
                  pools=sum(r["pool"]["state"] == "current" for r in hosts),
                  evidence_events=0, evidence_attempts=0,
                  **_aggregate(engines))
    history_by_model = []
    for model in plan["models"]:
        pair = {k:sample(k,model) for k in profiles.OBJECTIVES if f'{k}.{model["id"]}.json' in files}
        history_by_model.append({"model":model["id"], **pair})
    joined, tracked = cell.report(plan, files, hosts, domain, operator, now, TTL_MS,
                                  {} if history is None else history)
    joined["profiles"] = history_by_model
    evidence_view = sample("evidence")
    if evidence_view.get("state") == "current":
        counts["evidence_events"] = len(evidence_view.get("events") or [])
        counts["evidence_attempts"] = len(evidence_view.get("attempts") or [])
    for name in tracked:
        result = files[name]
        status[result["state"]] += 1
        if result["state"] != "current":
            checks.append({"file":name, "state":result["state"], "reason":result.get("reason")})
    totals = summary(plan)
    budget = connector_budget(totals)
    observations = dict(hosts=hosts, models=models, engines=engines, domain=domain, evidence=evidence_view,
                        counts=counts, files=status,
                        checks=checks)
    return dict(schema="tachy.console.management.v1", mode="management", now_ms=now, ttl_ms=TTL_MS,
                configuration="configured", plan=plan, totals=totals, directory=directory,
                connector_budget=budget, readiness=readiness_report(
                    joined, observations, budget, scope=plan["cluster"], domain_name=plan["domain"],
                    generation=plan["generation"], planned_members=len(plan["nodes"]), observed_at_ms=now, expires_at_ms=now + TTL_MS),
                operations=operator, cell=joined, observations=observations, execution_evidence=evidence_view,
                execution_allowed=False)
