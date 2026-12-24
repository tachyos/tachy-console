"""Local lab contract tests. Each test uses a private, disposable SQLite file."""
from __future__ import annotations

import json
import sqlite3
import sys
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Event
from unittest.mock import patch

if __package__:
    from . import factory_lab as lab
else:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import factory_lab as lab


def fixture(state):
    """Small deterministic stand-in for the host's Rust-backed callback."""
    nodes, layout = state["nodes"], state["layout"]
    width = 8 if layout == "single8" else 4
    groups = []
    for i in range(0, len(nodes), width):
        members = nodes[i:i + width]
        ready = sum(n["state"] == "ready" for n in members)
        lost = any(n["state"] == "offline" for n in members)
        groups.append({
            "id": f"G{len(groups) + 1}", "cell": "C2" if i >= 8 or (layout == "split4" and i) else "C1",
            "members": [n["node"] for n in members], "ready_members": ready,
            "ready": ready == width, "generation": max(n["generation"] for n in members),
            "state": "ready" if ready == width else "fenced" if lost else "drained",
            "pending_gpus": 8 * width if lost else 0,
        })
    samples = [
        ("alpha-one", "running"), ("alpha-two", "queued"), ("beta-one", "completed"),
        ("beta-one", "tool_wait"), ("alpha-one", "blocked"), ("beta-one", "recovering"),
    ]
    runs = []
    for index, (project, status) in enumerate(samples, 1):
        name = f"R{index:03}"
        if name in state["cancelled"]:
            status = "cancelled"
        elif status == "running" and not groups[0]["ready"]:
            status = "blocked"
        runs.append({
            "id": name, "project": project, "tenant": lab.PROJECTS[project], "state": status,
            "kind": "agent" if index % 2 == 0 else "token", "title": name,
            "group": "G1" if status == "running" else "", "original_group": "G1",
            "start_ms": None, "attempts": 1, "internal": {"label": "platform-only"},
        })
    return {
        "revision": state["revision"], "layout": layout, "nodes": nodes, "groups": groups,
        "ready_groups": sum(g["ready"] for g in groups), "runs": runs,
        "online_gpus": 8 * sum(n["state"] != "offline" for n in nodes),
        "pending_gpus": sum(g["pending_gpus"] for g in groups),
    }


def work_fixture(state):
    """A persisted attempt and one submission, with explicit projector denials."""
    view = fixture(state)
    initial = {"id": "R006", "state": "recovering", "attempts": 2}
    work = state.get("work", [initial])
    if "change" in state:
        if "work" not in state:
            raise ValueError("missing initial attempts")
        command = state["change"]
        action, target = command["action"], command["target"]
        if action == "submit" and len(work) == 1:
            work.append({"id": "R007", "state": "queued", "attempts": 0, "kind": target})
        elif action == "retry" and target == "R006" and work[0]["state"] == "recovering":
            work[0].update(state="running", attempts=3)
        elif action == "start" and target == "R007" and work[-1]["state"] == "queued":
            work[-1].update(state="running", attempts=1)
        elif action == "finish" and target == "R007" and work[-1]["state"] == "running":
            work[-1].update(state="completed", attempts=1)
        elif action in lab.WORK_COMMANDS:
            view["command_denied"] = "演练投影拒绝此任务变更。"
    if len(work) > 1:
        view["runs"].append({**view["runs"][0], "title": "R007"})
    view["groups"][0].update(slot_limit=2, free_slots=0 if work[-1]["state"] == "running" else 1)
    for run, update in zip(view["runs"][5:], work):
        if update["id"] in state["cancelled"]:
            update["state"] = "cancelled"
        run.update(update)
    return {**view, "next_work": work}


class FactoryLabTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "private" / "lab.sqlite"
        self.lab = lab.FactoryLab(self.path, fixture)

    def request(self, method, route, body=None, status=200):
        actual, result = self.lab.handle(method, "/api/lab/" + route, body or {})
        self.assertEqual(actual, status, result)
        self.assertEqual(result["ok"], status == 200)
        if status == 200:
            self.assertTrue(result["synthetic"])
            self.assertEqual(result["source"], "tachy.factory.lab.v1")
            self.assertFalse(result["execution_allowed"])
            self.assertFalse(result["resource_lease"])
        else:
            self.assertEqual(set(result), {"ok", "error", "message"})
        return result

    def snapshot(self, scope="platform"):
        return self.request("GET", f"snapshot?scope={scope}")

    def preview(self, action, target, revision=None, status=200):
        if revision is None:
            revision = self.snapshot()["revision"]
        result = self.request("POST", "preview", {
            "scope": "platform", "revision": revision, "action": action, "target": target,
        }, status)
        return result.get("preview", result)

    def apply(self, preview, key, status=200):
        return self.request("POST", "apply", {
            "scope": "platform", "preview_id": preview["id"], "idempotency_key": key,
        }, status)

    def change(self, action, target):
        p = self.preview(action, target)
        self.assertTrue(p["allowed"], p)
        result = self.apply(p, f'lab-{p["revision"]}')
        self.assertEqual(result["revision"], p["revision"] + 1)
        return self.snapshot()

    def test_fencing_drain_and_intentional_loss_of_last_group(self):
        start = self.snapshot()
        self.assertEqual((start["revision"], start["ready_groups"], start["events"]), (1, 2, []))
        p = self.preview("drain", "N1")
        self.assertEqual((p["before_groups"], p["after_groups"], p["pending_gpus"]), (2, 1, 0))
        self.assertEqual(p["affected_run_ids"], ["R001"])
        self.assertEqual(self.snapshot()["revision"], 1)
        self.apply(p, "drain-1")
        denied = self.preview("drain", "N5")
        self.assertFalse(denied["allowed"])
        self.assertEqual(denied["after_groups"], 0)
        self.assertEqual(self.apply(denied, "drain-2", 409)["error"], "last_group")
        lost = self.change("fail", "N5")
        self.assertEqual((lost["ready_groups"], lost["pending_gpus"]), (0, 32))
        self.assertEqual(self.change("recover", "N1")["ready_groups"], 1)
        self.assertEqual(self.change("recover", "N5")["ready_groups"], 2)
        self.assertFalse(self.preview("recover", "N5")["allowed"])
        self.assertEqual(self.change("layout", "single8")["ready_groups"], 1)
        self.assertFalse(self.preview("drain", "N1")["allowed"])
        failed = self.change("fail", "N1")
        self.assertEqual((failed["ready_groups"], failed["online_gpus"]), (0, 56))

    def test_new_generations_survive_shrink_rollback_and_restart(self):
        self.assertFalse(self.preview("rollback", "previous")["allowed"])
        self.assertEqual(self.change("layout", "fleet16")["ready_groups"], 4)
        old = self.change("drain", "N16")
        self.assertEqual(old["pending_gpus"], 0)
        high = old["nodes"][-1]["generation"]
        reduced = self.change("layout", "split4")
        self.assertEqual({g["cell"] for g in reduced["groups"]}, {"C1", "C2"})
        self.assertEqual({n["generation"] for n in reduced["nodes"]}, {high + 1})
        self.lab = lab.FactoryLab(self.path, fixture)
        restored = self.change("rollback", "previous")
        self.assertEqual((restored["layout"], restored["nodes"][-1]["state"]), ("fleet16", "drained"))
        self.assertEqual({n["generation"] for n in restored["nodes"]}, {high + 2})
        self.assertEqual(self.change("recover", "N16")["nodes"][-1]["generation"], high + 3)
        reset = self.change("reset", "dual4")
        self.assertEqual({n["generation"] for n in reset["nodes"]}, {high + 4})

    def test_change_of_layout_preserves_node_state_and_ignores_finished_work(self):
        def projected(state):
            view = fixture(state)
            for r in view["runs"][2:4]:
                r.update(group="G1", reason=f'revision {state["revision"]}')
            return view

        self.lab = lab.FactoryLab(self.path, projected)
        self.change("fail", "N1")
        self.change("recover", "N1")
        self.change("drain", "N1")
        self.change("fail", "N6")
        self.assertEqual(self.preview("layout", "fleet16")["code"], "pending_cleanup")
        self.assertEqual(self.snapshot()["nodes"][5]["state"], "offline")
        self.change("recover", "N6")
        changed = self.change("layout", "fleet16")
        self.assertEqual(changed["nodes"][0]["state"], "drained")
        self.assertEqual(changed["nodes"][5]["state"], "ready")
        self.assertEqual(changed["nodes"][8]["state"], "ready")
        for event in changed["events"]:
            self.assertFalse({"R003", "R004"} & set(event["affected_run_ids"]))

    def assert_pending_cleanup(self, action, target, nodes, pending):
        before = self.snapshot()
        p = self.preview(action, target, before["revision"])
        self.assertEqual((p["code"], p["allowed"]), ("pending_cleanup", False))
        self.assertEqual((p["before_layout"], p["after_layout"]), (before["layout"],) * 2)
        self.assertEqual((p["before_groups"], p["after_groups"]), (before["ready_groups"],) * 2)
        self.assertEqual((p["pending_gpus"], p["affected_run_ids"]), (pending, []))
        for part in [*nodes, str(pending), "计算节点", "恢复"]:
            self.assertIn(part, p["reason"])
        rejected = self.apply(p, "pending-blocked", 409)
        self.assertEqual((rejected["error"], rejected["message"]), (p["code"], p["reason"]))
        self.request("GET", "receipt?scope=platform&idempotency_key=pending-blocked", status=404)
        after = self.snapshot()
        for key in ("revision", "nodes", "groups", "events", "runs", "pending_gpus"):
            self.assertEqual(before[key], after[key])
        return p

    def test_pending_cleanup_cannot_split_an_eight_node_group_or_reset(self):
        self.change("layout", "single8")
        stale = self.preview("layout", "dual4")
        failed = self.change("fail", "N1")
        self.assertEqual((failed["ready_groups"], failed["pending_gpus"]), (0, 64))
        self.assertEqual(self.apply(stale, "late", 409)["error"], "stale_revision")
        for action, target in (("layout", "dual4"), ("layout", "single8"), ("layout", "split4"),
                               ("reset", "dual4"), ("rollback", "previous")):
            with self.subTest(action=action, target=target):
                self.assert_pending_cleanup(action, target, ["N1"], 64)
        for action, target in (("layout", "invalid"), ("reset", "single8"),
                               ("rollback", "dual4"), ("other", "previous")):
            self.assertEqual(self.preview(action, target, status=400)["error"], "invalid_request")
        recovery = self.preview("recover", "N1")
        for word in ("模拟", "清理", "新代次"):
            self.assertIn(word, recovery["reason"])
        self.apply(recovery, "recover-first")
        current = self.snapshot()
        self.assertEqual((current["ready_groups"], current["pending_gpus"]), (1, 0))
        self.assertGreater(current["nodes"][0]["generation"], failed["nodes"][0]["generation"])
        self.assertEqual(self.change("layout", "dual4")["ready_groups"], 2)

    def test_pending_cleanup_survives_partial_recovery_across_cells_and_shrink(self):
        self.change("layout", "fleet16")
        self.change("fail", "N9")
        self.lab = lab.FactoryLab(self.path, fixture)
        self.assert_pending_cleanup("layout", "dual4", ["N9"], 32)
        self.change("fail", "N10")
        self.assert_pending_cleanup("reset", "dual4", ["N9", "N10"], 32)
        self.change("fail", "N2")
        self.assert_pending_cleanup("layout", "split4", ["N2", "N9", "N10"], 64)
        self.change("recover", "N9")
        p = self.assert_pending_cleanup("rollback", "previous", ["N2", "N10"], 64)
        self.assertNotIn("N9", p["reason"])
        self.change("recover", "N2")
        self.assert_pending_cleanup("layout", "dual4", ["N10"], 32)
        recovered = self.change("recover", "N10")
        self.assertEqual((recovered["ready_groups"], recovered["pending_gpus"]), (4, 0))
        high = recovered["nodes"][9]["generation"]
        self.assertEqual(self.change("layout", "dual4")["ready_groups"], 2)
        expanded = self.change("layout", "fleet16")
        self.assertEqual({n["generation"] for n in expanded["nodes"]}, {high + 2})

    def test_drained_group_cannot_recreate_pending_devices_before_full_recovery(self):
        self.change("layout", "split4")
        drained = self.change("drain", "N1")
        self.assertEqual((drained["groups"][0]["state"], drained["pending_gpus"]), ("drained", 0))
        self.lab = lab.FactoryLab(self.path, fixture)
        p = self.preview("fail", "N2")
        self.assertEqual((p["allowed"], p["code"], p["pending_gpus"]), (False, "group_drained", 0))
        for word in ("G1", "排空", "恢复"):
            self.assertIn(word, p["reason"])
        self.assertEqual(self.apply(p, "cannot-refence", 409)["error"], "group_drained")
        self.assertEqual(self.snapshot()["events"], drained["events"])
        # A different Cell still has a reservation and can genuinely lose its members.
        other = self.change("fail", "N5")
        self.assertEqual([g["pending_gpus"] for g in other["groups"]], [0, 32])
        self.assertEqual(self.preview("fail", "N2")["code"], "group_drained")
        self.change("recover", "N1")
        failed = self.change("fail", "N2")
        self.assertEqual([g["pending_gpus"] for g in failed["groups"]], [32, 32])

    def test_drain_cannot_claim_cleanup_for_a_group_with_missing_members(self):
        self.change("layout", "fleet16")
        self.change("fail", "N1")
        failed = self.change("fail", "N2")
        self.assertEqual((failed["ready_groups"], failed["pending_gpus"]), (3, 32))
        self.assert_pending_cleanup("drain", "N3", ["N1", "N2"], 32)
        self.change("recover", "N1")
        self.assert_pending_cleanup("drain", "N3", ["N2"], 32)
        other = self.change("drain", "N5")
        self.assertEqual((other["ready_groups"], other["pending_gpus"]), (2, 32))
        self.assertEqual(other["groups"][1]["state"], "drained")
        self.change("recover", "N2")
        drained = self.change("drain", "N3")
        self.assertEqual((drained["groups"][0]["state"], drained["pending_gpus"]), ("drained", 0))

    def test_pending_cleanup_does_not_freeze_other_cell_tasks(self):
        self.lab = lab.FactoryLab(self.path, work_fixture)
        self.change("layout", "split4")
        self.change("fail", "N5")
        for action, target in (("submit", "token"), ("start", "R007"), ("finish", "R007"),
                               ("retry", "R006"), ("cancel", "R006")):
            current = self.change(action, target)
            self.assertEqual((current["ready_groups"], current["pending_gpus"]), (1, 32))
        self.assert_pending_cleanup("layout", "dual4", ["N5"], 32)
        self.change("recover", "N5")
        reset = self.change("reset", "dual4")
        self.assertEqual([run["state"] for run in reset["runs"][5:]], ["cancelled", "completed"])

    def test_pending_cleanup_revokes_old_same_revision_previews_after_restart(self):
        self.change("layout", "fleet16")
        failed = self.change("fail", "N9")
        # Recreate the prior policy's valid, unexpired offers in the same journal format.
        with patch.object(lab, "_pending_cleanup", return_value=""):
            old = [self.preview(a, t) for a, t in (("layout", "dual4"), ("reset", "dual4"),
                                                    ("rollback", "previous"))]
        self.assertTrue(all(p["allowed"] for p in old))
        self.lab = lab.FactoryLab(self.path, fixture)
        recover = self.preview("recover", "N9")
        self.assertEqual(self.request("GET", "proposals?scope=platform")["proposals"], [recover])
        for p in old:
            rejected = self.apply(p, "old-offer", 409)
            self.assertEqual(rejected["error"], "pending_cleanup")
            self.assertIn("N9", rejected["message"])
        self.assertEqual(self.snapshot()["events"], failed["events"])
        before = self.request("GET", "history?scope=platform&revision=3")
        self.assertEqual((before["layout"], before["pending_gpus"]), ("fleet16", 32))
        replayed = self.request("GET", "receipt?scope=platform&idempotency_key=lab-2")
        self.assertEqual(replayed["receipt"], failed["events"][0])

    def test_terminal_and_external_work_never_revive(self):
        for name in ("R001", "R002", "R005", "R006"):
            self.change("cancel", name)
        for name in ("R001", "R003", "R004"):
            p = self.preview("cancel", name)
            self.assertFalse(p["allowed"])
            self.assertEqual(self.apply(p, "denied", 409)["error"], p["code"])
        self.assertEqual(p["code"], "tool_unsettled")
        for action, target in (("rollback", "previous"), ("layout", "single8"), ("reset", "dual4")):
            runs = self.change(action, target)["runs"]
            self.assertEqual([r["state"] for r in runs], [
                "cancelled", "cancelled", "completed", "tool_wait", "cancelled", "cancelled",
            ])

    def test_immutable_receipt_replay_and_stale_confirmations(self):
        first, other = self.preview("fail", "N5"), self.preview("drain", "N1")
        self.lab = lab.FactoryLab(self.path, fixture)
        original = self.apply(first, "key.1")
        self.assertFalse(original["replayed"])
        self.assertEqual(self.apply(other, "key.1", 409)["error"], "key_conflict")
        self.assertEqual(self.apply(first, "key.2", 409)["error"], "already_applied")
        self.assertEqual(self.apply(other, "key.3", 409)["error"], "stale_revision")
        self.assertEqual(self.preview("drain", "N1", 1, 409)["error"], "stale_revision")
        current = self.change("recover", "N5")
        self.assertEqual([e["revision"] for e in current["events"]], [3, 2])
        self.assertEqual(current["events"][-1], original["receipt"])
        self.lab = lab.FactoryLab(self.path, fixture)
        with patch.object(lab, "_now_ms", return_value=first["expires_at_ms"] + 1):
            replayed = self.apply(first, "key.1")
            self.assertEqual(replayed, {**original, "replayed": True})
            self.assertEqual(self.request("GET", "receipt?scope=platform&idempotency_key=key.1"), replayed)
        self.assertEqual(self.snapshot()["revision"], 3)

    def test_tenant_and_project_views_never_include_topology_or_events(self):
        self.change("fail", "N1")
        for scope, ids in (
            ("alpha", ["R001", "R002", "R005"]), ("beta", ["R003", "R004", "R006"]),
            ("alpha-one", ["R001", "R005"]), ("alpha-two", ["R002"]),
        ):
            view = self.snapshot(scope)
            self.assertEqual(view["events"], [])
            self.assertFalse({"nodes", "groups", "layout", "online_gpus", "pending_gpus", "ready_groups"} & view.keys())
            self.assertNotIn("platform-only", json.dumps(view))
            self.assertEqual([r["id"] for r in view["runs"]], ids)
            for run in view["runs"]:
                self.assertTrue(run.keys() <= lab.RUN_FIELDS)
                self.assertIsNone(run["start_ms"])
            self.request("GET", f"receipt?scope={scope}&idempotency_key=lab-1", status=403)
            self.request("GET", f"proposals?scope={scope}", status=403)
            for route in ("preview", "apply", "dismiss"):
                self.request("POST", route, {"scope": scope}, 403)

    def test_proposals_are_read_only_bounded_withdrawable_and_revision_scoped(self):
        items = [self.preview("fail", "N1", 1) for _ in range(22)]
        self.lab = lab.FactoryLab(self.path, lambda _: self.fail("GET should not project"))
        db = sqlite3.connect(self.path)
        self.addCleanup(db.close)
        version = db.execute("PRAGMA data_version").fetchone()
        offered = self.request("GET", "proposals?scope=platform")
        self.assertEqual(db.execute("PRAGMA data_version").fetchone(), version)
        self.assertEqual(offered["proposals"], items[::-1][:20])
        self.assertIn("演练", offered["confirmation"])
        last = items[-1]
        self.assertLess(last["issued_at_ms"], last["expires_at_ms"])
        dismissed = self.request("POST", "dismiss", {"scope": "platform", "preview_id": last["id"]})
        self.assertTrue(dismissed["dismissed"])
        self.lab = lab.FactoryLab(self.path, fixture)
        self.assertEqual(self.apply(last, "dismissed", 409)["error"], "preview_dismissed")
        self.assertNotIn(last, self.request("GET", "proposals?scope=platform")["proposals"])
        self.apply(items[0], "valid")
        self.assertEqual(self.request("GET", "proposals?scope=platform")["proposals"], [])
        self.request("POST", "dismiss", {"scope": "platform", "preview_id": items[0]["id"]}, 409)
        current = self.preview("recover", "N1")
        with patch.object(lab, "_now_ms", return_value=current["expires_at_ms"]):
            self.assertEqual(self.request("GET", "proposals?scope=platform")["proposals"], [])
        self.assertEqual(self.apply(current, "expired", 409)["error"], "expired")

    def test_withdraw_and_apply_are_mutually_exclusive(self):
        body = {"scope": "platform", "preview_id": self.preview("fail", "N1")["id"]}
        with ThreadPoolExecutor(max_workers=2) as pool:
            pending = pool.submit(self.lab.handle, "POST", "/api/lab/dismiss", body)
            applying = pool.submit(self.lab.handle, "POST", "/api/lab/apply",
                                   {**body, "idempotency_key": "race"})
            statuses = pending.result()[0], applying.result()[0]
        self.assertEqual(sorted(statuses), [200, 409])
        self.assertEqual(self.snapshot()["revision"], 1 if statuses[0] == 200 else 2)

    def test_dismiss_closes_old_expired_and_pruned_previews_without_undoing_receipts(self):
        old, committed = self.preview("fail", "N1"), self.preview("fail", "N5")
        self.apply(committed, "committed")
        expired = self.preview("recover", "N5")
        with patch.object(lab, "_now_ms", return_value=expired["expires_at_ms"]):
            self.assertEqual(self.apply(expired, "lost", 409)["error"], "expired")
        for p in (old, expired):
            body = {"scope": "platform", "preview_id": p["id"]}
            first = self.request("POST", "dismiss", body)
            self.assertTrue(first["dismissed"])
            self.assertEqual(first["revision"], 2)
            self.assertEqual(self.request("POST", "dismiss", body), first)
            self.assertEqual(self.apply(p, "lost", 409)["error"], "preview_dismissed")
        db = sqlite3.connect(self.path)
        self.addCleanup(db.close)
        with db:
            db.execute("DELETE FROM lab_previews")
        body = {"scope": "platform", "preview_id": old["id"]}
        self.assertTrue(self.request("POST", "dismiss", body)["absent"])
        body["preview_id"] = committed["id"]
        self.assertEqual(self.request("POST", "dismiss", body, 409)["error"], "already_applied")
        self.assertTrue(self.apply(committed, "committed")["replayed"])
        self.assertEqual(self.snapshot()["revision"], 2)

    def test_second_tab_can_resolve_the_winning_preview_without_reapplying(self):
        p = self.preview("fail", "N5")
        lookup = "receipt?scope=platform&preview_id=" + p["id"]
        self.request("GET", lookup, status=404)
        self.request("GET", lookup.replace("platform", "alpha"), status=403)
        original = self.apply(p, "other-tab")
        self.request("GET", lookup + "&idempotency_key=current-tab", status=400)
        self.request("GET", "receipt?scope=platform&idempotency_key=current-tab", status=404)
        self.assertEqual(self.request("GET", lookup), {**original, "replayed": True})
        self.assertEqual(self.snapshot()["revision"], 2)

    def test_work_requires_projected_attempts_and_respects_denials(self):
        for action, target in (("submit", "token"), ("retry", "R006"), ("start", "R002"), ("finish", "R002")):
            p = self.preview(action, target)
            self.assertFalse(p["allowed"])
            self.assertEqual(self.apply(p, "no-work", 409)["error"], "work_denied")
        self.lab = lab.FactoryLab(self.path, work_fixture)
        for action, target in (("retry", "R004"), ("finish", "R003"), ("start", "R004")):
            p = self.preview(action, target)
            self.assertEqual(p["reason"], "演练投影拒绝此任务变更。")
            self.assertEqual(self.apply(p, "blocked", 409)["error"], "work_denied")
        self.assertEqual(self.snapshot()["revision"], 1)

    def test_slot_changes_only_affect_the_named_task_but_rebinding_affects_the_group(self):
        def projected(state):
            view = fixture(state)
            view["runs"].append({**view["runs"][0], "id": "R011", "group": "G1", "state": "queued"})
            action = state.get("change", {}).get("action")
            if action == "start":
                view["runs"][-1]["state"] = "running"
            elif action == "finish":
                view["runs"][0].update(state="completed", group="")
            free = {"start": 0, "finish": 2, "cancel": 2}.get(action, 1)
            view["groups"][0].update(slot_limit=2, free_slots=free)
            return {**view, "next_work": []}

        self.lab = lab.FactoryLab(self.path, projected)
        for action, target in (("start", "R011"), ("finish", "R001"), ("cancel", "R001")):
            p = self.preview(action, target)
            self.assertTrue(p["allowed"])
            self.assertEqual(p["affected_run_ids"], [target])
        self.assertEqual(self.preview("fail", "N1")["affected_run_ids"], ["R001", "R011"])

    def test_persisted_work_retains_initial_attempts_and_never_replays_change(self):
        self.lab = lab.FactoryLab(self.path, work_fixture)
        p = self.preview("submit", "agent")
        self.assertEqual(p["affected_run_ids"], ["R007"])
        self.assertEqual(len(self.snapshot()["runs"]), 6)
        self.apply(p, "submit-once")
        self.assertTrue(self.apply(p, "submit-once")["replayed"])
        self.lab = lab.FactoryLab(self.path, work_fixture)
        for scope in ("platform", "alpha", "beta"):
            self.assertFalse(self.snapshot(scope).keys() & {"work", "next_work", "change"})
        current = self.snapshot()["runs"]
        self.assertEqual((current[5]["attempts"], current[6]["kind"]), (2, "agent"))
        self.assertEqual(self.change("retry", "R006")["runs"][5]["attempts"], 3)
        self.assertFalse(self.preview("retry", "R006")["allowed"])
        started = self.change("start", "R007")
        self.assertEqual(started["runs"][6]["state"], "running")
        self.assertEqual(started["events"][0]["affected_run_ids"], ["R007"])
        self.assertFalse(self.preview("start", "R007")["allowed"])
        self.assertEqual(self.change("finish", "R007")["runs"][6]["state"], "completed")
        self.change("cancel", "R006")
        self.change("rollback", "previous")
        self.lab = lab.FactoryLab(self.path, work_fixture)
        current = self.snapshot()["runs"]
        self.assertEqual([r["state"] for r in current[5:]], ["cancelled", "completed"])
        self.assertEqual(current[5]["attempts"], 3)

    def test_closed_request_schema(self):
        for path in ("snapshot", "snapshot?scope=unknown", "snapshot?scope=alpha&scope=platform",
                     "snapshot?scope=alpha&project=alpha-two", "receipt?scope=platform&idempotency_key="):
            self.request("GET", path, status=400)
        valid = {"scope": "platform", "revision": 1, "action": "fail", "target": "N1"}
        for change in ({"revision": True}, {"revision": 1.0}, {"target": "N9"}, {"target": "N01"},
                       {"target": []}, {"action": "unsupported"}, {"target": "N1/other"},
                       {"scope": {}}, {"allowed": True}, {"generation": 1}, {"path": "ignored"}):
            self.request("POST", "preview", {**valid, **change}, 400)
        self.request("POST", "preview?scope=platform", valid, 400)
        p = self.preview("recover", "N2")
        for key in ("", "contains space", [], "z" * 129):
            self.apply(p, key, 400)
        self.assertEqual(self.snapshot()["revision"], 1)

    def test_expiry_on_both_clocks_and_during_projection(self):
        start = 10 * lab.PREVIEW_MS
        with patch.object(lab, "_now_ms", return_value=start), patch.object(lab, "_tick_ms", return_value=start):
            p = self.preview("fail", "N1")
        for wall, tick in ((lab.PREVIEW_MS, 0), (0, lab.PREVIEW_MS), (-1, 0), (0, -1)):
            self.lab = lab.FactoryLab(self.path, fixture)
            with patch.object(lab, "_now_ms", return_value=start + wall), \
                    patch.object(lab, "_tick_ms", return_value=start + tick):
                self.assertEqual(self.apply(p, "expired", 409)["error"], "expired")
        self.lab = lab.FactoryLab(self.path, fixture)
        with patch.object(lab, "_now_ms", side_effect=[start, p["expires_at_ms"]]), \
                patch.object(lab, "_tick_ms", return_value=start):
            self.assertEqual(self.apply(p, "slow", 409)["error"], "expired")
        self.assertEqual(self.snapshot()["events"], [])

    def test_missing_or_changed_authority_stops_confirmation(self):
        p = self.preview("fail", "N1")

        def stale(state):
            view = fixture(state)
            view["nodes"][0]["generation"] += 1
            return view

        def changed(state):
            view = fixture(state)
            view["runs"][0]["title"] = "sample changed"
            return view

        def missing(_):
            raise RuntimeError("private projector diagnostic")

        for projector in (stale, missing, lambda s: {**fixture(s), "revision": 2}):
            self.lab = lab.FactoryLab(self.path, projector)
            response = self.apply(p, "drift", 503)
            self.assertEqual(response["error"], "projection_unavailable")
            self.assertNotIn("private", response["message"])
        self.lab = lab.FactoryLab(self.path, changed)
        self.assertEqual(self.apply(p, "drift", 409)["error"], "projection_changed")
        self.assertEqual(self.snapshot()["events"], [])

    def test_failed_commit_leaves_no_state_or_receipt(self):
        p = self.preview("fail", "N1")
        db = sqlite3.connect(self.path)
        self.addCleanup(db.close)
        db.execute("""CREATE TRIGGER stop_write BEFORE INSERT ON lab_history
                      BEGIN SELECT RAISE(ABORT, 'local test storage fault'); END""")
        self.apply(p, "fault", 503)
        self.request("GET", "receipt?scope=platform&idempotency_key=fault", status=404)
        self.assertEqual(self.snapshot()["revision"], 1)
        db.execute("DROP TRIGGER stop_write")
        self.assertEqual(self.apply(p, "fault")["revision"], 2)

    def test_inconsistent_stored_summary_or_receipt_fails_closed(self):
        p = self.preview("fail", "N1")
        db = sqlite3.connect(self.path)
        self.addCleanup(db.close)
        with db:
            db.execute("UPDATE lab_previews SET preview=?", (json.dumps({**p, "target": "N2"}),))
        self.assertEqual(self.apply(p, "wrong", 409)["error"], "projection_changed")
        self.change("fail", "N1")
        with db:
            db.execute("UPDATE lab_history SET idempotency_key='other' WHERE revision=2")
        self.request("GET", "receipt?scope=platform&idempotency_key=other", status=503)
        self.request("GET", "snapshot?scope=platform", status=503)
        with db:
            db.execute("UPDATE lab_history SET state='{}' WHERE revision=2")
        self.preview("recover", "N1", 2, status=503)

    def test_recovery_verifies_every_revision_cost_receipt_and_history_head(self):
        self.lab = lab.FactoryLab(self.path, work_fixture)
        self.change("submit", "agent")
        self.change("start", "R007")
        base = sqlite3.connect(self.path)
        self.addCleanup(base.close)
        original = json.loads(base.execute("SELECT state FROM lab_history WHERE revision=2").fetchone()[0])
        original["work"][0]["attempts"] = 3
        receipt = self.snapshot()["events"][1]
        for i, (query, fields) in enumerate([
            ("UPDATE lab_history SET state=? WHERE revision=2", (json.dumps(original),)),
            ("UPDATE lab_history SET event=? WHERE revision=2", (json.dumps({**receipt, "affected_runs": 0}),)),
            ("UPDATE lab_history SET target='token' WHERE revision=2", ()),
            ("DELETE FROM lab_history WHERE revision=2", ()),
            ("DELETE FROM lab_history WHERE revision=3", ()),
        ]):
            copy_path = self.path.with_name(f"case-{i}.sqlite")
            db = sqlite3.connect(copy_path)
            self.addCleanup(db.close)
            base.backup(db)
            with db:
                db.execute(query, fields)
            with self.subTest(query=query), self.assertRaises(ValueError):
                lab.FactoryLab(copy_path, work_fixture)

    def test_receipt_must_match_original_action_even_if_an_internal_writer_is_wrong(self):
        p = self.preview("fail", "N1")
        original = lab.journal.append

        def inconsistent(db, state, event, intent):
            original(db, state, {**event, "target": "N2"}, intent)

        with patch.object(lab.journal, "append", inconsistent):
            self.apply(p, "mismatch", 503)
        self.assertEqual(self.snapshot()["revision"], 1)
        self.assertEqual(self.apply(p, "mismatch")["revision"], 2)

    def test_recent_event_limit_does_not_discard_old_receipts(self):
        for n in range(1, lab.EVENT_LIMIT + 3):
            self.apply(self.preview("reset", "dual4", n), f"key-{n}")
        self.lab = lab.FactoryLab(self.path, fixture)
        events = self.snapshot()["events"]
        self.assertEqual(len(events), lab.EVENT_LIMIT)
        self.assertEqual(events[-1]["revision"], 4)
        past = self.request("GET", "receipt?scope=platform&idempotency_key=key-1")
        self.assertEqual((past["scope"], past["revision"]), ("platform", 2))

    def test_history_rebuilds_original_inputs_without_later_actions_or_receipts(self):
        self.lab = lab.FactoryLab(self.path, work_fixture)
        snapshots = [self.snapshot()]
        for action, target in (("submit", "agent"), ("start", "R007"), ("finish", "R007"),
                               ("fail", "N1"), ("recover", "N1"), ("rollback", "previous")):
            snapshots.append(self.change(action, target))
        self.lab = lab.FactoryLab(self.path, work_fixture)
        for version, current in enumerate(snapshots, 1):
            old = self.request("GET", f"history?scope=platform&revision={version}")
            self.assertIs(old.pop("historical"), True)
            self.assertEqual(old.pop("latest_revision"), len(snapshots))
            old.pop("projected_at_ms")
            current.pop("projected_at_ms")
            self.assertEqual(old, current)
        self.assertNotIn("R007", [r["id"] for r in snapshots[0]["runs"]])
        self.assertEqual(self.snapshot()["revision"], len(snapshots))
        found = self.request("GET", "events?scope=platform&run=R007")
        self.assertEqual([e["action"] for e in found["events"]], ["finish", "start", "submit"])
        self.assertEqual(found["events"][-1], snapshots[1]["events"][0])
        self.assertEqual(self.request("GET", "events?scope=platform&run=R003")["events"], [])

    def test_events_filter_before_paging_and_keep_original_receipts(self):
        all_events = []
        for i in range(54):
            action = "fail" if i % 2 == 0 else "recover"
            p = self.preview(action, "N1" if i % 4 < 2 else "N5", i + 1)
            all_events.insert(0, self.apply(p, f"ticket.{i}")["receipt"])
        history = self.request("GET", "history?scope=platform&revision=52")
        self.assertEqual(history["events"], all_events[3:3 + lab.EVENT_LIMIT])
        for suffix, expected in (("", all_events),
                                 ("&run=R001", [e for e in all_events if e["target"] == "N1"])):
            pages, cursor = [], ""
            while True:
                page = self.request("GET", "events?scope=platform" + suffix + cursor)
                self.assertEqual((page["scope"], page["latest_revision"]), ("platform", 55))
                self.assertEqual(page["events"], expected[len(pages):len(pages) + 20])
                pages.extend(page["events"])
                if page["next_before"] is None:
                    break
                self.assertLess(len(pages), len(expected))
                self.assertEqual(page["next_before"], pages[-1]["revision"])
                cursor = f'&before={page["next_before"]}'
            self.assertEqual(pages, expected)
        exact = self.request("GET", "events?scope=platform&before=22")
        self.assertEqual((len(exact["events"]), exact["next_before"]), (20, None))
        self.assertEqual(self.request("GET", "events?scope=platform&before=2")["events"], [])

    def test_audit_routes_are_platform_only_and_reject_unknown_or_malformed_queries(self):
        for scope in ("alpha", "alpha-one", "alpha-two", "beta"):
            self.request("GET", f"history?scope={scope}&revision=1", status=403)
            self.request("GET", f"events?scope={scope}&run=R001&before=2", status=403)
        for route in ("history?scope=platform", "events?scope=platform&revision=1",
                      "events?scope=platform&run=R1", "events?scope=platform&run=",
                      "events?scope=platform&before=2&before=3",
                      "history?scope=platform&revision=1&run=R001"):
            self.request("GET", route, status=400)
        for value in ("", "0", "-1", "01", "1.0", "1e3", "+1", "１２"):
            self.request("GET", "history?scope=platform&revision=" + value, status=400)
            self.request("GET", "events?scope=platform&before=" + value, status=400)
        unknown = self.request("GET", "history?scope=platform&revision=2", status=404)
        self.assertEqual(unknown["error"], "revision_unknown")
        unknown = self.request("GET", "events?scope=platform&run=R999", status=404)
        self.assertEqual(unknown["error"], "run_unknown")
        self.assertEqual(self.request("GET", "events?scope=platform")["events"], [])

    def test_audit_refuses_a_broken_chain_even_outside_requested_page_or_run(self):
        for n in range(1, 23):
            self.apply(self.preview("reset", "dual4", n), f"checked-{n}")
        base = sqlite3.connect(self.path)
        self.addCleanup(base.close)
        for i, sql in enumerate((
                "DELETE FROM lab_history WHERE revision=2",
                "UPDATE lab_history SET previous='lost' WHERE revision=3",
                "UPDATE lab_history SET revision=50 WHERE revision=3",
                "UPDATE lab_history SET state='{}' WHERE revision=2",
                "UPDATE lab_history SET event='{}' WHERE revision=2",
                "UPDATE lab_head SET revision=22",
                "UPDATE lab_history SET target='N1' WHERE revision=23")):
            path = self.path.with_name(f"audit-{i}.sqlite")
            db = sqlite3.connect(path)
            self.addCleanup(db.close)
            base.backup(db)
            self.lab = lab.FactoryLab(path, fixture)
            with db:
                db.execute(sql)
            with self.subTest(sql=sql):
                for route in ("events?scope=platform", "events?scope=platform&run=R003&before=2",
                              "history?scope=platform&revision=1"):
                    self.request("GET", route, status=503)

    def test_revision_preserves_output_when_the_projector_changes_but_shape_and_counts_do_not(self):
        one = self.snapshot()
        two = self.change("fail", "N5")
        three = self.change("recover", "N5")
        raw = self.path.read_bytes()
        for changed_revision in (1, 2, 3):
            def drift(state):
                view = fixture(state)
                if state["revision"] == changed_revision:
                    view["runs"][2].update(quality="failed", tokens=89)
                return view

            self.lab = lab.FactoryLab(self.path, drift, existing_only=True)
            for frame in (one, two, three):
                version = frame["revision"]
                route = f"history?scope=platform&revision={version}"
                if version == changed_revision:
                    self.request("GET", route, status=503)
                else:
                    self.assertEqual(self.request("GET", route)["runs"], frame["runs"])
            if changed_revision == 3:
                self.request("GET", "snapshot?scope=alpha-one", status=503)
                self.preview("fail", "N5", 3, 503)
            self.assertEqual(self.request("GET", "events?scope=platform")["events"], three["events"])
            self.assertEqual(self.request("GET", "receipt?scope=platform&idempotency_key=lab-1")["receipt"],
                             two["events"][0])
            self.assertEqual(self.path.read_bytes(), raw)

    def test_legacy_receipt_stays_readable_without_certifying_an_unrecorded_projection(self):
        append = lab.journal.append

        def prior_format(db, state, event, intent):
            unpinned = {k: v for k, v in state.items() if k not in ("initial_view_digest", "view_digest")}
            append(db, unpinned, event, intent)

        with patch.object(lab.journal, "append", prior_format):
            known = self.change("fail", "N1")
        self.lab = lab.FactoryLab(self.path, fixture)
        for n in (1, 2):
            self.assertEqual(self.request("GET", f"history?scope=platform&revision={n}", status=409)["error"],
                             "projection_unpinned")
        self.assertEqual(self.request("GET", "receipt?scope=platform&idempotency_key=lab-1")["receipt"],
                         known["events"][0])
        self.change("recover", "N1")
        self.assertEqual(self.request("GET", "history?scope=platform&revision=3")["ready_groups"], 2)

    def test_history_refuses_projection_mismatch_and_does_not_modify_the_journal(self):
        self.change("fail", "N1")
        self.lab = lab.FactoryLab(self.path, lambda s: {**fixture(s), "pending_gpus": 0})
        self.request("GET", "history?scope=platform&revision=2", status=503)
        self.assertEqual(self.request("GET", "events?scope=platform")["events"][0]["pending_gpus"], 32)
        self.lab = lab.FactoryLab(self.path, fixture)
        self.assertEqual(self.snapshot()["pending_gpus"], 32)

    def test_offline_events_need_only_the_intact_existing_journal(self):
        def offline(_state):
            raise RuntimeError("projection offline")

        missing = self.path.parent / "none" / "missing.sqlite"
        empty = self.path.with_name("empty.sqlite")
        empty.touch()
        for path in (missing, empty):
            with self.assertRaises(ValueError):
                lab.FactoryLab(path, offline, existing_only=True)
        self.assertFalse(missing.parent.exists())
        self.assertEqual(empty.read_bytes(), b"")
        active = self.change("fail", "N1")
        raw = self.path.read_bytes()
        self.lab = lab.FactoryLab(self.path, offline, existing_only=True)
        self.assertEqual(self.request("GET", "events?scope=platform&run=R001")["events"], active["events"])
        self.request("GET", "history?scope=platform&revision=1", status=503)
        self.assertEqual(self.path.read_bytes(), raw)
        db = sqlite3.connect(self.path)
        self.addCleanup(db.close)
        with db:
            db.execute("DELETE FROM lab_history WHERE revision=1")
        with self.assertRaises(ValueError):
            lab.FactoryLab(self.path, offline, existing_only=True)

    def test_tenant_elapsed_fields_stay_scalar_only(self):
        def timing(state):
            view = fixture(state)
            view["runs"][0].update(attempt_offset_ms=321, compute_start_ms=421,
                                   attempt_history=[{"group": "G1"}])
            view["runs"][1].update(attempt_offset_ms={"node": "N1"}, compute_start_ms=None)
            return view

        self.lab = lab.FactoryLab(self.path, timing)
        first, second = self.snapshot("alpha")["runs"][:2]
        self.assertEqual((first["attempt_offset_ms"], first["compute_start_ms"]), (321, 421))
        self.assertNotIn("attempt_history", first)
        self.assertNotIn("attempt_offset_ms", second)
        self.assertIsNone(second["compute_start_ms"])

    def test_mislabelled_source_or_tenant_never_reaches_the_scope_view(self):
        def mismatch(state):
            result = fixture(state)
            result["runs"][0]["tenant"] = "beta"
            return result

        for projector in (mismatch, lambda s: {**fixture(s), "source": "unverified"}):
            self.lab = lab.FactoryLab(self.path, projector)
            self.request("GET", "snapshot?scope=alpha-one", status=503)

    def test_concurrent_same_and_competing_commands(self):
        first, second = self.preview("fail", "N1"), self.preview("fail", "N2")
        clients = [lab.FactoryLab(self.path, fixture) for _ in range(8)]

        def submit(i):
            return clients[i].handle("POST", "/api/lab/apply", {
                "scope": "platform", "preview_id": (first if i % 2 else second)["id"],
                "idempotency_key": f"race-{i % 2}",
            })

        with ThreadPoolExecutor(max_workers=8) as pool:
            results = list(pool.map(submit, range(8)))
        self.assertEqual(sorted(s for s, _ in results), [200] * 4 + [409] * 4)
        self.assertEqual(sum(r.get("replayed") is False for _, r in results), 1)
        self.assertEqual(len(self.snapshot()["events"]), 1)

    def test_pending_write_exposes_only_previous_complete_revision(self):
        entered, finish = Event(), Event()
        p = self.preview("drain", "N1")

        def slow(state):
            entered.set()
            if not finish.wait(5):
                raise TimeoutError
            return fixture(state)

        pending = lab.FactoryLab(self.path, slow)
        with ThreadPoolExecutor(max_workers=2) as pool:
            future = pool.submit(pending.handle, "POST", "/api/lab/apply", {
                "scope": "platform", "preview_id": p["id"], "idempotency_key": "pending",
            })
            try:
                self.assertTrue(entered.wait(2))
                self.assertEqual(self.snapshot()["events"], [])
                self.assertEqual(self.request("GET", "events?scope=platform")["latest_revision"], 1)
                self.request("GET", "history?scope=platform&revision=2", status=404)
                result = self.request("GET", "receipt?scope=platform&idempotency_key=pending", status=404)
                self.assertEqual(result["error"], "receipt_unknown")
                dismiss = pool.submit(self.lab.handle, "POST", "/api/lab/dismiss",
                                      {"scope": "platform", "preview_id": p["id"]})
            finally:
                finish.set()
            self.assertEqual(future.result()[0], 200)
            self.assertEqual(dismiss.result()[1]["error"], "already_applied")
        self.assertEqual(self.snapshot()["events"][0]["idempotency_key"], "pending")


if __name__ == "__main__":
    unittest.main()
