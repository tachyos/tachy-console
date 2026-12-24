"""Independently validate each prefetch decision using prior approved rows."""
from token_reconcile import integer, same

_KEYS = {"gap_ms", "link_kib_ms", "protect_kib_ms", "held_kib", "root_kib", "cancel_first", "fresh"}


def valid_window(src):
    w = src.get("token_window")
    return (src.keys() == {"token_window"} and type(w) is dict and w.keys() == _KEYS
            and integer(w["gap_ms"], 200, 1) and integer(w["link_kib_ms"], 8, 1)
            and integer(w["protect_kib_ms"], w["link_kib_ms"])
            and integer(w["held_kib"], 144) and integer(w["root_kib"], 384)
            and type(w["cancel_first"]) is bool and type(w["fresh"]) is bool)


def reconcile_window(src, report):
    w = src["token_window"]
    net = w["link_kib_ms"] - w["protect_kib_ms"]
    gap = w["gap_ms"]
    initial = peak = w["held_kib"]
    end = 7 * gap
    rows = []
    for phase in range(1, 9):
        now = (phase - 1) * gap
        # Each grant consumes the entire burst, independently of occupancy.
        # A cancelled row belongs in both lists until the scheduled exit.
        issued = [r for r in rows if r["release_ms"] is not None]
        held = [r for r in issued if r["release_ms"] > now]
        group = "G2" if sum(r["group"] == "G1" for r in held) == 2 else "G1"
        room = 144 - initial - 48 * len(held)
        credit = min(48, (now - issued[-1]["at_ms"]) * net) if issued else (48 if net else 0)
        budget = w["root_kib"] - 48 * len(issued)
        released = None
        if not w["fresh"]:
            outcome = "stale"
        elif budget < 48:
            outcome = "budget"
        elif room < 48:
            outcome = "space"
        elif credit < 48:
            outcome = "rate"
        else:
            outcome = "cancelled" if phase == 1 and w["cancel_first"] else "admitted"
            released = now + 52 + (47 + net) // net
            peak = max(peak, initial + (len(held) + 1) * 48)
            end = max(end, released)
        rows.append(dict(phase=phase, at_ms=now, group=group, room_kib=room,
                         credit_kib=credit, budget_kib=budget, outcome=outcome, release_ms=released))
    granted = sum(r["release_ms"] is not None for r in rows)
    totals = dict(grants=granted, cancelled=sum(r["outcome"] == "cancelled" for r in rows),
                  deferred=8 - granted, charged_kib=48 * granted, peak_held_kib=peak,
                  final_held_kib=initial, end_ms=end, required_kib_s=(47_999 + gap) // gap,
                  available_kib_s=net * 1000, rate_fit=gap * net >= 48)
    same(report, dict(schema="tachy.token.window.v1", source="admission-replay", inputs=w,
                      synthetic=True, execution_allowed=False, resource_lease=False,
                      rows=rows, totals=totals))
