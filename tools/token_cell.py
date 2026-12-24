"""Check local four-member observations and queue estimates before exposing them.

Reconciliation only accepts or rejects the private executable's report. It does
not supply a report if execution or any of the evidence checks fail.
"""
from token_reconcile import integer, same

_DIFFERENCE = {
    "ready": None, "prefix": "cache32", "full": "cache45", "duplicate": "activation_mismatch",
    "stale": "stale_registration", "cancelled": "cancel_90", "unused": "no_consumer",
    "late_reader": "reader_held", "recovered": "activation_replay", "lost_member": "missing_exit",
    "unmetered": "usage_gap", "corrupt": "payload_mismatch", "rebound": "registration_changed",
}
_READINESS_STOPS = {"revoked": "revoked", "budget": "root_limit"}
_SCOPE = ["C1", "G1", 1, "alpha", "alpha-one", "T001", 1, 2, "host-window-sum-2-v1", "u8-v1"]
_GRAVITY_KEYS = {"slot_ms", "local_ms", "rate_kib_ms", "busy_kib", "resident_ranks", "fresh"}


def valid_cell(src):
    return (src.keys() == {"token_cell"} and type(src["token_cell"]) is str
            and src["token_cell"] in _DIFFERENCE)


def valid_gravity(src):
    g = src.get("token_gravity")
    return (src.keys() == {"token_gravity"} and type(g) is dict and g.keys() == _GRAVITY_KEYS
            and integer(g["slot_ms"], 600) and integer(g["local_ms"], 600)
            and integer(g["rate_kib_ms"], 64, 1) and integer(g["busy_kib"], 32)
            and integer(g["resident_ranks"], 4) and type(g["fresh"]) is bool)


def reconcile_cell(src, report):
    case = src["token_cell"]
    opened = case not in ("duplicate", "lost_member")
    first_open = opened and case != "recovered"
    # Four shards carry one logical input. A copied page may be incomplete,
    # and a previously visible page can lose its registration before reading.
    members = []
    read = opened and case not in ("stale", "cancelled", "unused", "corrupt", "rebound", *_READINESS_STOPS)
    for node, time in enumerate((30, 40, 60, 100), 1):
        cancelled = node == 4 and case == "cancelled"
        visible = opened and not cancelled and not (node == 4 and case in ("stale", "corrupt"))
        copied = 12288 if opened and not cancelled else 0
        members.append(dict(node=node, prepared=True, active=opened or node < 4,
                            visible_ms=time if visible else None, copied_bytes=copied,
                            unread_bytes=0 if read else copied, readers=3 if read else 0,
                            released=node < 4 or case != "lost_member"))
    visible = [m["visible_ms"] for m in members if m["visible_ms"] is not None]
    start = max(80, *visible) if len(visible) == 4 and case not in ("unused", "rebound", *_READINESS_STOPS) else None
    logical = 45 if start is not None else 0
    reuse = {"prefix": 32, "full": 45, "unmetered": None}.get(case, 0)
    totals = dict(
        first_active=4 if first_open else 3, active=sum(m["active"] for m in members),
        visible=len(visible), starts=int(start is not None), start_ms=start,
        extra_ms=None if start is None else start - 80,
        copied_bytes=sum(m["copied_bytes"] for m in members),
        unread_bytes=sum(m["unread_bytes"] for m in members),
        readers=sum(m["readers"] for m in members),
        logical_input=logical, exact_reuse=reuse, prefill=None if reuse is None else logical - reuse,
        output=3 if start is not None else 0, beta_held=opened,
        pending_devices=8 if case == "lost_member" else 0,
        first_difference=_READINESS_STOPS[case] if case in _READINESS_STOPS else _DIFFERENCE[case])
    checks = dict(
        committed=True, first_open=first_open, ready=opened, held_at_cancel=case == "cancelled",
        held_at_110=case == "late_reader", cleanup_ms=130 if case == "late_reader" else 110 if opened else 0,
        free_with_beta=int(opened), egress_before_bytes=49152 if opened else 0, egress_after_bytes=0)
    same(report, dict(schema="tachy.token.cell.v1", synthetic=True, source="host-process",
                      resource_lease=False, execution_allowed=False, case=case, scope=_SCOPE,
                      processes=dict(spawned=4, distinct=4, reaped=4), slot_ms=80,
                      totals=totals, members=members, checks=checks,
                      reference_output=[87, 131, 218] if start is not None else []))


def _candidate(g, policy, group):
    slot = g["slot_ms"] if group == "G1" else g["local_ms"]
    row = dict(policy=policy, group=group, slot_ms=slot, preload=False, evaluated=1)
    if not g["fresh"]:
        return dict(row, visible_ms=None, start_ms=None, extra_ms=None, copy_kib=None, reason="stale")
    resident = g["resident_ranks"] if policy in "DEF" else 0
    if group == "G2" or resident == 4:
        return dict(row, visible_ms=[0] * 4, start_ms=slot, extra_ms=0, copy_kib=0, reason="local")
    copy = 12 * (4 - resident)
    if policy in "AB":
        reason = "on_demand"
    elif slot == 0:
        reason = "no_overlap"
    elif g["busy_kib"] + copy > 80 - 16:
        reason = "protected"
    else:
        reason = "overlap"
        row["preload"] = True
    base = 0 if row["preload"] else slot
    rate = g["rate_kib_ms"]
    # A single shared egress carries all missing shards in node order.
    visible = [0 if rank <= resident else base + (12 * (rank - resident) + rate - 1) // rate + sync
               for rank, sync in enumerate((18, 16, 24, 52), 1)]
    start = max(slot, *visible)
    return dict(row, visible_ms=visible, start_ms=start, extra_ms=start - slot, copy_kib=copy, reason=reason)


def reconcile_gravity(src, report):
    g = src["token_gravity"]
    first, other = ("G1", "G2") if g["slot_ms"] <= g["local_ms"] else ("G2", "G1")
    rows = []
    for policy in "ABCDEF":
        row = _candidate(g, policy, first)
        if g["fresh"] and (policy in "BE" or policy == "F" and row["extra_ms"] > 0):
            row = min(row, _candidate(g, policy, other),
                      key=lambda r: (r["start_ms"], r["slot_ms"], r["group"]))
            row["evaluated"] = 2
        rows.append(row)
    same(report, dict(schema="tachy.token.gravity.v1", synthetic=True, source="projection",
                      resource_lease=False, execution_allowed=False, inputs=g, rows=rows))
