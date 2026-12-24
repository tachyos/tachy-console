"""Independent acceptance equations for the bounded, local T001 replay.

This checker cannot authorize a read, lease or transfer. It never accepts a
proof or a price obtained from the output being checked as an input.
"""
from fractions import Fraction
from hashlib import sha256
import json
from pathlib import Path

from token_reconcile import integer, same


CASES = {
    "normal": "none", "future": "dependency", "omitted_required": "plan",
    "fallback_missing": "plan", "duplicate_member": "activation", "no_slot": "receiver",
    "gap": "prefix", "private": "prefix", "missing": "transfer",
    "old_generation": "registration", "unsynced": "visibility", "revoked": "authorization",
    "cancelled": "cancel", "reader": "release", "slot_changed": "slot", "late_grant": "window",
    "misbound": "target", "corrupt": "content", "wrong_domain": "domain", "materialize": "none",
}
PROOFS = ("fixed", "estimated", "no_supply", "prefill", "filtered", "no_candidate")
MODEL = "host-odd-sum-v1"
PLAN = "a75aa0bf8671ce5adf7fd76bf83789f9b3616f4fbaae0a2aeb053f12e1ec3779"
VARIANT = "59dc202dc0cce595d30158b8b901a750ddcb84ced26ea05ea0387ff41954886c"
SAMPLES = "89880dc10a2fd4ff99cbf62c22ded096a54ec5ed80bf89d92fe92ce92dea3641"


def valid_prepare(src):
    if type(src) is not dict or src.keys() != {"token_prepare"}:
        return False
    p = src["token_prepare"]
    return (type(p) is dict and p.keys() == {"case", "proof", "storage", "decode_ms", "hourly_yuan"}
            and type(p["case"]) is str and p["case"] in CASES
            and p["storage"] in ("staging", "shared") and p["proof"] in PROOFS
            and integer(p["decode_ms"], 300) and integer(p["hourly_yuan"], 10_000))


def _analysis():
    roots = ["output", "output", "next", "audit", "effect", "recovery", None]
    boundaries = [0, 30, 60, 68, 72, 76, 80, 100]
    stores = ["handoff", "local"] + ["retain"] * 4 + ["omit"]
    return dict(model=MODEL, layout="host-page-v1", block_items=10, private_from=30,
                bytes_per_rank=120, ranks=4, backend_variant_ref="tachy-infer:backend-variant:host@v1#sha256="+VARIANT,
                inference_plan_ref="tachy-infer:infer-plan:"+MODEL+"@v1#sha256="+PLAN,
                segments=[dict(start=boundaries[i], end=boundaries[i+1], shareable=i == 0,
                               consumers=[r] if r else [], storage=stores[i]) for i, r in enumerate(roots)])


def _snapshot(kind, lost):
    cards = list(range(1, 9))
    groups = [cards] if kind == "internal" else [cards[:4], cards[4:]]
    members = [dict(group=f"G{i}", members=g, active=len(g)-int(lost in g), ready=lost not in g)
               for i, g in enumerate(groups, 1)]
    ready = sum(m["ready"] for m in members)
    return dict(instances=members, ready=ready, paths=int(ready == 2) if kind == "split" else ready)


def _work(n):
    values = list(range(1, 200, 2))
    reference = dict(model=MODEL, output=sum(values[:60]), next=values[60:68], audit=values[68:72],
                     effect=values[72:76], recovery=values[76:80])
    return dict(reference=reference, actual=reference,
                work=dict(original=100, omitted=20, reused=n, executed=80-n, overlap_executed=60))


def _attempt(p):
    fault = p["case"]
    cause = CASES[fault]
    result = dict(difference=cause, plan=None, receipt=None, unique=0, verified=None)
    if cause in ("dependency", "plan", "domain"):
        return result
    length = 10 if cause == "prefix" else 30
    size = 4 * length
    bounds = [dict(matched=10 if i == 4 and fault == "gap" else 30,
                   private_from=15 if i == 4 and fault == "private" else 30,
                   safe=length if i == 4 else 30) for i in range(1, 5)]
    result["plan"] = dict(bounds=bounds, prefix=length, local=80-length, bytes=4*size,
                          fallback_local=80, fallback_bytes=0)
    if cause in ("receiver", "activation", "target"):
        return result
    offset = 80 if p["storage"] == "shared" else 0
    end = 100 + offset
    allowed = cause in ("none", "prefix", "release")
    read = allowed or cause == "content"
    rows = []
    for rank, latency in enumerate([30, 40, 60, 100], 1):
        at = offset + latency
        local = cause if rank == 4 or cause in ("authorization", "cancel") else "none"
        written = local not in ("transfer", "registration")
        sync = written and local != "visibility"
        late = local == "cancel" and at > 90
        stop = (90 if local == "cancel" else end if local in ("authorization", "slot", "window")
                else end + (10 if sync else 8))
        rows.append(dict(member=rank, open_ms=offset, sent_ms=at-8,
                         extra_bytes=((not offset) + int(fault == "materialize"))*size,
                         bytes=size if written else 0, written_ms=at-4 if written else None,
                         materialized_ms=at-2 if fault == "materialize" else None,
                         sync_ms=at if sync else None, visible_ms=at if sync and not late else None,
                         read_ms=end if read else None, stop_ms=stop,
                         release_ms=end + (40 if local == "release" else 10)))
    total = sum(r["bytes"] for r in rows)
    result["receipt"] = dict(rows=rows, slot_ms=80, claim_ms=offset or (end if read else None),
                             received_bytes=total, unused_bytes=0 if allowed else total,
                             start_ms=end if allowed else None, extra_ms=end-80 if allowed else None,
                             other_held=True, released_ms=rows[-1]["release_ms"])
    if allowed:
        result.update(unique=1, verified=_work(length))
    return result


def _decision(p):
    proof = p["proof"]
    stop = ("revoked" if p["case"] == "revoked" else "shared" if p["storage"] == "shared"
            else proof if proof in ("no_supply", "prefill", "no_candidate") else None)
    result = dict(reason=stop, selected=None, full=None, prepared_shards=8, new_slots=0, new_prefetch_bytes=0)
    if stop:
        return result
    allowed = [1] if proof == "filtered" else [0, 1]
    labels = ["G1", "G2"]
    starts, decodes = [20, 40], [p["decode_ms"], 0]
    first = [max(60, p["decode_ms"])+10, 90]
    chosen = min(allowed, key=first.__getitem__)
    original = allowed[0]
    for name in ("selected", "full"):
        bounded = name == "selected" and proof != "estimated"
        rows = []
        for i in allowed:
            # With V=0 the exact lower bound equals T. Equality must be expanded.
            expanded = not bounded or first[i] == first[chosen]
            rows.append(dict(target=labels[i], gate_ms=starts[i], visible_ms=0, start_ms=starts[i],
                             mode="estimated" if proof == "estimated" else "fixed", reason="local",
                             work_ms=40, decode_ms=decodes[i], tail_ms=10,
                             lower_ms=first[i] if bounded else None, expanded=expanded,
                             first_ms=first[i] if expanded else None))
        result[name] = dict(sequence=1, limit=8, nominated=2, eligible=len(allowed),
                            filtered=[] if not original else [dict(index=0, reason="capacity")],
                            f=labels[original], f_start_ms=starts[original], f_first_ms=rows[0]["first_ms"],
                            f_evaluated=1, shadow=labels[chosen], shadow_first_ms=first[chosen],
                            bounded=bounded, expanded=sum(r["expanded"] for r in rows), rows=rows)
    return result


def _round(x):
    return int(x + Fraction(1, 2))


def _windows(hourly):
    raw = (Path(__file__).parent / "cell-lab/windows.json").read_bytes()
    same(sha256(raw).hexdigest(), SAMPLES)
    choices = [[] for _ in range(5)]
    series = []
    for row in json.loads(raw):
        points = []
        for i, (short, long, first, tpot, gap, wait) in enumerate(row["observations"]):
            qps = 2 + i*4
            scale = qps//2
            qualified = (short+long) * scale
            tokens = qualified*128
            price = Fraction((hourly + row["extra_yuan"])*100_000_000, tokens*60) if tokens and hourly else None
            if short+long >= 90 and price is not None:
                choices[i].append((price, row["method"]))
            points.append(dict(qps=qps, requests=scale*100, qualified=qualified, short=short*scale,
                               long=long*scale, tokens=tokens, percent=short+long, ttft_ms=first,
                               tpot_ms=tpot, gap_ms=gap, wait_ms=wait,
                               fen_per_million=None if price is None else _round(price)))
        idx = next(i for i, item in enumerate(points) if item["percent"] < 90)
        left, right = points[idx-1], points[idx]
        crossing = left["qps"] + Fraction(4*(left["percent"]-90), left["percent"]-right["percent"])
        series.append(dict(method=row["method"], extra_yuan=row["extra_yuan"], peak_qps=left["qps"],
                           crossing_milli_qps=_round(1000*crossing), samples=points))
    return dict(source="synthetic-60s-v1", seconds=60, arrival_seconds=50, threshold=90, tokens_per_request=128,
                methods=series, cheapest=[min(v, key=lambda pair: pair[0])[1] if v else None for v in choices])


def reconcile_prepare(src, report):
    p = src["token_prepare"]
    layouts = [dict(layout=kind, healthy=_snapshot(kind, None), lost=_snapshot(kind, 8))
               for kind in ("full", "internal", "split")]
    stage = dict(cell="C1", group="G1", run="T001", epoch=1, phase=1, attempt=1, registration=1,
                 tenant="alpha", project="alpha-one")
    same(report, dict(schema="tachy.token.prepare.v1", source="host-prepare", synthetic=True, inputs=p,
                      execution_allowed=False, resource_lease=False, stage=stage, analysis=_analysis(),
                      layouts=layouts, attempt=_attempt(p), decision=_decision(p), windows=_windows(p["hourly_yuan"])))
