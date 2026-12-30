"""Independent checks of bounded, public observations before they cross into the Web."""
from __future__ import annotations

from fractions import Fraction
import math
import re

import management_cell as cell
import management_profiles as profiles
import management_records as records
from management_plan import MAX_INT, Problem, exact, integer, members, require

TTL_MS = 60_000
BINDING = "schema cluster domain generation"
OBSERVED = BINDING + " observed_at_ms"
HOST = OBSERVED + " node role"
INSTANCE = " node instance model"
MEASUREMENTS = ("output_tokens output_tps tps_per_gpu requests failed running waiting kv_usage "
                "prefix_hits prefix_queries external_hits external_queries ttft_ms tpot_ms")
SOURCE = {"live": "prometheus", "offline": "prometheus_file", "bench": "bench_serve",
          "baseline": "bench_serve"}
ERRORS = ("unavailable", "format", "identity", "window", "restart", "series", "inconsistent", "missing")
SCHEMA = {**dict.fromkeys(profiles.OBJECTIVES,profiles.SCHEMA), **{k: v[0] for k, v in cell.SPEC.items()}, "operations": records.SCHEMA, "link": "tachy.warp.link.v1", "model":"tachy.connector.model.v1", "host": "tachy.warp.host.v1", "pool": "tachy.warp.pool.v1",
          "candidate": "tachy.connector.candidate.v1",
          "connector": "tachy.connector.preflight.v1", "domain": "tachy.connector.domain.v1",
          **{key: "tachy.vllm.observation.v1" for key in SOURCE}}


def _number(value, high=MAX_INT):
    return type(value) in (int, float) and math.isfinite(value) and 0 <= value <= high


def throughput(tokens, elapsed, cards=1):
    return int(Fraction(tokens * 1_000_000, elapsed * cards) + Fraction(1, 2)) / 1000


def _metrics(value, span, cards, bench):
    require(type(value) is dict)
    optional = "client" if bench else "queue_ms"
    exact(value, MEASUREMENTS + (" " + optional if optional in value else ""))
    tokens = value["output_tokens"]
    require(integer(tokens))
    for key in ("output_tps", "tps_per_gpu"):
        expected = throughput(tokens, span, cards if key == "tps_per_gpu" else 1)
        require(_number(value[key]) and value[key] == expected, "rate")
    for key in ("requests", "failed", "running", "waiting"):
        require(value[key] is None or integer(value[key]))
    require(value["kv_usage"] is None or _number(value["kv_usage"], 1))
    for tier in ("prefix", "external"):
        queries, hits = value[tier + "_queries"], value[tier + "_hits"]
        if queries is not None or hits is not None:
            require(integer(queries) and integer(hits, 0, queries))
    latency = ["ttft_ms", "tpot_ms"]
    if "queue_ms" in value:
        latency.append("queue_ms")
    for key in latency:
        quantiles = value[key]
        require(type(quantiles) is list and len(quantiles) == 3)
        valid = [q for q in quantiles if q is not None]
        require(all(_number(q) for q in valid) and valid == sorted(valid))
        if not bench:
            require(valid == quantiles[:len(valid)])
    if bench:
        require(integer(value["requests"]) and (value["requests"] or not tokens))
        require(all(value[key] is None for key in ("running", "waiting", "kv_usage", "prefix_hits",
                                                   "prefix_queries", "external_hits", "external_queries")))
        require(value["failed"] is None or value["requests"] + value["failed"] <= MAX_INT)
        if "client" in value:
            client = value["client"]
            exact(client, "qualified_requests input_tokens max_concurrency request_rate")
            qualified = client["qualified_requests"]
            require(qualified is None or integer(qualified, 0, value["requests"]))
            require(client["input_tokens"] is None or integer(client["input_tokens"]))
            require(client["max_concurrency"] is None or integer(client["max_concurrency"], 1))
            rate = client["request_rate"]
            require(rate in (None, "inf") or (_number(rate) and rate > 0))
        if tokens == 0:
            require(value["ttft_ms"] == [None] * 3)
        if tokens <= value["requests"]:
            require(value["tpot_ms"] == [None] * 3)


def _engine(data, kind, target, now):
    timed_failure = kind == "live" and data.get("error") is not None and "observed_at_ms" in data
    exact(data, (OBSERVED if timed_failure else BINDING) + INSTANCE + " source engine gpus start_ms end_ms metrics error")
    require(data["source"] == SOURCE[kind] and data["engine"] == target["engine"], "source")
    cards = target["tp"] * target["pp"]
    require(integer(data["gpus"], cards, cards), "cards")
    start, end = data["start_ms"], data["end_ms"]
    require(integer(start) and integer(end), "window")
    if data["error"] is not None:
        require(data["error"] in ERRORS and data["metrics"] is None and start == end == 0)
        if timed_failure:
            stamp = data["observed_at_ms"]
            require(integer(stamp, 1), "window")
            require(stamp <= now, "future")
            if now - stamp > TTL_MS:
                return dict(state="stale", timestamp=stamp)
            return dict(state="error", reason=data["error"], timestamp=stamp)
        return dict(state="error", reason=data["error"])
    bench = kind in ("bench", "baseline")
    require(0 < start < end and (1 <= end - start <= 86_400_000 if bench else 1000 <= end - start <= 300_000),
            "window")
    _metrics(data["metrics"], end - start, cards, bench)


def _host(data, node):
    exact(data, HOST + " ram gpus gpu_error")
    if data["ram"] is not None:
        memory = data["ram"]
        exact(memory, "total_bytes available_bytes")
        require(integer(memory["total_bytes"], 1) and integer(memory["available_bytes"], 0, memory["total_bytes"]))
    if node["role"] == "kvbox":
        require(data["gpus"] is None and data["gpu_error"] is None)
        return
    if data["gpu_error"] is not None:
        require(data["gpu_error"] in ("unavailable", "format") and data["gpus"] is None)
        return
    cards = data["gpus"]
    require(type(cards) is list and len(cards) <= 256)
    seen = set()
    for card in cards:
        exact(card, "index name total_mib used_mib utilization_pct temperature_c")
        require(integer(card["index"], 0, node["gpu_count"] - 1) and card["index"] not in seen, "cards")
        seen.add(card["index"])
        require(isinstance(card["name"], str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9 ._()+/-]{0,95}", card["name"]))
        require(integer(card["total_mib"], 1, 2**30) and integer(card["used_mib"], 0, card["total_mib"]))
        for field, high in (("utilization_pct", 100), ("temperature_c", 200)):
            require(card[field] is None or integer(card[field], 0, high))
    if seen != set(range(node["gpu_count"])):
        return "cards"
    # Driver labels are observed verbatim and may need a documented local
    # alias. No silent equivalence between similarly named SKUs.
    expected = re.sub("[^a-z0-9]", "", node["gpu_model"].lower())
    if any(re.sub("[^a-z0-9]", "", card["name"].lower()) != expected for card in cards):
        return "model"


def _link(data):
    if "error" in data:
        exact(data, HOST + " error")
        require(data["error"] in ("window", "unavailable"))
        return data["error"]
    counters = "rx_bytes tx_bytes rx_errors tx_errors rx_dropped tx_dropped"
    exact(data, HOST + " start_ms end_ms up speed_mbps " + counters)
    start, end = data["start_ms"], data["end_ms"]
    require(integer(start, 1) and integer(end, start+1000, start+60000) and end == data["observed_at_ms"], "window")
    require(all(integer(data[k]) for k in counters.split()))
    require(data["up"] is None or type(data["up"]) is bool)
    require(data["speed_mbps"] is None or integer(data["speed_mbps"], 1, 999999999))


def _pool(data, node):
    exact(data, HOST + " stats")
    counts = data["stats"]
    exact(counts, "psw io_failures ndev shards pool_slots pool_used evictions gets puts hits misses pool_hit")
    require(integer(counts["shards"], 1, 64))
    require(integer(counts["psw"]) and counts["psw"] in (137, 141, 157))
    require((type(counts["io_failures"]) is bool) if counts["psw"] >= 141 else counts["io_failures"] is None)
    require(all(integer(n, 0, counts["shards"] * (2**32 - 1)) for k,n in counts.items() if k != "io_failures"))
    require(1 <= counts["shards"] <= 64 and counts["ndev"] <= 64 and counts["pool_used"] <= counts["pool_slots"])
    require((node["role"] == "nodev") == (counts["ndev"] == 0), "backend")
    if counts["pool_slots"] == 0 and node["role"] == "nodev":
        return "no_pool"


def _model(data):
    exact(data, OBSERVED + " model config_dtype quantized layers features weights_bytes external_reuse")
    require(data["config_dtype"] in (None, "BF16", "FP16", "FP32"))
    require(data["quantized"] is None or type(data["quantized"]) is bool)
    require(data["layers"] is None or integer(data["layers"], 1, 65535))
    require(data["weights_bytes"] is None or integer(data["weights_bytes"], 1))
    require(data["external_reuse"] is False)
    names = ("compressed_kv", "shared_kv", "sliding_window", "latent_kv", "sparse_index",
             "linear_attention", "multimodal")
    flags = data["features"]
    require(type(flags) is list and len(flags) <= len(names) and all(k in names for k in flags)
            and flags == sorted(set(flags)))


def _connector(data):
    exact(data, OBSERVED + INSTANCE + " vllm sdk mode external_reuse")
    require(data["vllm"] in ("missing", "unsupported", "unverified", "verified"))
    require(data["sdk"] in ("unchecked", "unavailable", "incompatible", "linked"))
    require(data["mode"] == "local_only" and data["external_reuse"] is False)


def _candidate(data, target):
    exact(data, OBSERVED + INSTANCE + " mode external_reuse candidate_tokens within_bound")
    require(data["mode"] == "local_only" and data["external_reuse"] is False)
    limit = data["candidate_tokens"]
    require(limit is None or (target["pp"] == 1 and target["tp"] <= 32
                              and integer(limit, 0, 1_048_576 // target["tp"] - 1)))
    require(data["within_bound"] is None or (limit is not None and type(data["within_bound"]) is bool))


def _domain(data, plan):
    exact(data, OBSERVED + " members ring external_reuse")
    require(type(data["members"]) is list and len(data["members"]) == len(plan["nodes"]) == 6, "members")
    require(sum(n["role"] == "nodev" for n in plan["nodes"]) == 4, "members")
    for row in data["members"]:
        exact(row, "node role weight")
        require(integer(row["weight"], 0, 16))
    require(data["members"] == members(plan)["members"], "members")
    require(data["ring"] in ("consistent", "mismatch", "unverified") and data["external_reuse"] is False)


def check(data, kind, target, plan, now):
    """Closed reasons only. No unvalidated document, label or exception leaves this module."""
    require(type(data) is dict and data.get("schema") == SCHEMA[kind], "source")
    require(data.get("cluster") == plan["cluster"] and data.get("domain") == plan["domain"], "identity")
    require(integer(data.get("generation"), 1) and data["generation"] == plan["generation"], "generation")
    if kind in profiles.OBJECTIVES:
        return profiles.check_profile(data,kind,target,plan,now,check,throughput)
    if kind in cell.SPEC:
        return cell.envelope(data, kind, target, now, TTL_MS)
    if kind == "operations":
        stamp = records.validate_records(data, plan)
        require(stamp <= now, "future")
        return dict(state="historical" if now - stamp > TTL_MS else "current", timestamp=stamp, data=data)
    if kind in ("host", "pool", "link"):
        require(data.get("node") == target["id"] and data.get("role") == target["role"], "identity")
    elif kind == "model":
        require(data.get("model") == target["id"], "identity")
    elif kind != "domain":
        require(data.get("instance") == target["id"] and data.get("model") == target["model"]
                and data.get("node") == target["node"], "identity")
    reason = None
    if kind in SOURCE:
        error = _engine(data, kind, target, now)
        if error is not None:
            return error
        stamp = data["end_ms"]
    else:
        if kind == "host":
            reason = _host(data, target)
            if reason is None and (data["ram"] is None or data["gpu_error"] is not None):
                reason = "partial"
        elif kind == "link":
            reason = _link(data)
        elif kind == "pool":
            reason = _pool(data, target)
        elif kind == "model":
            _model(data)
        elif kind == "candidate":
            _candidate(data, target)
        elif kind == "domain":
            _domain(data, plan)
        else:
            _connector(data)
        stamp = data["observed_at_ms"]
        require(integer(stamp, 1), "window")
    require(stamp <= now, "future")
    if kind == "model":
        return dict(state="static", timestamp=stamp, data=data)
    if kind in ("bench", "baseline", "offline"):
        return dict(state="historical", timestamp=stamp, data=data)
    if now - stamp > TTL_MS:
        return dict(state="stale", timestamp=stamp)
    if reason and kind == "link":
        return dict(state="error", reason=reason, timestamp=stamp)
    if reason:
        return dict(state="partial", reason=reason, timestamp=stamp, data=data)
    return dict(state="current", timestamp=stamp, data=data)


def inspect(data, kind, target, plan, now):
    try:
        return check(data, kind, target, plan, now)
    except (Problem, TypeError, OverflowError) as exc:
        code = str(exc) if isinstance(exc, Problem) else ""
        if code not in ("rate", "source", "window", "identity", "generation", "cards",
                        "members", "future", "backend"):
            code = "format"
        return dict(state="rejected", reason=code)
