"""Transactional, synthetic Console lab. No credentials, scheduler or device I/O.

The selected scope is a demo view, not a principal. Only the host application
supplies the database path and the deterministic Rust projection callback.
"""
from __future__ import annotations

import copy
import hashlib
import json
import re
import secrets
import sqlite3
import time
from pathlib import Path
from threading import Lock
from typing import Callable
from urllib.parse import parse_qsl

if __package__:
    from . import factory_lab_store as journal
    from . import factory_release as release
    from . import factory_package as package
else:
    import factory_lab_store as journal
    import factory_release as release
    import factory_package as package

SOURCE = "tachy.factory.lab.v1"

LAYOUTS = {"dual4": 8, "single8": 8, "split4": 8, "fleet16": 16}
PROJECTS = {"alpha-one": "alpha", "alpha-two": "alpha", "beta-one": "beta"}
SCOPES = ("platform", "alpha", "alpha-one", "alpha-two", "beta")
CANCELLABLE = ("running", "queued", "blocked", "recovering")
WORK_COMMANDS = ("submit", "start", "retry", "finish")
CONFIRMATION = "仅供本机演练人工确认，生产环境的独立身份审批尚未开放。"
RUN_FIELDS = frozenset("""
    id tenant project kind state title submitted_ms queue_ms data_ready_ms start_ms
    blocked_ms compute_ms tool_ms duration_ms tokens device_ms reason prefix_tokens
    required_tokens complete_shards quality attempts attempt_offset_ms compute_start_ms
""".split())
PREVIEW_MS = 120_000
EVENT_LIMIT = 50
AUDIT_PAGE = 20
# The v1 fixture starts with R001..R100, before the first work checkpoint.
INITIAL_RUNS = 100


class _Rejected(Exception):
    def __init__(self, status: int, code: str, message: str):
        super().__init__(message)
        self.status = status
        self.code = code


def _check(valid: bool) -> None:
    if not valid:
        raise _Rejected(400, "invalid_request", "请核对演练范围、修订号、动作和目标。")


def _now_ms() -> int:
    return time.time_ns() // 1_000_000


def _tick_ms() -> int:
    return time.monotonic_ns() // 1_000_000


def _expired(row: sqlite3.Row, clock: tuple[int, int]) -> bool:
    # Neither a clock rollback nor slow projection can extend the confirmation.
    wall = clock[0] - row["issued_ms"]
    elapsed = clock[1] - row["issued_tick"]
    return min(wall, elapsed) < 0 or max(wall, elapsed) >= PREVIEW_MS


def _fresh(row: sqlite3.Row, clock: tuple[int, int]) -> None:
    if _expired(row, clock):
        raise _Rejected(409, "expired", "演练预览已过期，请刷新并重新预览。")


def _initial() -> dict:
    return {
        "revision": 1, "layout": "dual4", "cancelled": [],
        "nodes": [{"node": n, "state": "ready", "generation": 1} for n in range(1, 9)],
    }


def _state(db: sqlite3.Connection, previous: bool = False) -> dict:
    return _validate_state(journal.load_state(db, previous))


def _validate_state(state: dict) -> dict:
    if (type(state) is not dict or state.keys() - {"revision", "layout", "nodes", "cancelled", "work",
                                                  "view_digest", "initial_view_digest", "rollout", "package"}
            or type(state["revision"]) is not int
            or type(state["nodes"]) is not list or len(state["nodes"]) != LAYOUTS[state["layout"]]
            or type(state["cancelled"]) is not list or type(state.get("work", [])) is not list):
        raise ValueError("inconsistent history")
    for name in ("view_digest", "initial_view_digest"):
        if name in state and (not isinstance(state[name], str) or not re.fullmatch("[a-f0-9]{64}", state[name])):
            raise ValueError("invalid recorded projection")
    if "initial_view_digest" in state and state["revision"] != 2:
        raise ValueError("unexpected initial projection")
    if ("rollout" in state or "package" in state) and "view_digest" not in state:
        raise ValueError("release checkpoint without projection digest")
    release.validate_input(state)
    package.validate(state)
    for index, node in enumerate(state["nodes"], 1):
        if (type(node["node"]) is not int or node["node"] != index
                or type(node["generation"]) is not int or node["generation"] < 1
                or node["state"] not in ("ready", "offline", "drained")):
            raise ValueError("inconsistent node history")
    return state


def _view_digest(view):
    # Persist a commitment to what was observed, including outcomes, costs,
    # group membership and selection. Transport timestamps and private replay
    # inputs are not part of this view. The state is already in the journal.
    facts = {k: v for k, v in view.items() if k not in ("work", "next_work", "change", "command_denied")}
    return hashlib.sha256(journal.canonical(facts).encode()).hexdigest()


def _pending_cleanup(state, members=None):
    # Keep the original group intact until every missing member is reconciled.
    return "、".join(f'N{n["node"]}' for n in state["nodes"]
                    if n["state"] == "offline" and (members is None or n["node"] in members))


def _cleanup_denied(state, missing, pending):
    return state, "pending_cleanup", (
        f"演练节点 {missing} 失联，原组共 {pending} 张 GPU 待核销。"
        "请先在「计算节点」逐一恢复失联节点，确认原组清理完成后再操作。")


def _transition(db, state, before, action, target):
    """Change synthetic inputs only. All placement and capacity come from Rust."""
    candidate = copy.deepcopy(state)
    candidate.pop('view_digest', None)
    candidate.pop('initial_view_digest', None)
    candidate["revision"] += 1
    if candidate.get("rollout", {}).get("phase") == "restored":
        del candidate["rollout"]
    if action in release.ACTIONS:
        _check(release.valid_target(state, target))
        if action != "abort" and (missing := _pending_cleanup(state)):
            return _cleanup_denied(state, missing, before["pending_gpus"])
        return release.transition(state, candidate, before, action, target)
    # Removing nodes always reissues *all* remaining generations. Consequently
    # the current maximum is also the high-water mark across removed nodes.
    generation = max(n["generation"] for n in state["nodes"]) + 1
    if action in ("fail", "recover", "drain"):
        node = next((n for n in candidate["nodes"] if f'N{n["node"]}' == target), None)
        _check(node is not None)
        ready = node["state"] == "ready"
        if (action == "recover" and ready) or (action != "recover" and not ready):
            return state, "node_state", "当前演练节点状态不支持此动作，请先核对节点状态。"
        node.update(state={"fail": "offline", "recover": "ready", "drain": "drained"}[action],
                    generation=generation)
        if adjustment := release.member_change(state, candidate, before, node, action):
            return adjustment
        if action in ("fail", "drain"):
            # A ready member of a drained group has no reservation left to lose.
            group, = (g for g in before["groups"] if node["node"] in g["members"])
            if action == "fail" and group["state"] == "drained":
                return state, "group_drained", (
                    f"演练组 {group['id']} 已排空，设备已归还。请先在「计算节点」恢复完整组，再模拟失联。")
            if action == "drain" and (missing := _pending_cleanup(state, group["members"])):
                return _cleanup_denied(state, missing, group["pending_gpus"])
        reason = {
            "fail": "模拟节点失联，可能失去全部可接单组。",
            "recover": "模拟确认该节点原代清理完成，启用新代次并重新核对原组。仅限演练。",
            "drain": "演练排空后仍有完整组可接单，待核销设备不计入可用余量。",
        }[action]
    elif action == "cancel":
        run = next((r for r in before["runs"] if r["id"] == target), None)
        _check(run is not None)
        if run["state"] == "tool_wait":
            return state, "tool_unsettled", "工具的外部结果未定，演练禁止取消或重试。"
        if run["state"] not in CANCELLABLE:
            return state, "run_state", "当前任务状态不可取消。"
        candidate["cancelled"].append(target)
        reason = "取消演练任务，重置或回滚也会保留此取消记录。"
    elif action in WORK_COMMANDS:
        if action == "submit":
            _check(target in ("token", "agent"))
        else:
            _check(any(r["id"] == target for r in before["runs"]))
        # Rust owns eligibility, quotas and the resulting attempts.
        reason = {
            "submit": "提交一项合成演练任务，仅记录本机模拟结果。",
            "start": "按演练份额启动一次排队任务。",
            "retry": "在演练中重新尝试恢复任务，不执行外部工具。",
            "finish": "记录演练任务的模拟交付，不产生真实推理结果。",
        }[action]
    else:
        _check((action == "layout" and target in LAYOUTS)
               or (action == "reset" and target == "dual4")
               or (action == "rollback" and target == "previous"))
        if missing := _pending_cleanup(state):
            return _cleanup_denied(state, missing, before["pending_gpus"])
        if "rollout" in candidate:
            return state, "rollout_locked", "当前演练发布尚未结束。请先中止候选或完成基线回退。"
        if action == "layout":
            if state["layout"] == target:
                return state, "same_layout", "已经使用此演练布局。"
            source, layout = state, target
            reason = "更换演练布局，已有节点保留当前状态，所有成员启用新代次。"
        elif action == "reset":
            source, layout = _initial(), "dual4"
            reason = "恢复八节点双四机演练初态，使用新代次，保留已取消任务。"
        else:
            if state["revision"] == 1:
                return state, "no_history", "当前还没有可回滚的演练修订。"
            source = _state(db, previous=True)
            layout = source["layout"]
            reason = "按新修订和新代次恢复上一版演练布局与节点状态，保留已取消任务。"
        states = {n["node"]: n["state"] for n in source["nodes"]}
        candidate["layout"] = layout
        candidate["nodes"] = [
            {"node": n, "state": states.get(n, "ready"), "generation": generation}
            for n in range(1, LAYOUTS[layout] + 1)
        ]
    return candidate, "allowed", reason


def _affected(before, after):
    old = {r["id"]: r for r in before["runs"]}
    new = {r["id"]: r for r in after["runs"]}
    groups = {g["id"]: g for g in before["groups"]}
    # One task consuming a free slot does not move other tasks on that group.
    binding = ("cell", "members", "generation", "state", "ready")
    changed = {g["id"] for g in after["groups"]
               if any(groups.get(g["id"], {}).get(k) != g.get(k) for k in binding)}
    affected = new.keys() - old.keys()
    for name, left in old.items():
        if left["state"] not in CANCELLABLE:
            continue
        right = new.get(name)
        if right is None or any(left.get(k) != right.get(k)
                                for k in ("state", "group", "attempts", "reason")):
            affected.add(name)
        elif left["group"] in changed:
            affected.add(name)
    return sorted(affected)


def _visible_runs(scope, runs):
    # Require both the tenant and its project to match. Never copy arbitrary
    # nested payloads (including on an otherwise public field) into this view.
    tenant = PROJECTS.get(scope, scope)
    return [
        {k: v for k, v in run.items()
         if k in RUN_FIELDS and (v is None or type(v) in (int, str, bool, float))}
        for run in runs
        if run["tenant"] == tenant and PROJECTS.get(run["project"]) == tenant
        and (scope == tenant or run["project"] == scope)
    ]


class FactoryLab:
    def __init__(self, db_path: Path, projector: Callable[[dict], dict], *, existing_only=False):
        self._projector = projector
        self._clock_lock = Lock()
        self._observed_ms = 0
        self._journal = journal.Journal(db_path, _initial(), existing_only=existing_only)

    def _clock(self):
        # Remember forward corrections without rounding elapsed time into
        # future issuance dates. The monotonic deadline is checked separately.
        with self._clock_lock:
            self._observed_ms = max(self._observed_ms, _now_ms())
            return self._observed_ms, _tick_ms()

    def handle(self, method: str, path: str, body: dict) -> tuple[int, dict]:
        try:
            result = self._dispatch(method, path, body)
            return 200, {**result, "ok": True, "synthetic": True, "source": SOURCE,
                         "execution_allowed": False, "resource_lease": False}
        except _Rejected as exc:
            return exc.status, {"ok": False, "error": exc.code, "message": str(exc)}
        except (sqlite3.Error, ValueError, TypeError, KeyError, OSError):
            return 503, {"ok": False, "error": "store_unavailable",
                         "message": "本机演练记录暂不可用。已提交的操作请用原幂等键核对回执。"}

    def _dispatch(self, method, path, body):
        _check(isinstance(path, str) and len(path) <= 512)
        route, separator, query = path.partition("?")
        if method == "GET":
            _check(not body)
            try:
                pairs = parse_qsl(query, keep_blank_values=True, strict_parsing=True, max_num_fields=3)
            except ValueError:
                raise _Rejected(400, "invalid_request", "演练查询参数无效。") from None
            params = dict(pairs)
            _check(len(params) == len(pairs))
        elif method == "POST":
            _check(not separator and type(body) is dict)
            params = body
        else:
            raise _Rejected(405, "method", "演练接口不支持此方法。")
        scope = params.get("scope")
        _check(scope in SCOPES)
        if method == "GET" and route == "/api/lab/snapshot":
            _check(params.keys() == {"scope"})
            return self._snapshot(scope)
        if scope != "platform":
            raise _Rejected(403, "read_only", "租户和项目仅可查看自己的演练任务。")
        if method == "GET" and route == "/api/lab/history":
            _check(params.keys() == {"scope", "revision"})
            _check(re.fullmatch(r"[1-9][0-9]{0,18}", params["revision"]))
            return self._audit(revision=int(params["revision"]))
        if method == "GET" and route == "/api/lab/events":
            _check(params.keys() <= {"scope", "run", "before"})
            if "run" in params:
                _check(re.fullmatch(r"R[0-9]{3}", params["run"]))
            if "before" in params:
                _check(re.fullmatch(r"[1-9][0-9]{0,18}", params["before"]))
            return self._audit(run=params.get("run"),
                               before=int(params["before"]) if "before" in params else None)
        if method == "GET" and route == "/api/lab/proposals":
            _check(params.keys() == {"scope"})
            return self._proposals()
        # A second tab may have confirmed this same preview with its own key.
        # Only the platform view may recover that verified receipt.
        if method == "GET" and route == "/api/lab/receipt" and "preview_id" in params:
            _check(params.keys() == {"scope", "preview_id"})
            pid = params["preview_id"]
            _check(isinstance(pid, str) and re.fullmatch(r"[a-f0-9]{32}", pid))
            with self._journal.transaction() as db:
                event = journal.by_preview(db, pid)
            if event is None:
                raise _Rejected(404, "receipt_unknown", "暂未查到本预览的回执。")
            return {"scope": "platform", "receipt": event, "revision": event["revision"], "replayed": True}
        if method == "POST" and route == "/api/lab/dismiss":
            _check(params.keys() == {"scope", "preview_id"})
            pid = params["preview_id"]
            _check(isinstance(pid, str) and re.fullmatch(r"[a-f0-9]{32}", pid))
            return self._dismiss(pid)
        if method == "POST" and route == "/api/lab/preview":
            _check(params.keys() == {"scope", "revision", "action", "target"})
            _check(type(params["revision"]) is int and params["revision"] > 0)
            _check(all(isinstance(params[k], str) and 0 < len(params[k]) <= 64
                       for k in ("action", "target")))
            return self._preview(params["revision"], params["action"], params["target"])
        if (method, route) in (("POST", "/api/lab/apply"), ("GET", "/api/lab/receipt")):
            apply = method == "POST"
            fields = {"scope", "idempotency_key"}
            if apply:
                fields.add("preview_id")
            _check(params.keys() == fields)
            key, pid = params["idempotency_key"], params.get("preview_id")
            _check(isinstance(key, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", key))
            if apply:
                _check(isinstance(pid, str) and re.fullmatch(r"[a-f0-9]{32}", pid))
            return self._receipt(key, pid)
        raise _Rejected(404, "not_found", "没有此演练接口。")

    def _project(self, state, previous=None, preparing=False, delivery=None):
        try:
            inputs = copy.deepcopy(state)
            pinned_view = inputs.pop("view_digest", None)
            inputs.pop("initial_view_digest", None)
            record = inputs.pop("package", None)
            if delivery is not None:
                inputs["delivery"] = delivery
            view = self._projector(inputs)
            if (("verified_delivery" in view) != (delivery is not None)
                    or view.pop("verified_delivery", True) is not True or "package" in view):
                raise ValueError("unexpected package proof")
            if record is not None:
                package.check_projection(view)
                package.validate(state)
                view["package"] = record
            if (view.get("source", SOURCE) != SOURCE
                    or ("next_work" in view and type(view["next_work"]) is not list)
                    or (view.get("command_denied") and not isinstance(view["command_denied"], str))):
                raise ValueError
            if "rollout" in state or state.get("change", {}).get("action") in release.ACTIONS:
                if view.get("source") != SOURCE or "next_work" not in view:
                    raise ValueError("incomplete release projection")
            if (type(view["revision"]) is not int or view["revision"] != state["revision"]
                    or view["layout"] != state["layout"] or len(view["nodes"]) != len(state["nodes"])
                    or any(type(view[k]) is not int or view[k] < 0
                           for k in ("online_gpus", "ready_groups", "pending_gpus"))):
                raise ValueError
            for node, expected in zip(view["nodes"], state["nodes"]):
                if any(type(node[k]) is not type(v) or node[k] != v for k, v in expected.items()):
                    raise ValueError
            groups, runs = view["groups"], view["runs"]
            if (type(groups) is not list or not groups or type(runs) is not list
                    or len({g["id"] for g in groups}) != len(groups)
                    or sum(g["ready"] is True for g in groups) != view["ready_groups"]):
                raise ValueError
            by_id = {r["id"]: r for r in runs}
            if (len(by_id) != len(runs)
                    or any(by_id[k]["state"] != "cancelled" for k in state["cancelled"])
                    or any(not isinstance(r["id"], str) or PROJECTS[r["project"]] != r["tenant"]
                           or r["state"] not in (*CANCELLABLE, "tool_wait", "completed", "cancelled")
                           or type(r.get("attempts", 0)) is not int or not isinstance(r["group"], str)
                           for r in runs)):
                raise ValueError
            release.verify(state, view, previous, preparing)
            journal.canonical(view)
            if pinned_view is not None and pinned_view != _view_digest(view):
                raise ValueError("projection differs from recorded facts")
            return view
        except Exception as exc:
            raise _Rejected(503, "projection_unavailable", "演练投影缺失或与当前修订不符，请稍后刷新。") from exc

    def _snapshot(self, scope):
        with self._journal.transaction() as db:
            state = _state(db)
            events = journal.events(db, state["revision"], EVENT_LIMIT) if scope == "platform" else []
            intact = (package.intact(db, state["package"])
                      if scope == "platform" and "package" in state else None)
        result = self._publish(scope, self._project(state), events)
        if intact is not None:
            # A live check is distinct from what was recorded at a historical revision.
            result["package"]["intact"] = intact
        return result

    def _publish(self, scope, view, events):
        if scope != "platform":
            view = {"revision": view["revision"], "runs": _visible_runs(scope, view["runs"])}
        else:
            view = {k: v for k, v in view.items() if k not in ("work", "next_work", "change", "command_denied")}
        return {**view, "scope": scope, "events": events, "projected_at_ms": self._clock()[0]}

    def _audit(self, *, revision=None, run=None, before=None):
        # Capture the checkpoint, head and receipts in one SQLite read snapshot.
        # Replay only the captured inputs, never a stored action or today's work.
        with self._journal.transaction() as db:
            latest, state, anchor, events, initial_digest = journal.audit(
                db, _initial(), revision=revision, run=run, before=before,
                limit=EVENT_LIMIT if revision is not None else AUDIT_PAGE + 1)
        if state is None:
            raise _Rejected(404, "revision_unknown", "没有此版本的演练记录。")
        _validate_state(state)
        if anchor and anchor["after_layout"] != state["layout"]:
            raise ValueError("receipt does not match checkpoint")
        if revision is not None:
            if revision == 1 and initial_digest is not None:
                state = {**state, "view_digest": initial_digest}
            if latest > 1 and "view_digest" not in state:
                raise _Rejected(409, "projection_unpinned", "旧修订未记录投影摘要，仍可按原命令查询回执。")
            view = self._project(state)
            if anchor and (anchor["after_groups"] != view["ready_groups"]
                           or anchor["pending_gpus"] != view["pending_gpus"]):
                raise ValueError("receipt does not match projection")
            return {**self._publish("platform", view, events),
                    "historical": True, "latest_revision": latest}
        # Receipts stay readable even when the projection executable is offline.
        if (run is not None and not 1 <= int(run[1:]) <= INITIAL_RUNS
                and not any(w["id"] == run for w in state.get("work", ()))):
            raise _Rejected(404, "run_unknown", "没有此任务的演练记录。")
        cursor = events[AUDIT_PAGE - 1]["revision"] if len(events) > AUDIT_PAGE else None
        return {"scope": "platform", "latest_revision": latest, "next_before": cursor,
                "events": events[:AUDIT_PAGE]}

    def _package_change(self, db, state, before, action, target):
        _check(target == package.TARGET)
        update = package.propose(db, state, action, self._projector)
        rollout = state.get("rollout", {})
        reason = update.reason
        change = None
        if action == "pkg_revoke" and rollout.get("phase") not in (None, "restored", "interrupted"):
            group = rollout["group"]
            if rollout["phase"] == "active":
                first = next(g for g in before["groups"] if g["id"] == group)["members"][0]
                change = {"action": "drain", "target": f"N{first}"}
                reason += f"将排空 {group} 并中断本次发布，须明确回退基线。"
            else:
                change = {"action": "abort", "target": group}
                reason += f"将中止 {group} 的候选，保持排空。"
            candidate, code, detail = _transition(db, state, before, **change)
            if code != "allowed":
                raise package.Denied(code, detail)
        else:
            candidate = copy.deepcopy(state)
            candidate["revision"] += 1
            candidate.pop("view_digest", None)
            candidate.pop("initial_view_digest", None)
            if rollout.get("phase") == "restored":
                del candidate["rollout"]
        candidate["package"] = update.record
        return candidate, "allowed", reason, change, update

    def _plan(self, db, revision, action, target):
        state = _state(db)
        if state["revision"] != revision:
            raise _Rejected(409, "stale_revision", "演练版本已变化，请刷新并重新预览。")
        before = self._project(state, preparing=action in release.ACTIONS)
        update = delivery = None
        change = {"action": action, "target": target}
        try:
            if action in package.ACTIONS:
                candidate, code, reason, change, update = self._package_change(
                    db, state, before, action, target)
            else:
                candidate, code, reason = _transition(db, state, before, action, target)
                if (candidate is not state and "package" in state
                        and candidate.get("rollout", {}).get("phase") in package.USES):
                    delivery = package.delivery(db, state)
        except package.Denied as exc:
            candidate, code, reason = state, exc.code, str(exc)
        after = before
        if candidate is not state:
            # The initial attempts live only in the first projection. Pass them
            # forward too, but never persist a command that could be run twice.
            if "next_work" in before:
                candidate["work"] = before["next_work"]
            if change is not None:
                candidate["change"] = change
            after = self._project(candidate, previous=before, delivery=delivery)
            candidate.pop("change", None)
            candidate["view_digest"] = _view_digest(after)
            if revision == 1:
                # Never rewrite the initial checkpoint. Pin it in its first
                # successor in the same transaction as the first receipt.
                candidate["initial_view_digest"] = _view_digest(before)
            if "next_work" in after:
                candidate["work"] = after["next_work"]
            if after.get("command_denied"):
                code, reason = "work_denied", after["command_denied"]
            elif "next_work" not in after and (action in WORK_COMMANDS or "work" in candidate):
                code, reason = "work_denied", "缺少可核对的演练任务记录，无法确认此动作。"
        if action == "drain" and code == "allowed" and after["ready_groups"] == 0:
            code = "last_group"
            reason = "排空后将没有完整组可接单，请先恢复另一组再演练。"
        if code == "allowed" and before["ready_groups"] > 0 and not after["ready_groups"]:
            reason += "确认后所有副本将暂停接单。请在计算节点中核对失联与排空成员，恢复完整副本。"
        affected = _affected(before, after)
        plan = {
            "action": action, "target": target, "revision": revision,
            "allowed": code == "allowed", "code": code, "reason": reason, "confirmation": CONFIRMATION,
            "before_layout": state["layout"], "after_layout": candidate["layout"],
            "before_groups": before["ready_groups"], "after_groups": after["ready_groups"],
            "pending_gpus": after["pending_gpus"], "affected_runs": len(affected),
            "affected_run_ids": affected,
        }
        binding = hashlib.sha256(journal.canonical([state, candidate, before, after, plan]).encode()).hexdigest()
        return candidate, plan, binding, update

    def _preview(self, revision, action, target):
        with self._journal.transaction(write=True) as db:
            _, plan, binding, _ = self._plan(db, revision, action, target)
            pid = secrets.token_hex(16)
            issued, tick = self._clock()
            preview = {**plan, "id": pid, "issued_at_ms": issued, "expires_at_ms": issued + PREVIEW_MS}
            db.execute("INSERT INTO lab_previews VALUES(?,?,?,?,?,?,?,?,NULL)",
                       (pid, revision, action, target, issued, tick, binding, journal.canonical(preview)))
            # Bound unconfirmed previews independently of durable receipts.
            db.execute("DELETE FROM lab_previews WHERE rowid IN (SELECT rowid FROM lab_previews "
                       "ORDER BY rowid DESC LIMIT -1 OFFSET 256)")
        return {"preview": preview}

    def _proposals(self):
        with self._journal.transaction() as db:
            state = _state(db)
            revision = state["revision"]
            pending = _pending_cleanup(state)
            # A successful confirmation always advances the revision. No
            # preview on the current revision could have been consumed.
            rows = db.execute("SELECT * FROM lab_previews WHERE revision=? AND dismissed_ms IS NULL "
                              "ORDER BY rowid DESC", (revision,))
            proposals = []
            clock = self._clock()
            for row in rows:
                if not _expired(row, clock):
                    proposal = json.loads(row["preview"])
                    # Older builds could offer a layout change during cleanup.
                    if pending and row["action"] in ("layout", "reset", "rollback") and proposal["allowed"]:
                        continue
                    proposals.append(proposal)
                    if len(proposals) == 20:
                        break
        return {"revision": revision, "proposals": proposals, "confirmation": CONFIRMATION}

    def _dismiss(self, pid):
        # Serialize with confirmation. A receipt miss can precede the commit,
        # so only this check under the write lock establishes non-application.
        with self._journal.transaction(write=True) as db:
            revision = _state(db)["revision"]
            row = self._unapplied(db, pid)
            if row is not None and row["dismissed_ms"] is None:
                db.execute("UPDATE lab_previews SET dismissed_ms=? WHERE id=?", (self._clock()[0], pid))
        # Even a preview pruned from the bounded list cannot be applied.
        return {"dismissed": True, "preview_id": pid, "revision": revision, "absent": row is None}

    def _receipt(self, key, pid):
        with self._journal.transaction(write=pid is not None) as db:
            event = journal.receipt(db, key)
            replayed = event is not None
            if replayed:
                if pid is not None and event["preview_id"] != pid:
                    raise _Rejected(409, "key_conflict", "此幂等键已用于其他演练，请核对原回执。")
            elif pid is None:
                raise _Rejected(404, "receipt_unknown", "暂未查到演练回执，请保留原预览和幂等键继续核对。")
            else:
                event = self._apply(db, key, pid)
        return {"scope": "platform", "receipt": event, "revision": event["revision"], "replayed": replayed}

    @staticmethod
    def _unapplied(db, pid):
        if db.execute("SELECT 1 FROM lab_history WHERE preview_id=?", (pid,)).fetchone():
            raise _Rejected(409, "already_applied", "此预览已生效，请用原幂等键核对演练回执。")
        return db.execute("SELECT * FROM lab_previews WHERE id=?", (pid,)).fetchone()

    def _apply(self, db, key, pid):
        row = self._unapplied(db, pid)
        if row is None:
            raise _Rejected(409, "preview_missing", "未找到演练预览，请重新预览。")
        if row["dismissed_ms"] is not None:
            raise _Rejected(409, "preview_dismissed", "此演练提议已撤回，请重新预览。")
        _fresh(row, self._clock())
        candidate, plan, binding, update = self._plan(db, row["revision"], row["action"], row["target"])
        if plan["code"] in ("pending_cleanup", "group_drained"):
            # The same revision may have an unexpired offer from a previous build.
            raise _Rejected(409, plan["code"], plan["reason"])
        expected = {**plan, "id": pid, "issued_at_ms": row["issued_ms"],
                    "expires_at_ms": row["issued_ms"] + PREVIEW_MS}
        if binding != row["binding"] or journal.canonical(expected) != row["preview"]:
            raise _Rejected(409, "projection_changed", "演练事实已变化，请刷新并重新预览。")
        if not plan["allowed"]:
            raise _Rejected(409, plan["code"], plan["reason"])
        clock = self._clock()
        _fresh(row, clock)
        event = {
            **plan, "before_revision": row["revision"], "revision": candidate["revision"],
            "preview_id": pid, "idempotency_key": key, "at_ms": clock[0], "synthetic": True,
        }
        if update is not None:
            package.persist(db, update)
        journal.append(db, candidate, event, row)
        return event
