"""Check the complete three-path trace against the original bounded request.

Derive the next opening directly from sorted reader exits. Never use a value
from the reported rows as input to the calculation or to a real scheduler.
"""
from token_reconcile import integer, same

_CASES = ("normal", "late", "cancel", "corrupt", "rebound")
_FIELDS = set("case gap_ms lead_ms wire_kib_ms held_kib root_kib target_ms".split())


def valid_batch(src):
    if type(src) is not dict or src.keys() not in ({"token_batch"}, {"token_expand"}):
        return False
    p = next(iter(src.values()))
    return (type(p) is dict and p.keys() == _FIELDS
            and type(p["case"]) is str and p["case"] in _CASES
            and integer(p["gap_ms"], 120, 1) and integer(p["lead_ms"], 160, 1)
            and integer(p["wire_kib_ms"], 4, 1) and integer(p["held_kib"], 112)
            and integer(p["root_kib"], 384) and integer(p["target_ms"], 1600, 1))


def _path(p, mode, expand):
    held, rate = p["held_kib"], p["wire_kib_ms"]
    slots = (160 - held) // 48
    waiting = [j * p["gap_ms"] for j in range(8)]
    ends, rows, times = [], [], []
    wire = prepaid = groups = 0
    peak = held

    def opening(count):
        return max(wire, ends[-count][0]) if len(ends) >= count else wire

    while waiting:
        first = waiting[0]
        # A batch already on the wire is never interrupted. Once the first
        # gate opens no later arrival may slip ahead of on-demand work.
        due = first + p["lead_ms"]
        a, now = first, max(due, opening(slots))
        if mode != "demand" and slots > 1 and 48 * (prepaid+1) <= p["root_kib"]:
            free = max(first, opening(slots-1))
            if mode == "once":
                free = next((v for v in waiting if v >= free), due)
            if free < due:
                a, now = (free if mode == "once" else first), free
                prepaid += 1
        waiting.remove(a)
        gate = a + p["lead_ms"]
        wire = now + 48 // rate
        active = [g for end, g in ends if end > now]
        choices = [(max(gate, wire + tail), g) for g, tail in [(1, 52), (2, 10)] if active.count(g) < 2]
        start, g = min(choices)
        effort = 1 if choices[0][0] == gate else len(choices)
        groups += effort
        fault = p["case"] if not a else "normal"
        ok = fault in ("normal", "late")
        end = start + (72 if fault == "late" else 8)
        if ok:
            times.append((start, start-a))
        ends.append((end, g))
        ends.sort()
        peak = max(peak, held + 48 * (1 + len(active)))
        tails = (18, 16, 24, 52) if g == 1 else (8, 8, 8, 10)
        visible = [now + 12*k//rate + t for k, t in enumerate(tails, 1)]
        if fault == "corrupt":
            visible[-1] = None
        h = dict(admit_ms=now, slot_ms=max(gate, now), group=f"G{g}", predicted_ms=start,
                 visible_ms=visible, start_ms=start if ok else None, release_ms=end,
                 e_groups=len(choices), f_groups=effort, index_groups=effort,
                 guard_calls=int(ok or fault == "rebound"), readers=12*int(ok),
                 input_tokens=45*int(ok), tokens=[87, 131, 218] if ok else [],
                 copy_kib=48, unread_kib=48*int(not ok))
        rows.append(dict(phase=1+a//p["gap_ms"], arrival_ms=a, gate_ms=gate,
                         route="prefetch" if now < gate else "demand",
                         outcome="started" if ok else fault, wire_end_ms=wire, handoff=h))
    n = len(times)
    work = {}
    if expand:
        work["work"] = dict(published_shards=64, groups=groups, matched=8,
                            reference_shards=4*groups, planned_shards=32)
    return dict(**work, rows=sorted(rows, key=lambda r: r["phase"]),
                totals=dict(starts=n, met=sum(t <= p["target_ms"] for _, t in times),
                            prefetch=prepaid, demand=8-prepaid, charged_kib=prepaid*48,
                            copy_kib=384, unread_kib=(8-n)*48, readers=n*12,
                            input_tokens=n*45, output_tokens=n*3,
                            worst_start_ms=max(t for _, t in times) if n == 8 else None,
                            last_start_ms=max(t for t, _ in times) if n == 8 else None,
                            end_ms=ends[-1][0], wire_ms=384//rate, peak_held_kib=peak, final_held_kib=held))


def reconcile_batch(src, report):
    expand = "token_expand" in src
    kind = "expand" if expand else "batch"
    p = src["token_" + kind]
    paths = {key: _path(p, key, expand) for key in ("demand", "once", "queued")}
    same(report, dict(schema=f"tachy.token.{kind}.v1", synthetic=True, resource_lease=False,
                      execution_allowed=False, source="host-" + kind, inputs=p,
                      comparable=p["case"] in ("normal", "late"), **paths))
