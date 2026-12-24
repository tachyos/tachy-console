"""Independent arithmetic check of a closed eight-phase Host simulation.

Only validates a completed report. No transfer, fallback or journal access.
The full event runner lives in cell-lab. Here each grant can be described by
a pair (group, release time), as credit always empties on a complete batch.
"""
from token_reconcile import integer, same

_CASES = ("normal", "gap", "cancel", "corrupt", "rebound", "late", "cut")
_FIELDS = set("case gap_ms lead_ms net_kib_ms held_kib root_kib price_fen_gib".split())


def valid_stream(src):
    p = src.get("token_stream")
    return (src.keys() == {"token_stream"} and type(p) is dict and p.keys() == _FIELDS
            and type(p["case"]) is str and p["case"] in _CASES
            and integer(p["gap_ms"], 120, 1) and integer(p["lead_ms"], 160, 1)
            and integer(p["net_kib_ms"], 4) and integer(p["held_kib"], 144)
            and integer(p["root_kib"], 384)
            and (p["price_fen_gib"] is None or integer(p["price_fen_gib"], 1000)))


def _path(p, retry):
    held, rate, cap = p["held_kib"], p["net_kib_ms"], p["root_kib"]
    active, rows = [], []
    now = used = starts = reads = 0
    last = cut = None
    peak = held
    for j in range(8):
        a = j * p["gap_ms"]
        now = max(now, a)
        gate = a + p["lead_ms"]
        fault = p["case"] if not j else "normal"
        checks = []
        while True:
            active = [(t, g) for t, g in active if t > now]
            budget = 0 if cut is not None and now >= cut else cap - used
            credit = 0 if not rate else 48 if last is None else min(48, (now-last)*rate)
            room = 144 - held - 48 * len(active)
            reason = ("deadline" if now >= gate else "gap" if fault == "gap" else
                      "budget" if budget < 48 else "protected" if not rate else
                      "space" if room < 48 else "rate" if credit < 48 else "ready")
            checks.append(dict(at_ms=now, budget_kib=budget, credit_kib=credit, room_kib=room, reason=reason))
            if retry and reason == "space" and active:
                now = min(gate, min(active)[0])
            elif retry and reason == "rate":
                now = min(gate, last + (47+rate)//rate)
            else:
                break
            if cut is not None:
                now = min(cut, now)
        row = dict(phase=j+1, arrival_ms=a, checks=checks, outcome=reason, handoff=None)
        rows.append(row)
        if reason != "ready":
            continue
        # In both groups the last rank is the critical one for all four rates.
        last = now
        candidates = [(max(gate+offset, now+48//rate+tail), g, gate+offset)
                      for g, offset, tail in [(1, 0, 52), (2, 12, 10)]
                      if sum(active_g == g for _, active_g in active) < 2]
        start, group, slot = min(candidates)
        first, _, first_slot = candidates[0]
        f = 1 if first == first_slot else len(candidates)
        if fault == "cut":
            cut = start
        denied = cut is not None and start >= cut
        outcome = ("cut" if denied else fault if fault in ("cancel", "corrupt", "rebound") else "started")
        ok = outcome == "started"
        tails = [18, 16, 24, 52] if group == 1 else [8, 8, 8, 10]
        visible = [now + (12*k)//rate + t for k, t in enumerate(tails, 1)]
        if outcome == "corrupt":
            visible[3] = None
        end = start + (72 if fault == "late" else 8)
        active.append((end, group))
        peak = max(peak, held + 48*len(active))
        used += 48
        starts += int(ok)
        reads += 12*int(ok)
        row.update(outcome=outcome, handoff=dict(group=f"G{group}", slot_ms=slot, admit_ms=now,
                   predicted_ms=start, visible_ms=visible, start_ms=start if ok else None,
                   release_ms=end, e_groups=len(candidates), f_groups=f, index_groups=f,
                   guard_calls=int(ok or outcome == "rebound"), readers=12*int(ok),
                   input_tokens=45*int(ok), tokens=[87, 131, 218] if ok else [],
                   copy_kib=48, unread_kib=48*int(not ok)))
    unread = used - starts*48

    def nano(kib):
        price = p["price_fen_gib"]
        return None if price is None else (price*kib*10_000_000 + 524_288)//1_048_576

    polls = sum(r["checks"][-1]["at_ms"]-r["checks"][0]["at_ms"]+1 for r in rows)
    work = dict(published_shards=64, previews=used//48+int(p["case"] == "gap"),
                full_plans=2*(used//48), poll_checks=polls)
    return dict(rows=rows, cut_ms=cut, work=work, totals=dict(checks=sum(len(r["checks"]) for r in rows),
                grants=used//48, starts=starts, deferred=8-used//48, charged_kib=used, copy_kib=used,
                unread_kib=unread, readers=reads, input_tokens=45*starts, output_tokens=3*starts,
                peak_held_kib=peak, final_held_kib=held, end_ms=max([now]+[t for t, _ in active]),
                copy_nano=nano(used), unread_nano=nano(unread)))


def reconcile_stream(src, report):
    p = src["token_stream"]
    same(report, dict(schema="tachy.token.stream.v1", synthetic=True, resource_lease=False,
                      execution_allowed=False, source="host-stream", inputs=p,
                      once=_path(p, False), queued=_path(p, True)))
