"""Cross-check the synthetic C45 and C46 reports before making them visible.

No inputs describe actual tenants, provider accounts or transfers. Published
figures come from Rust. The equations here can only accept or refuse a report.
"""
import json

from token_invariants import _check_supply


def integer(value, upper, lower=0):
    return type(value) is int and lower <= value <= upper


def valid_allocation(src):
    return (src.keys() == {"token_allocation", "hourly_cents", "alpha_weight", "beta_weight", "repeat", "supply"}
            and src["token_allocation"] == "hour-v1" and integer(src["hourly_cents"], 100_000_000)
            and all(src[k] is None or integer(src[k], 10_000) for k in ("alpha_weight", "beta_weight"))
            and type(src["repeat"]) is bool and src["supply"] in ("ready", "unused", "cancelled", "hole", "stale"))


def valid_billing(src):
    if (src.keys() != {"schema", "usage", "rates", "write_mode", "context", "batch", "boundary",
                       "commitment", "revision", "repeat"} or src["schema"] != "tachy.token.billing.v1"
            or type(src["usage"]) is not dict or type(src["rates"]) is not dict):
        return False
    usage, rates = src["usage"], src["rates"]
    return (usage.keys() == {"input", "read", "write", "output"}
            and rates.keys() == {"normal", "hit", "write", "output"}
            and all(integer(v, 1_000_000_000) for v in usage.values())
            and all(integer(v, 1_000_000) for v in rates.values())
            and src["write_mode"] in ("exclusive", "additive")
            and max(usage["read"], usage["write"]) <= usage["input"]
            and (src["write_mode"] == "additive" or usage["read"] + usage["write"] <= usage["input"])
            and integer(src["context"], 1_000_000, 1) and type(src["batch"]) is bool
            and not (src["batch"] and src["context"] > 32768)
            and integer(src["boundary"], 59, 1) and integer(src["commitment"], 1_000_000)
            and integer(src["revision"], 5, 1) and type(src["repeat"]) is bool
            and (not src["repeat"] or src["revision"] >= 4))


def same(actual, expected):
    def wire(x):
        return json.dumps(x, allow_nan=False, sort_keys=True, separators=(",", ":"))
    if wire(actual) != wire(expected):
        raise ValueError("inconsistent token evidence")


def _shares(amount, weights):
    # The chronological and actor order in this fixture is also the stable tie order.
    quotients, fractions = zip(*(divmod(amount * w, sum(weights)) for w in weights))
    counts = list(quotients)
    for i in sorted(range(len(weights)), key=lambda i: -fractions[i])[:amount - sum(counts)]:
        counts[i] += 1
    return counts


def reconcile_allocation(src, report, supply_fields):
    supplied = report["supply"]
    if type(supplied) is not dict or supplied.keys() != supply_fields:
        raise ValueError("unexpected supply columns")
    _check_supply(supplied, src["supply"])
    total = src["hourly_cents"]
    pool, direct, idle = _shares(total, (30, 15, 15))
    weights = (src["alpha_weight"], src["beta_weight"])
    alpha, beta = _shares(pool, weights) if None not in weights and sum(weights) else (0, 0)
    pending = pool - alpha - beta
    segments = [
        dict(id="shared", start=0, end=30, cost=pool, alpha=alpha, beta=beta, idle=0, unallocated=pending),
        dict(id="retry", start=30, end=45, cost=direct, alpha=direct, beta=0, idle=0, unallocated=0),
        dict(id="idle", start=45, end=60, cost=idle, alpha=0, beta=0, idle=idle, unallocated=0),
    ]
    totals = dict(total=total, direct=direct, shared=alpha + beta, idle=idle, unallocated=pending,
                  alpha=alpha + direct, beta=beta, unique_events=3, duplicates=int(src["repeat"]),
                  busy_minutes=45, idle_minutes=15)
    same(report, dict(schema="tachy.token.allocation.v1", synthetic=True, inputs=src, totals=totals,
                      segments=segments, supply=supplied, cash_savings=None, capacity_gain=None))


def reconcile_billing(src, report):
    use, rates = src["usage"], src["rates"]
    normal = use["input"] - use["read"] - (use["write"] if src["write_mode"] == "exclusive" else 0)
    numerator = (normal * rates["normal"] + use["read"] * rates["hit"]
                 + use["write"] * rates["write"] + use["output"] * rates["output"])
    factor = 50 if src["batch"] else 200 if src["context"] > 32768 else 100
    quote = dict(normal=normal, factor=factor, total=(numerator * factor + 50_000_000) // 100_000_000)
    sales = [dict(accepted=t, delivered=t + 2, plan="A" if t < src["boundary"] else "B",
                  amount=1232 if t < src["boundary"] else 616) for t in (29, 30)]
    quoted = sum(s["amount"] for s in sales)
    accrued = max(quoted, src["commitment"])
    history = []
    for rev in range(1, src["revision"] + 1):
        supplier = 2500 if rev == 1 else 2000
        cost = 38400 + 1600 + supplier
        refund = 200 if rev >= 4 else 0
        settled = accrued - refund if rev >= 3 else None
        history.append(dict(revision=rev, cost=cost, rental=38400, other=1600, supplier=supplier,
                            estimated=rev == 1, quoted=quoted, accrued=accrued, refund=refund,
                            settled=settled, cash=settled if rev == 5 else None,
                            margin=settled - cost if rev >= 3 else None))
    same(report, dict(schema="tachy.token.billing.report.v1", synthetic=True, inputs=src, quote=quote,
                      sales=sales, history=history, duplicates=int(src["repeat"]), supplier_device_hours=None))
