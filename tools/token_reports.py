"""Local Token projections, independent of the journal and all live execution commands."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
from threading import BoundedSemaphore

from token_prepare import reconcile_prepare, valid_prepare
from token_batch import reconcile_batch, valid_batch
from token_cell import reconcile_cell, reconcile_gravity, valid_cell, valid_gravity
from token_ready import reconcile_ready, valid_ready
from token_stream import reconcile_stream, valid_stream
from token_window import reconcile_window, valid_window
from token_invariants import reconcile_amounts, reconcile_delivery
from token_reconcile import reconcile_allocation, reconcile_billing, valid_allocation, valid_billing

PREFIX = "/api/lab/token/"
_CELL_ROUTES = {
    PREFIX + "prepare": (valid_prepare, reconcile_prepare),
    PREFIX + "batch": (valid_batch, reconcile_batch),
    PREFIX + "cell": (valid_cell, reconcile_cell),
    PREFIX + "gravity": (valid_gravity, reconcile_gravity),
    PREFIX + "window": (valid_window, reconcile_window),
    PREFIX + "stream": (valid_stream, reconcile_stream),
    PREFIX + "ready": (valid_ready, reconcile_ready),
}
ROOT = Path(__file__).resolve().parents[1]
COST_BIN = Path(os.environ.get("TACHY_COST_BIN") or
                ROOT / "target/release/tachy-cost-projection").absolute()
BILLING_BIN = Path(os.environ.get("TACHY_BILLING_BIN") or
                   ROOT / "target/release/tachy-billing-projection").absolute()
CELL_BIN = Path(os.environ.get("TACHY_CELL_BIN") or
                ROOT / "tools/cell-lab/target/release/tachy-cell-lab").absolute()
_WORKERS = BoundedSemaphore(3)
CASES = ("ready", "missing", "stale", "hole", "cancelled", "duplicate", "unauthorized", "unused")
QUALITY = ("passed", "pending", "failed", "late", "timeout")
DATASETS = ("four", "retry2", "retry3", "single8")
COST_FIELDS = set("""schema environment synthetic execution_allowed resource_lease settled missing
inputs window_seconds nodes cards currency tax qualified cost parts unit unit_state selected quotes
capacity_state""".split())
QUOTE_FIELDS = set("normal hit output blended quote delta breakeven breakeven_state".split())
DELIVERY_FIELDS = set("schema synthetic dataset case quality revision layout source_requests groups requests trace".split())
REQUEST_FIELDS = set("""id tenant project mode result_key attempts deliveries delivered_tokens
pending_tokens qualified_tokens qualified_at_close next_window_tokens delivery_window review_window
quality device_ms lost_device_ms model tokenizer""".split())
ATTEMPT_FIELDS = set("""attempt group generation members revision cards offset_ms queue_ms supply
dispatch_ms compute_ms device_ms outcome published prefill_ms decode_ms stages""".split())
SUPPLY_FIELDS = set("""allowed reason logical_tokens visible_tokens consumed_tokens unused_tokens
complete_shards transferred_bytes unused_bytes completed_readers released data_ready_ms start_ms blocked_ms""".split())
GROUP_FIELDS = set("""id cell members generation ready ready_members state pending_gpus slot_limit free_slots""".split())
TRACE_FIELDS = set("""revision action target online_gpus ready_groups pending_gpus deliveries device_ms groups""".split())


def _error(status, code, message):
    return status, {"ok": False, "error": code, "message": message}


def _wire(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=True, allow_nan=False, separators=(",", ":")).encode()


def _check(valid):
    if not valid:
        raise ValueError("inconsistent token projection")


def _strict(pairs):
    row = dict(pairs)
    _check(len(row) == len(pairs))
    return row


def _integer(text):
    _check(text != "-0")
    return int(text)


def _shape(row, fields):
    _check(type(row) is dict and row.keys() == fields)


def _natural(value):
    return type(value) is int and 0 <= value <= 9007199254740991


def _money(value, signed=False):
    return type(value) is str and value != "-0.00" and re.fullmatch(
        (r"-?" if signed else "") + r"(?:0|[1-9][0-9]{0,22})\.[0-9]{2}", value)


def _cost_report(src, report):
    _shape(report, COST_FIELDS)
    _check(report["schema"] == "tachy.token.cost.report.v1" and report["environment"] == src["environment"]
           and report["execution_allowed"] is False and report["resource_lease"] is False
           and report["settled"] is None and report["capacity_state"] == "unmeasured")
    if src["environment"] == "production":
        public = {"schema", "environment", "synthetic", "execution_allowed", "resource_lease",
                  "unit_state", "capacity_state", "missing"}
        _check(report["synthetic"] is False and report["unit_state"] == "missing"
               and report["missing"] == ["cost_profile", "qualified_usage", "price", "settlement"]
               and all(report[k] is None for k in COST_FIELDS - public))
        return
    _check(report["synthetic"] is True and _wire(src) == _wire(report["inputs"])
           and report["currency"] == "CNY" and report["tax"] == "pre_tax"
           and all(_natural(report[k]) for k in ("window_seconds", "nodes", "cards"))
           and report["window_seconds"] == 3600 and report["nodes"] == 4 and report["cards"] == 32
           and _natural(report["qualified"]) and report["qualified"] == src["qualified_tps"] * 3600
           and _money(report["cost"]))
    if report["qualified"] == 0:
        _check(report["unit"] is None and report["unit_state"] == "no_output")
    else:
        _check(_money(report["unit"]) and report["unit_state"] == "available")
    parts = report["parts"]
    _shape(parts, set("rental depreciation power other inclusive rounding".split()))
    expected = {"rental": {"rental", "other"}, "owned": {"depreciation", "power", "other"},
                "inclusive": {"inclusive"}}[src["purchase"]["kind"]]
    _check({k for k, v in parts.items() if v is not None} == expected | {"rounding"})
    _check(all(_money(parts[k], k == "rounding") for k in expected | {"rounding"}))
    _check(sum(int(v.replace(".", "")) for v in parts.values() if v is not None)
           == int(report["cost"].replace(".", "")))
    selected = src["price"]["kind"]
    if selected == "none":
        _check(report["quotes"] is None and report["selected"] is None
               and report["missing"] == ["price", "settlement"])
        reconcile_amounts(src, report)
        return
    _check(report["selected"] == selected and report["missing"] == ["settlement"])
    _shape(report["quotes"], {"A", "B", "custom"})
    for key, quote in report["quotes"].items():
        if key == "custom" and selected != "custom":
            _check(quote is None)
            continue
        _shape(quote, QUOTE_FIELDS)
        _check(_money(quote["quote"]) and _money(quote["delta"], True) and _money(quote["blended"]))
        rates = [quote[k] for k in ("normal", "hit", "output")]
        expected_rates = {"A": ["2", "0.04", "8"], "B": ["1", "0.02", "4"]}
        _check(rates == (expected_rates[key] if key != "custom"
                         else [src["price"][k] for k in ("normal", "hit", "output")]))
        state, value = quote["breakeven_state"], quote["breakeven"]
        _check((state == "no_contribution" and value is None)
               or (_natural(value) and ((value == 0 and state in ("balanced", "no_fixed_cost"))
                                        or (value > 0 and state == "finite"))))
    reconcile_amounts(src, report)


def _counts(obj, names):
    _check(all(_natural(obj[k]) for k in names.split()))


def _delivery_report(src, report):
    _shape(report, DELIVERY_FIELDS)
    four = src["token_delivery"] == "four"
    _check(report["schema"] == "tachy.token.delivery.v1" and report["synthetic"] is True
           and report["dataset"] == src["token_delivery"] and report["case"] == src["case"]
           and report["quality"] == src["quality"] and _natural(report["revision"])
           and _natural(report["source_requests"]) and report["source_requests"] == (3 if four else 100))
    trace = report["trace"]
    _check(type(trace) is list and 1 <= len(trace) <= 32)
    previous = 0
    for event in trace:
        _shape(event, TRACE_FIELDS)
        _counts(event, "revision online_gpus ready_groups pending_gpus deliveries device_ms")
        _check(event["revision"] > previous)
        previous = event["revision"]
        _check(type(event["groups"]) is list and 1 <= len(event["groups"]) <= 2)
        for group in event["groups"]:
            _shape(group, GROUP_FIELDS)
            _counts(group, "generation ready_members pending_gpus slot_limit free_slots")
            _check(type(group["members"]) is list and all(map(_natural, group["members"])))
        _check(event["pending_gpus"] == sum(g["pending_gpus"] for g in event["groups"]))
    _check(report["revision"] == previous and _wire(report["groups"]) == _wire(trace[-1]["groups"]))
    rows = report["requests"]
    _check(type(rows) is list and len(rows) == (3 if four else 1))
    _check([r["id"] for r in rows] == (["T001", "T002", "T003"] if four else ["R001"]))
    for row in rows:
        _shape(row, REQUEST_FIELDS)
        attempts = row["attempts"]
        _check(type(attempts) is list and 1 <= len(attempts) <= 3)
        for i, a in enumerate(attempts, 1):
            _shape(a, ATTEMPT_FIELDS)
            _shape(a["supply"], SUPPLY_FIELDS)
            _counts(a, "attempt revision generation offset_ms queue_ms cards compute_ms device_ms")
            _check(type(a["members"]) is list and all(map(_natural, a["members"])))
            _check(a["attempt"] == i and type(a["published"]) is bool and _natural(a["device_ms"])
                   and a["device_ms"] == a["cards"] * a["compute_ms"]
                   and len(a["members"]) * 8 == a["cards"])
            _check([s["name"] for s in a["stages"]] ==
                   ["queue", "supply", "prefill", "decode", "commit", "confirm", "review"])
            for s in a["stages"]:
                _shape(s, {"name", "at_ms"})
                _check(s["at_ms"] is None or _natural(s["at_ms"]))
            data = a["supply"]
            _check(data["logical_tokens"] == 45 and 0 <= data["consumed_tokens"] <= data["visible_tokens"] <= 45
                   and data["unused_tokens"] == data["visible_tokens"] - data["consumed_tokens"]
                   and 0 <= data["unused_bytes"] <= data["transferred_bytes"] <= 49152)
        _check(all(_natural(row[k]) for k in ("device_ms", "lost_device_ms", "deliveries",
               "qualified_tokens", "delivered_tokens", "pending_tokens", "qualified_at_close")))
        _check(sum(a["device_ms"] for a in attempts) == row["device_ms"]
               and row["deliveries"] == sum(a["published"] for a in attempts) <= 1
               and row["qualified_tokens"] + row["pending_tokens"] <= row["delivered_tokens"]
               and _natural(row["next_window_tokens"]) and row["next_window_tokens"] == 0)
        _check(row["qualified_tokens"] == (row["delivered_tokens"] if src["quality"] in ("passed", "late") else 0))


def request(method, path, body, project, source):
    """Strictly separated from all journal operations, including seed and recovery."""
    if method != "POST" or path not in (
            PREFIX + "cost", PREFIX + "delivery", PREFIX + "allocation", PREFIX + "billing",
            *_CELL_ROUTES):
        return _error(404, "not_found", "没有这个试算入口。")
    invalid = _error(400, "invalid_token_input", "请检查输入范围、单位和必填项。")
    if type(body) is not dict:
        return invalid
    if body.get("scope") != "platform":
        return _error(403, "scope", "请在平台演练视角核对。")
    src = body.get("input")
    if set(body) != {"scope", "input"} or type(src) is not dict:
        return invalid
    try:
        raw = _wire(src)
    except (TypeError, ValueError, RecursionError):
        return invalid
    if len(raw) > 8192:
        return invalid
    try:
        if path in _CELL_ROUTES or path in (PREFIX + "cost", PREFIX + "billing"):
            if path in _CELL_ROUTES:
                valid, verify = _CELL_ROUTES[path]
                if not valid(src):
                    return invalid
                binary = CELL_BIN
            elif path == PREFIX + "billing":
                if not valid_billing(src):
                    return invalid
                binary, verify = BILLING_BIN, reconcile_billing
            else:
                if (src.get("schema") != "tachy.token.cost.v1"
                        or src.get("environment") not in ("demo", "production")
                        or src["environment"] == "production" and set(src) != {"schema", "environment"}):
                    return invalid
                binary, verify = COST_BIN, _cost_report
            if not _WORKERS.acquire(timeout=1):
                return _error(503, "busy", "本机计算繁忙，请稍后再试。")
            try:
                p = subprocess.run([str(binary)], input=raw, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, env={"LANG": "C"}, cwd=ROOT, timeout=5)
            finally:
                _WORKERS.release()
            if p.returncode == 2:
                return invalid
            _check(p.returncode == 0 and 0 < len(p.stdout) <= 32768)
            report = json.loads(p.stdout.decode("utf-8"), object_pairs_hook=_strict, parse_int=_integer)
            verify(src, report)
        elif path == PREFIX + "allocation":
            if not valid_allocation(src):
                return invalid
            report = project(src)
            reconcile_allocation(src, report, SUPPLY_FIELDS)
        else:
            if (set(src) != {"token_delivery", "case", "quality"}
                    or src["token_delivery"] not in DATASETS or src["quality"] not in QUALITY
                    or src["case"] not in CASES or (src["token_delivery"] != "four" and src["case"] != "ready")):
                return invalid
            report = project(src)
            _delivery_report(src, report)
            reconcile_delivery(src, report)
    except (KeyError, IndexError, TypeError, ValueError, ArithmeticError, OSError,
            subprocess.SubprocessError, RecursionError):
        return _error(503, "token_unavailable", "无法核对本机投影。请检查演练程序与版本后重试。")
    return 200, {"ok": True, "source": source, "synthetic": True, "scope": "platform",
                 "execution_allowed": False, "resource_lease": False, "input": src, "result": report}
