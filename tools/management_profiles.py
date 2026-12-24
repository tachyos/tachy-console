"""Historical evidence for a single model and one measurement objective.

The source is an operator-approved, de-identified experiment. Nothing here
refreshes a live counter, registers a model, issues a grant or computes profit.
"""

import re
from fractions import Fraction

from management_plan import MAX_INT, exact, identifier, integer, require

SCHEMA = "tachy.console.profile.v1"
OBJECTIVES = {"latency": "ttft", "throughput": "tps"}
VARIANTS = ("A0", "A1", "B0", "B1", "B2", "B3", "C1", "C2", "C3", "D1")
LIMITS = dict.fromkeys(OBJECTIVES, 2 * 1024 * 1024)
PLAN = (
    "revision tokenizer hardware layout backend weights compute kv workload seed warmup "
    "requests concurrency rate_milli ttft_us tpot_us minimum_basis_points"
)
CYCLE = "pair path apc external control start_ms end_ms engines clients quality_checked"


def _conditions(value, target):
    exact(value, PLAN)
    for key in ("revision", "tokenizer", "hardware", "layout", "backend"):
        v = value[key]
        require(type(v) is str and re.fullmatch("[0-9a-f]{64}", v))
    for key in ("weights", "compute", "kv"):
        require(value[key] in ("FP16", "BF16", "FP8", "FP4", "FP8_DS_MLA", "INT8", "INT4", "mixed"))
    require(target["precision"] in (None, value["weights"]))
    if target["precision"] == "FP16":
        require(value["compute"] == value["kv"] == "FP16")
    require(identifier(value["workload"]))
    for key in ("seed", "warmup"):
        require(integer(value[key]))
    for key in ("ttft_us", "tpot_us", "concurrency", "rate_milli"):
        require(integer(value[key], 1))
    require(integer(value["requests"], 1, 16384) and integer(value["minimum_basis_points"], 1, 10000))


def _quantiles(samples):
    # Nearest rank of complete raw client values. Never average engine p95s.
    if not samples:
        return [None] * 3
    samples.sort()
    return [float(samples[(len(samples) * p - 1) // 100] / 1000) for p in (50, 95, 99)]


def _clients(rows, conditions, elapsed):
    require(type(rows) is list and len(rows) <= conditions["requests"])
    seen = set()
    ttft, tpot = [], []
    failed = cancelled = delivered = qualified = qualified_tokens = 0
    for r in rows:
        exact(r, "sequence state sent_us first_generated_us last_generated_us delivered")
        idx = r["sequence"]
        require(integer(idx, 0, conditions["requests"] - 1) and idx not in seen)
        seen.add(idx)
        sent, first, last, size = (
            r[k] for k in ("sent_us", "first_generated_us", "last_generated_us", "delivered")
        )
        require(integer(sent, 0, elapsed * 1000))
        require(r["state"] in ("succeeded", "failed", "cancelled"))
        if r["state"] != "succeeded":
            require(first is last is size is None)
            failed += r["state"] == "failed"
            cancelled += r["state"] == "cancelled"
            continue
        require(integer(first, sent, elapsed * 1000) and integer(last, first, elapsed * 1000))
        require(integer(size, 1) and (size != 1 or first == last))
        ttft.append(first - sent)
        delivered += size
        gap = Fraction(last - first, size - 1) if size > 1 else None
        if gap is not None:
            tpot.append(gap)
        if first - sent <= conditions["ttft_us"] and (gap is None or gap <= conditions["tpot_us"]):
            qualified += 1
            qualified_tokens += size
    require(delivered <= MAX_INT)
    complete = len(rows) == conditions["requests"]
    return {
        "count": len(rows),
        "complete": complete,
        "succeeded": len(ttft),
        "failed": failed,
        "cancelled": cancelled,
        "delivered": delivered if complete else None,
        "slo_tokens": qualified_tokens if complete else None,
        "qualified": qualified if complete else None,
        "meets": qualified * 10000 >= len(rows) * conditions["minimum_basis_points"]
        if complete
        else None,
        "ttft_ms": _quantiles(ttft) if complete else None,
        "tpot_ms": _quantiles(tpot) if complete else None,
    }


def _engines(rows, instances, plan, now, cycle, check):
    require(type(rows) is list and len(rows) <= len(instances))
    seen = set()
    tokens = cards = 0
    reasons = set()
    for engine in rows:
        require(type(engine) is dict)
        name = engine.get("instance")
        require(identifier(name) and name not in seen and name in instances, "identity")
        seen.add(name)
        source = engine.get("source")
        require(source in ("prometheus_file", "prometheus"), "source")
        # Historical live exports are verified against their own original end.
        end = engine.get("end_ms")
        require(integer(end, 0, now), "window")
        kind = "offline" if source == "prometheus_file" else "live"
        result = check(
            engine, kind, instances[name], plan, now if engine.get("error") is not None else end
        )
        if result["state"] not in ("historical", "current"):
            reasons.add("counter_invalid")
            continue
        if (engine["start_ms"], end) != (cycle["start_ms"], cycle["end_ms"]):
            reasons.add("unaligned")
        metrics = engine["metrics"]
        if not cycle["apc"] and metrics["prefix_hits"]:
            reasons.add("native_conflict")
        if not cycle["external"] and metrics["external_hits"]:
            reasons.add("native_conflict")
        if cycle["path"] == "B0" and metrics["external_hits"] != 0:
            reasons.add("native_conflict")
        tokens += metrics["output_tokens"]
        cards += engine["gpus"]
    if not instances or len(instances) != len(seen):
        reasons.add("incomplete")
    require(tokens <= MAX_INT)
    return tokens, cards, reasons


def _run(r, plan, instances, target, at, check, rate):
    exact(r, CYCLE)
    tag = r["path"]
    require(tag in VARIANTS and integer(r["pair"], 1, 1024))
    require(
        type(r["apc"]) is bool and type(r["external"]) is bool and type(r["quality_checked"]) is bool
    )
    require(r["apc"] == (tag != "A0") and r["external"] == (tag not in ("A0", "A1")))
    _conditions(r["control"], target)
    start, end = r["start_ms"], r["end_ms"]
    require(integer(start, 1) and integer(end, start + 1000, min(at, start + 300_000)), "window")
    span = end - start
    tokens, cards, errors = _engines(r["engines"], instances, plan, at, r, check)
    client = _clients(r["clients"], r["control"], span)
    consistent = not errors
    if not client["complete"]:
        errors.add("clients_missing")
    if not r["quality_checked"]:
        errors.add("quality_unknown")
    if client["meets"] is False:
        errors.add("slo_miss")
    if consistent and client["delivered"] is not None and client["delivered"] > tokens:
        errors.add("delivery_mismatch")
    # No keys, environment fingerprints or individual client rows in the projection.
    return {
        "pair": r["pair"],
        "path": tag,
        "start_ms": start,
        "end_ms": end,
        "errors": sorted(errors),
        "client": client,
        "instances": len(r["engines"]),
        "cards": cards if consistent else None,
        "output_tokens": tokens if consistent else None,
        "output_tps": rate(tokens, span) if consistent else None,
        "per_gpu": rate(tokens, span, cards) if consistent else None,
        "slo_tps": rate(client["slo_tokens"], span) if client["complete"] else None,
        "a1_delta_ms": None,
        "a1_delta_tps": None,
    }


def check_profile(data, kind, target, plan, now, check, rate):
    exact(data, "schema cluster domain generation source observed_at_ms model objective rounds")
    require(data["source"] == "approved_history" and data["objective"] == OBJECTIVES[kind], "source")
    require(data["model"] == target["id"], "identity")
    at = data["observed_at_ms"]
    require(integer(at, 1, now), "window")
    rows = data["rounds"]
    require(type(rows) is list and 1 <= len(rows) <= 64)
    instances = {i["id"]: i for i in plan["instances"] if i["model"] == target["id"]}
    output = []
    grouped = {}
    prev = 0
    for row in rows:
        report = _run(row, plan, instances, target, at, check, rate)
        require(row["start_ms"] >= prev, "window")
        prev = row["end_ms"]
        pair = grouped.setdefault(row["pair"], {})
        require(row["path"] not in pair)
        pair[row["path"]] = report
        if output:
            require(row["control"] == rows[0]["control"], "identity")
            require(
                row["end_ms"] - row["start_ms"] == rows[0]["end_ms"] - rows[0]["start_ms"], "window"
            )
        output.append(report)
    require(at == prev, "window")
    for pair in grouped.values():
        if any(k not in pair or pair[k]["errors"] for k in ("A0", "A1")):
            continue
        base = pair["A1"]
        for key, r in pair.items():
            if r["errors"] or key in ("A0", "A1"):
                continue
            # Raw paired change only. No inferred gain, threshold or best variant.
            if data["objective"] == "ttft":
                r["a1_delta_ms"] = round(r["client"]["ttft_ms"][1] - base["client"]["ttft_ms"][1], 6)
            else:
                span = r["end_ms"] - r["start_ms"]
                r["a1_delta_tps"] = round(
                    (r["output_tokens"] - base["output_tokens"]) * 1000 / span, 3
                )
    visible = (
        "weights",
        "compute",
        "kv",
        "workload",
        "seed",
        "warmup",
        "requests",
        "concurrency",
        "rate_milli",
        "ttft_us",
        "tpot_us",
        "minimum_basis_points",
    )
    return {
        "state": "historical",
        "timestamp": at,
        "data": {
            "model": target["id"],
            "objective": data["objective"],
            "instances": len(instances),
            "control": {k: rows[0]["control"][k] for k in visible},
            "rounds": output,
        },
    }
