"""Independent checks for cost and delivery on the deterministic Host fixtures.

Cost summary evidence is reconciled from the permitted inputs as fractions.
The gateway never replaces the Rust result, rounds a bill, or changes a run.
"""
from fractions import Fraction
from math import ceil
import re


def _require(ok):
    if not ok:
        raise ValueError("inconsistent evidence")


def _rate(value):
    _require(type(value) is str and re.fullmatch(r"(?:0|[1-9][0-9]{0,12})(?:\.[0-9]{1,6})?", value))
    return Fraction(value)


def _display(value):
    cents = int(abs(value) * 100 + Fraction(1, 2))
    sign = "-" if value < 0 and cents else ""
    return f"{sign}{cents // 100}.{cents % 100:02}"


def reconcile_amounts(src, report):
    model = src["purchase"]
    parts = {}
    if model["kind"] == "inclusive":
        parts["inclusive"] = _rate(model["hourly"])
    else:
        parts["other"] = _rate(model["other"])
        if model["kind"] == "rental":
            parts["rental"] = _rate(model["rent"]) * 32
        else:
            energy = model["energy"]
            kwh = (_rate(energy["kw"]) * _rate(energy["pue"]) if energy["kind"] == "it"
                   else _rate(energy["kwh"]))
            parts["power"] = kwh * _rate(model["electricity"])
            parts["depreciation"] = (_rate(model["purchase"]) * (1 - _rate(model["residual_percent"]) / 100)
                                     / (8760 * model["years"]))
    cost = sum(parts.values())
    volume = Fraction(report["qualified"], 1_000_000)
    _require(all(report["parts"][k] == _display(v) for k, v in parts.items()))
    _require(report["cost"] == _display(cost))
    _require(report["unit"] == (_display(cost / volume) if volume else None))
    ratio, hit = _rate(src["input_ratio"]), _rate(src["hit_percent"]) / 100
    for q in (report["quotes"] or {}).values():
        if q is None:
            continue
        price = (_rate(q["output"]) +
                 ratio * ((1 - hit) * _rate(q["normal"]) + hit * _rate(q["hit"])))
        _require(q["blended"] == _display(price) and q["quote"] == _display(price * volume)
                 and q["delta"] == _display(price * volume - cost))
        if not cost:
            threshold, state = 0, "no_fixed_cost" if price else "balanced"
        elif not price:
            threshold, state = None, "no_contribution"
        else:
            threshold, state = ceil(cost * 1_000_000 / (3600 * price)), "finite"
        _require((q["breakeven"], q["breakeven_state"]) == (threshold, state))


def _match(value, expected):
    _require(type(value) is type(expected) and value == expected)


def _check_supply(data, case):
    # One virtual rank contains 16 + 16 + 13 positions in three pages.
    # Rejected copies and verified positions are deliberately independent.
    ready = case in ("ready", "unused")
    used = case == "ready"
    pages = {"missing": 9, "cancelled": 9, "duplicate": 9, "unauthorized": 0, "hole": 11}.get(case, 12)
    visible = 45 if ready else 16 if case == "hole" else 0
    expect = dict(reason="ready" if ready else case, allowed=ready, released=case != "unauthorized",
                  logical_tokens=45, visible_tokens=visible, consumed_tokens=45 if used else 0,
                  unused_tokens=0 if used else visible, complete_shards=4 if ready else 3 if pages else 0,
                  completed_readers=12 if used else 0, transferred_bytes=pages * 4096,
                  unused_bytes=0 if used else pages * 4096, data_ready_ms=100 if ready else None,
                  start_ms=100 if ready else None, blocked_ms=20 if ready else None)
    for k, val in expect.items():
        _match(data[k], val)


def _attempt(a, before, frames, four, case, quality):
    _check_supply(a["supply"], case)
    frame = frames[a["revision"]]
    group = next((g for g in frame["groups"] if g["id"] == a["group"]), None)
    _require(group is not None and group["ready"] is True and a["generation"] == group["generation"]
             and a["members"] == group["members"] and a["offset_ms"] >= before and a["queue_ms"] == 80)
    consuming = case == "ready"
    _match(a["dispatch_ms"], 100 if consuming else None)
    _match(a["published"], a["outcome"] == "completed")
    _require(a["outcome"] in (("completed", "interrupted") if consuming else ("blocked", "cancelled", "unused")))
    start = a["offset_ms"]
    ready = start + 100 if a["supply"]["allowed"] else None
    split = four and consuming
    _match(a["prefill_ms"], 45 if split else None)
    _match(a["decode_ms"], 3 if split else None)
    commit = (start + 100 + a["compute_ms"]) if a["published"] else None
    confirm = commit + 1 if commit is not None else None
    review = None if confirm is None or quality == "pending" else 10000 if quality == "late" else confirm + 1
    expected = [start, ready, ready if split else None, start + 145 if split else None, commit, confirm, review]
    for stage, at in zip(a["stages"], expected, strict=True):
        _match(stage["at_ms"], at)
    return start + (a["dispatch_ms"] or 0) + a["compute_ms"]


def reconcile_delivery(src, report):
    dataset, case, quality = src["token_delivery"], src["case"], src["quality"]
    four = dataset == "four"
    _match(report["layout"], dataset if dataset in ("four", "single8") else "dual4")
    frames = {}
    offline = set()
    members = 4 if four else 8
    # Selected checkpoints of the original event streams, including their
    # intentional gaps. A reset restores capacity, not past work or deliveries.
    revisions = {"retry2": [1, 2, 3, 4, 5, 6], "single8": [1, 2],
                 "retry3": [1, *range(11, 21), 22, 23, 24, 26, 27, 28],
                 "four": list(range(1, 8 if case == "ready" else 5))}[dataset]
    _require([f["revision"] for f in report["trace"]] == revisions)
    work = completed = 0
    for event in report["trace"]:
        frames[event["revision"]] = event
        groups = event["groups"]
        _require(len(groups) == (2 if report["layout"] == "dual4" else 1))
        _require(event["ready_groups"] == sum(g["ready"] is True for g in groups))
        completed += int(event["action"] == "finish")
        _require(event["deliveries"] == completed and event["device_ms"] >= work
                 and event["device_ms"] % (64 if dataset == "single8" else 32) == 0)
        work = event["device_ms"]
        # A drained member is online, but it contributes no ready slot.
        if event["action"] == "fail":
            offline.add(event["target"])
        elif event["action"] == "recover":
            offline.remove(event["target"])
        elif event["action"] == "reset":
            offline.clear()
        _require(event["online_gpus"] == (members - len(offline)) * 8)
        _require([m for g in groups for m in g["members"]] == list(range(1, members + 1)))
        for index, g in enumerate(groups, 1):
            _require(g["id"] == f"G{index}" and g["cell"] == "C1"
                     and 0 < g["generation"] <= event["revision"] and len(g["members"]) * 8 in (32, 64)
                     and 0 <= g["free_slots"] <= g["slot_limit"] == 2
                     and g["state"] in ("ready", "fenced", "drained") and g["ready"] is (g["state"] == "ready"))
            _require(g["pending_gpus"] == (len(g["members"]) * 8 if g["state"] == "fenced" else 0))
            _require(g["ready_members"] <= len(g["members"])
                     and (g["ready_members"] == len(g["members"])) == g["ready"]
                     and (g["ready"] or g["free_slots"] == 0))
    rows = report["requests"]
    for i, row in enumerate(rows):
        tenant = "alpha" if not i else "beta"
        project = f"{tenant}-one"
        key = f"host-v1/{dataset}/{tenant}/{project}/token/{row['id']}/whole"
        _require(row["tenant"] == tenant and row["project"] == project and row["result_key"] == key)
        _match(row["mode"], "batch" if i else "online")
        _match(row["model"], "host-window-sum-2-v1" if four else None)
        _match(row["tokenizer"], "u8-v1" if four else None)
        attempts = row["attempts"]
        checkpoints = {"four": [[2, 4, 5][i] if case == "ready" else i + 2],
                       "retry2": [1, 3], "retry3": [1, 17, 26], "single8": [1]}[dataset]
        _require([a["revision"] for a in attempts] == checkpoints)
        before = 0
        for a in attempts:
            if four:
                _match(frames[a["revision"]]["target"], row["id"])
                _match(a["outcome"], {"ready": "completed", "cancelled": "cancelled",
                                      "unused": "unused"}.get(case, "blocked"))
            else:
                _match(a["group"], "G2" if dataset == "retry2" and a["attempt"] == 2 else "G1")
            before = _attempt(a, before, frames, four, case, quality)
        _match(row["lost_device_ms"], sum(a["device_ms"] for a in attempts if a["outcome"] == "interrupted"))
        _require(all(a["outcome"] == "interrupted" for a in attempts[:-1]))
        delivered = case == "ready" and dataset != "single8"
        _match(attempts[-1]["published"], delivered)
        _match(row["deliveries"], int(delivered))
        tokens = (3 if four else 89) if delivered else 0
        _match(row["delivered_tokens"], tokens)
        _match(row["pending_tokens"], tokens if quality == "pending" else 0)
        _match(row["quality"], quality if delivered else "unrated")
        _match(row["delivery_window"], 1 if delivered else None)
        _match(row["review_window"], None if not delivered or quality == "pending" else 2 if quality == "late" else 1)
        _match(row["qualified_at_close"], tokens if quality == "passed" else 0)
        _match(row["qualified_tokens"], tokens if quality in ("passed", "late") else 0)
        expected = {"retry2": [220, 233], "retry3": [220, 120, 233], "single8": [220],
                    "four": [48 if delivered else 0]}[dataset]
        _match([a["compute_ms"] for a in attempts], expected)
    last = report["trace"][-1]
    _require(last["device_ms"] == sum(row["device_ms"] for row in rows)
             and last["deliveries"] == sum(row["deliveries"] for row in rows))
