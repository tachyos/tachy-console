"""Project an operator-provided, already authorized public reporting window.

No provider access, identity assumption, command input, or synthetic records.
The trusted upstream defines the accessible subset before the handoff.
"""
from __future__ import annotations

from management_plan import MAX_INT, exact, identifier, integer, require

SCHEMA = "tachy.console.operations.v1"
LIMIT = 512 * 1024
FIELDS = "schema cluster domain generation issuer revision window_start_ms observed_at_ms"
COLUMNS = {
    "tenants": "id",
    "projects": "id tenant gpu_quota",
    "runs": ("id project kind instance model state submitted_ms started_ms first_token_ms finished_ms "
             "input_tokens output_tokens delivered_tokens qualified_tokens"),
    "proposals": ("id project action target requested_by submitted_ms expires_ms decision "
                  "reviewed_by reviewed_ms"),
    "events": "id at_ms actor action target",
}
RUN_CLOCKS = dict(submit="submitted_ms", start="started_ms", first_token="first_token_ms", finish="finished_ms")
DECISIONS = dict(approve="approved", reject="rejected", withdraw="withdrawn")
LIMITS = dict(tenants=128, projects=256, runs=1000, proposals=256, events=2048)
DATE_LIMIT = 8_640_000_000_000_000


def blank(plan):
    return dict(schema=SCHEMA, cluster=plan["cluster"], domain=plan["domain"], generation=plan["generation"],
                issuer=None, revision=None, window_start_ms=None, observed_at_ms=None,
                tenants=[], projects=[], runs=[], proposals=[], events=[])


def _index(field, rows):
    require(type(rows) is list and len(rows) <= LIMITS[field])
    result = {}
    for item in rows:
        exact(item, COLUMNS[field])
        key = item["id"]
        require(identifier(key))
        result[key] = item
    require(len({k.lower() for k in result}) == len(rows))
    return result


def _run(item, instances, models, start, end):
    require(item["kind"] in ("agent", "token"))
    state = item["state"]
    require(state in ("queued", "running", "succeeded", "failed", "cancelled"))
    engine, model = item["instance"], item["model"]
    require(model is None or (identifier(model) and model in models))
    if engine is not None:
        require(identifier(engine) and engine in instances and instances[engine]["model"] == model)
    submitted, started, first, finished = (item[key] for key in RUN_CLOCKS.values())
    require(integer(submitted, start, end))
    require(started is None or integer(started, submitted, end))
    require(first is None or (started is not None and integer(first, started, end)))
    require(finished is None or integer(finished, first or started or submitted, end))
    require((state in ("queued", "running")) == (finished is None))
    if state == "queued":
        require(started is None)
    if state in ("succeeded", "running"):
        require(started is not None)
    for key in ("input_tokens", "output_tokens", "delivered_tokens", "qualified_tokens"):
        require(item[key] is None or integer(item[key]))
    produced, delivered, qualified = (item[k] for k in ("output_tokens", "delivered_tokens", "qualified_tokens"))
    require(started is not None or produced in (None, 0))
    require(first is None or produced != 0)
    if delivered is not None:
        require(state == "succeeded" and produced is not None and delivered <= produced)
    if qualified is not None:
        require(delivered is not None and qualified <= delivered)


def _proposal(item, targets, start, end):
    action = item["action"]
    target = item["target"]
    require(identifier(action) and action in targets and identifier(target) and target in targets[action])
    if action == "quota":
        require(target == item["project"])
    author, reviewer = item["requested_by"], item["reviewed_by"]
    decision, when = item["decision"], item["reviewed_ms"]
    require(identifier(author) and decision in ("pending", *DECISIONS.values()))
    require(integer(item["submitted_ms"], start, end))
    require(integer(item["expires_ms"], item["submitted_ms"] + 1, DATE_LIMIT))
    if decision == "pending":
        require(when is None and reviewer is None)
    else:
        require(identifier(reviewer))
        require(integer(when, item["submitted_ms"], min(end, item["expires_ms"] - 1)))
        require((reviewer.lower() == author.lower()) == (decision == "withdrawn"))


def _events(rows, runs, proposals, start, end):
    previous = start
    phases = {}
    for event in rows:
        key, action, stamp = event["target"], event["action"], event["at_ms"]
        require(identifier(key) and identifier(action) and identifier(event["actor"]))
        require(integer(stamp, previous, end))
        previous = stamp
        # Same-millisecond events may interleave. Enforce causality per object,
        # including when a task and an approval share a public identifier.
        subject = (action in RUN_CLOCKS, key)
        phase = tuple(RUN_CLOCKS).index(action) if subject[0] else int(action != "propose")
        require(phase > phases.get(subject, -1))
        phases[subject] = phase
        if action in RUN_CLOCKS:
            require(key in runs and runs[key][RUN_CLOCKS[action]] == stamp)
        else:
            require(key in proposals)
            item = proposals[key]
            if action == "propose":
                require(stamp == item["submitted_ms"] and event["actor"] == item["requested_by"])
            else:
                require(action in DECISIONS and item["decision"] == DECISIONS[action])
                require(stamp == item["reviewed_ms"] and event["actor"] == item["reviewed_by"])


def validate_records(doc, plan):
    exact(doc, FIELDS + " " + " ".join(COLUMNS))
    require(doc["schema"] == SCHEMA and identifier(doc["issuer"]) and integer(doc["revision"], 1))
    require((doc["cluster"], doc["domain"]) == (plan["cluster"], plan["domain"]), "identity")
    require(integer(doc["generation"], 1) and doc["generation"] == plan["generation"], "generation")
    start, end = doc["window_start_ms"], doc["observed_at_ms"]
    require(integer(start, 1, DATE_LIMIT) and integer(end, start, DATE_LIMIT), "window")
    tenants, projects, runs, proposals, events = (_index(k, doc[k]) for k in COLUMNS)
    for project in projects.values():
        require(identifier(project["tenant"]) and project["tenant"] in tenants)
        require(project["gpu_quota"] is None or integer(project["gpu_quota"], 0, 65535))
    instances = {i["id"]: i for i in plan["instances"]}
    nodes = {i["id"] for i in plan["nodes"]}
    models = {m["id"] for m in plan["models"]}
    targets = dict(drain=nodes, restore=nodes, stage=models, deploy=instances,
                   retire=instances, quota=projects)
    for item in (*runs.values(), *proposals.values()):
        require(identifier(item["project"]) and item["project"] in projects)
    for item in runs.values():
        _run(item, instances, models, start, end)
    for name in ("input_tokens", "output_tokens", "delivered_tokens", "qualified_tokens"):
        require(sum((item[name] or 0) for item in runs.values()) <= MAX_INT)
    for item in proposals.values():
        _proposal(item, targets, start, end)
    _events(events.values(), runs, proposals, start, end)
    return end


def advances(previous, new):
    """Allow corrections with unchanged measurement time, never re-date their facts."""
    return (previous.get("issuer") == new["issuer"]
            and integer(previous.get("revision"), 1)
            and integer(previous.get("observed_at_ms"), 1)
            and new["revision"] > previous["revision"]
            and new["observed_at_ms"] >= previous["observed_at_ms"])
