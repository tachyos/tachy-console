"""Read bounded local Host observations for display only.

No process launch or import from the producer directory. Matching build IDs
correlate observations. They do not authenticate reports or authorize work.
"""
from datetime import datetime, timedelta
import json
import math
import os
import re
import stat

_FIELDS = """nodes steady_seconds completed request_replies started reaped heartbeat_samples
heartbeat_max_ms max_tick_lag_ms peak_node_rss_kib memory_pressure swap_growth_mib
worker_cpu_pct_one_core backlog ended_utc status""".split()
_COUNTS = """nodes steady_seconds completed request_replies started reaped heartbeat_samples
backlog host_samples rss_samples cpu_samples group_width groups errors sent received
peak_backlog scheduled_ticks paced_requests burst_requests""".split()
_METRICS = """heartbeat_max_ms max_tick_lag_ms swap_start_mib swap_peak_mib swap_growth_mib
swap_end_mib worker_cpu_ms worker_cpu_pct_one_core elapsed_ms throttle_ms workload_ms
controller_cpu_ms controller_cpu_pct_one_core""".split()
_KEYS = set(_COUNTS + _METRICS + """schema scope synthetic status binary_sha256 workers
limits previous_nodes untested peak_node_rss_kib memory_pressure started_utc ended_utc
swap_delta_mib old_reply_rejected rejections error""".split())
_REJECTED = set("wrong_phase wrong_node out_of_order duplicate bad_request stale".split())
_LIMITS = {"heartbeat_ms": 1000, "rss_kib_exclusive": 131072, "swap_growth_mib": 64}
_MAX_BYTES = 65536


def _check(condition):
    if not condition:
        raise ValueError("invalid host report")


def _unique(pairs):
    obj = dict(pairs)
    _check(len(obj) == len(pairs))
    return obj


def _read(directory, name):
    # A named pipe must not block the HTTP thread. Check the opened file
    # itself, so replacing a path between stat and read cannot redirect it.
    fd = os.open(name, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW, dir_fd=directory)
    try:
        info = os.fstat(fd)
        _check(stat.S_ISREG(info.st_mode) and info.st_size <= _MAX_BYTES)
        with os.fdopen(fd, "rb", closefd=False) as stream:
            raw = stream.read(_MAX_BYTES + 1)
    finally:
        os.close(fd)
    _check(len(raw) <= _MAX_BYTES)
    return json.loads(raw.decode("utf-8"), object_pairs_hook=_unique)


def _utc(text):
    stamp = datetime.fromisoformat(text)
    _check(stamp.utcoffset() == timedelta(0) and stamp.isoformat(timespec="milliseconds") == text)
    return stamp


def _count(value):
    return type(value) is int and 0 <= value < 2**53


def _number(value):
    return type(value) in (float, int) and math.isfinite(value) and 0 <= value < 2**53


def _workers(r, size, width, complete):
    workers = r["workers"]
    _check(type(workers) is list and len(workers) == r["started"] <= size + width)
    # Each successful control operation leaves the worker one phase further
    # along. Account for every accepted frame even on an interrupted batch.
    phases = ("reserved", "prepared", "active", "released")
    peak = samples = replies = reaped = controls = 0
    for index, w in enumerate(workers):
        _check(type(w) is dict and w.keys() == {
            "node", "generation", "group", "requests", "rss_samples", "peak_rss_kib", "phase", "exit_code"})
        _check(all(_count(w[key]) for key in ("node", "generation", "group", "requests", "rss_samples")))
        node = index % size + 1
        _check((w["node"], w["generation"], w["group"]) == (node, index + 1, (node - 1) // width + 1))
        expected = (60 if index >= size else 40 if index < width else 100) // r["groups"]
        _check(w["requests"] <= expected and w["phase"] in phases)
        _check(not w["requests"] or w["phase"] in ("active", "released"))
        controls += phases.index(w["phase"])
        if w["exit_code"] is not None:
            _check(type(w["exit_code"]) is int and -255 <= w["exit_code"] <= 255)
            reaped += 1
        if complete:
            _check(w["requests"] == expected and w["phase"] == "released" and w["exit_code"] == 0)
        before, after = (5, 7) if r["steady_seconds"] else (2, 2)
        _check(w["rss_samples"] <= (after if index >= size else before if index < width else before + after))
        if w["rss_samples"]:
            _check(_count(w["peak_rss_kib"]) and w["peak_rss_kib"] > 0)
            peak = max(peak, w["peak_rss_kib"])
        else:
            _check(w["peak_rss_kib"] is None)
        samples += w["rss_samples"]
        replies += w["requests"]
    _check(r["received"] == controls + replies + r["heartbeat_samples"] + sum(r["rejections"].values()))
    _check(r["peak_node_rss_kib"] is None or _count(r["peak_node_rss_kib"]))
    _check((r["peak_node_rss_kib"], r["rss_samples"], r["request_replies"], r["reaped"])
           == (peak or None, samples, replies, reaped))


def _metrics(r):
    _check(all(r[k] is None or _number(r[k]) for k in _METRICS))
    _check(r["memory_pressure"] in ("normal", "warning", "critical", None))
    _check(0 < r["elapsed_ms"] and 0 <= r["throttle_ms"] <= r["workload_ms"] <= r["elapsed_ms"])
    _check(r["heartbeat_max_ms"] is None or r["heartbeat_max_ms"] <= r["elapsed_ms"] + 0.001)
    _check(r["max_tick_lag_ms"] <= r["elapsed_ms"] + 0.001)
    for owner in ("worker", "controller"):
        ms, pct = r[owner + "_cpu_ms"], r[owner + "_cpu_pct_one_core"]
        if ms is None:
            _check(pct is None)
        else:
            _check(pct == round(100 * ms / r["elapsed_ms"], 3))
    start, end, peak = r["swap_start_mib"], r["swap_end_mib"], r["swap_peak_mib"]
    if start is None or end is None:
        _check(r["swap_delta_mib"] is None)
    else:
        _check(type(r["swap_delta_mib"]) in (int, float) and r["swap_delta_mib"] == round(end - start, 6))
    if peak is None:
        _check(r["swap_growth_mib"] is None)
    else:
        _check(start is not None and end is not None and peak >= max(start, end)
               and r["swap_growth_mib"] == round(peak - start, 6))


def _validate(r, size, previous):
    _check(type(r) is dict and r.keys() == _KEYS)
    _check(r["schema"] == "tachy.host.process.v1" and r["scope"] == "local_pipes_orderly_restart"
           and r["synthetic"] is True and r["limits"] == _LIMITS
           and r["untested"] == ["console_workload", "crash_recovery", "network", "gpu", "inference"])
    _check(re.fullmatch("[0-9a-f]{64}", r["binary_sha256"]))
    _check(all(_count(r[k]) for k in _COUNTS))
    width, seconds = min(size, 4), r["steady_seconds"]
    _check((r["nodes"], r["group_width"], r["groups"]) == (size, width, size // width) and seconds <= 120)
    start, end = _utc(r["started_utc"]), _utc(r["ended_utc"])
    _metrics(r)
    _check(end >= start and abs((end - start).total_seconds() * 1000 - r["elapsed_ms"]) <= 2)
    if previous is None:
        _check(size == 2 and r["previous_nodes"] is None)
    else:
        _check(previous["status"] == "pass" and _count(r["previous_nodes"])
               and r["previous_nodes"] == previous["nodes"] and previous["steady_seconds"] >= seconds
               and previous["binary_sha256"] == r["binary_sha256"] and _utc(previous["ended_utc"]) <= start)

    complete = r["errors"] == 0
    _check(type(r["old_reply_rejected"]) is bool)
    _check(r["error"] is None if complete else
           r["errors"] == 1 and type(r["error"]) is str and 0 < len(r["error"]) <= 128)
    counts = r["rejections"]
    _check(type(counts) is dict and counts.keys() == _REJECTED)
    _check(all(_count(v) and v <= 1 for v in counts.values()))
    _workers(r, size, width, complete)
    launched = size + width
    pulses = size * (2 + (seconds * 4 or 10)) + 1
    frames = 3 * launched + pulses + 100 * width + len(counts)
    active = 12 if seconds else 4
    _check(r["completed"] == r["burst_requests"] + r["paced_requests"] <= 100
           and r["completed"] * width <= r["request_replies"] < (r["completed"] + 1) * width
           and r["heartbeat_samples"] <= pulses and r["scheduled_ticks"] <= seconds * 4
           and r["received"] <= r["sent"] <= frames and r["sent"] - r["received"] == r["backlog"]
           and r["backlog"] <= r["peak_backlog"] <= size and r["cpu_samples"] <= r["reaped"]
           and r["host_samples"] <= active + 2)
    _check((r["worker_cpu_ms"] is not None) == (r["cpu_samples"] == r["started"] > 0))
    if not complete:
        _check(r["status"] == "fail")
        return

    _check(r["completed"] == 100 and r["request_replies"] == width * 100
           and r["received"] == frames and r["peak_backlog"] == size and r["started"] == launched
           and r["old_reply_rejected"] and all(counts.values()) and r["heartbeat_samples"] == pulses
           and r["paced_requests"] == (20 if seconds else 0) and r["scheduled_ticks"] == seconds * 4
           and r["workload_ms"] >= seconds * 1000 and (seconds or not r["throttle_ms"] and not r["max_tick_lag_ms"]))
    over = (r["memory_pressure"] in ("warning", "critical") or r["max_tick_lag_ms"] >= 250
            or (r["heartbeat_max_ms"] or 0) > _LIMITS["heartbeat_ms"]
            or (r["peak_node_rss_kib"] or 0) >= _LIMITS["rss_kib_exclusive"]
            or (r["swap_growth_mib"] or 0) > _LIMITS["swap_growth_mib"])
    missing = (r["host_samples"] != active + 2 or r["rss_samples"] != active * size
               or r["cpu_samples"] != launched or r["memory_pressure"] is None
               or any(r[k] is None for k in _METRICS))
    _check(r["status"] == ("fail" if over else "unknown" if missing else "pass"))


def summary():
    """Expose only a continuous sequence of independently checked local observations."""
    root = os.environ.get("TACHY_FACTORY_PROBES")
    absent = {"status": "absent", "items": []}
    if not root:
        return absent
    items = []
    previous = None
    gap = False
    try:
        directory = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            for size in (2, 8, 16):
                try:
                    report = _read(directory, f"host-{size}.json")
                except FileNotFoundError:
                    gap = True
                    continue
                _check(not gap)
                _validate(report, size, previous)
                items.append({k: report[k] for k in _FIELDS})
                previous = report
        finally:
            os.close(directory)
    except (ValueError, OSError, TypeError, OverflowError, RecursionError):
        return {"status": "invalid", "items": []}
    return {"status": "recorded", "items": items} if items else absent
