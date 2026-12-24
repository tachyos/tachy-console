"""Reconcile a single real local load and its four independent shadow choices.

This fixture's missing members always form a suffix, and the fourth has
the longest tail. A closed form therefore suffices to check the Rust walk.
"""
from token_cell import reconcile_cell
from token_reconcile import integer, same

_STOPS = {"stale": "stale_registration", "corrupt": "payload_mismatch",
          "rebound": "registration_changed", "revoked": "revoked", "budget": "root_limit"}
_MISMATCH = {"project", "revision", "destination", "registration"}
_CASES = _MISMATCH | set(_STOPS) | {"ready", "expired", "gap", "relist"}
_TIMES = [30, 40, 60, 100]


def valid_ready(src):
    p = src.get("token_ready")
    return (src.keys() == {"token_ready"} and type(p) is dict
            and p.keys() == {"case", "groups", "backup_ms", "headroom_kib"}
            and type(p["case"]) is str and p["case"] in _CASES
            and integer(p["groups"], 8, 2) and integer(p["backup_ms"], 300)
            and integer(p["headroom_kib"], 48))


def _ranking(p, now, count, live, policy):
    n = p["groups"]
    slots = [max(now, 80)] + [max(now, p["backup_ms"])] * (n - 1)
    best = None
    for evaluated, (slot, group) in enumerate(sorted(zip(slots, range(1, n + 1))), 1):
        if not live:
            return dict(group=f"G{group}", slot_ms=slot, start_ms=None, extra_ms=None,
                        copy_kib=None, reason="stale", evaluated=1, online_shards=0)
        complete = 4 if group == n else count if group == 1 and policy != "cold" else 0
        missing = (4 - complete) * 12
        cause = ("local" if not missing else "no_overlap" if now == slot else
                 "protected" if missing > p["headroom_kib"] else "overlap")
        start = slot
        if missing:
            start = max(slot, (now if cause == "overlap" else slot) + missing + 52)
        if best is None or start < best["start_ms"]:
            best = dict(group=f"G{group}", slot_ms=slot, start_ms=start, extra_ms=start - slot,
                        copy_kib=missing, reason=cause)
        if policy != "full" and start == slot:
            break
    return dict(best, evaluated=evaluated, online_shards=0 if policy == "indexed" else evaluated * 4)


def _row(p, step, now):
    case = p["case"] if step == 4 else "ready"
    checked = step - int(case == "corrupt")
    accepted = step - int(case in ("stale", "corrupt"))
    lifetime = 40 if step == 3 and p["case"] == "expired" else 80

    def event(seq, kind, state):
        return dict(sequence=seq, kind=kind, state=state, observed_ms=now, expires_ms=now+lifetime)

    state = "live"
    seq = step
    events = [event(step, "full" if step == 1 else "next", state)]
    if case in ("stale", "corrupt", "expired"):
        state, seq, events = ("expired" if case == "expired" else "blocked"), 3, []
    elif case in ("gap", "relist"):
        state, seq, events = "gap", 5, [event(5, "next", "gap")]
        if case == "relist":
            state, seq = "relisted", 6
            events.append(event(seq, "full", state))
    elif case in _MISMATCH:
        state, events = "mismatch", [event(4, "next", "mismatch")]
    elif case == "revoked":
        state = "revoked"
    row = dict(at_ms=now, sequence=seq, state=state, events=events,
               host=[i < checked for i in range(4)], visible=[i < accepted for i in range(4)],
               barrier=dict(remaining=4-accepted, ready_ms=100 if accepted == 4 else None),
               prepared_shards=4*p["groups"] if state in ("live", "relisted", "revoked") else 0)
    for policy in ("cold", "full", "adaptive", "indexed"):
        row[policy] = (None if state in ("revoked", "blocked") else
                       _ranking(p, now, accepted, state in ("live", "relisted"), policy))
    return row


def reconcile_ready(src, report):
    p = src["token_ready"]
    case = p["case"]
    actual = report["actual"]
    reconcile_cell({"token_cell": case if case in _STOPS else "ready"}, actual)
    first = _STOPS.get(case, {"ready": None, "relist": "gap"}.get(case, case))
    expected = dict(schema="tachy.token.ready.v1", source="host-shadow", synthetic=True,
                    resource_lease=False, execution_allowed=False, inputs=p, actual=actual,
                    initial=dict(visible_ms=_TIMES, start_ms=100, extra_ms=20, copy_bytes=49152),
                    first_difference=first, rows=[_row(p, i, t) for i, t in enumerate(_TIMES, 1)])
    if case == "budget":
        expected["limit"] = dict(at_ms=100, admitted_bytes=49152, current_bytes=49151,
                                 debited_bytes=49152, guard_calls=0)
    same(report, expected)
