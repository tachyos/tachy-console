"""Exercise the local release protocol against a private synthetic ledger."""
from __future__ import annotations

import hashlib
import json
import sqlite3
import sys
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

if __package__:
    from . import test_factory_lab as base
else:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import test_factory_lab as base

lab = base.lab
STEPS = ("reprobe", "stage", "publish", "canary", "activate")
PHASES = ("probed", "staged", "published", "canary", "active")
ACTIONS = STEPS + ("bad_canary", "abort", "revert")


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def project(state):
    """Stand-in for the Host's synthetic evidence, never a live activation."""
    view = {**base.work_fixture(state), "source": lab.SOURCE}
    if "rollout" not in state:
        return view
    r = state["rollout"]
    g = next(g for g in view["groups"] if g["id"] == r["group"])
    phase = r["phase"]
    manifest = digest([state["layout"], g["members"], g["generation"], phase in ("active", "interrupted")])
    evidence = phase not in ("probed", "interrupted")
    cases = 4 if phase in ("canary", "failed", "active", "restored") else 0
    variant = "v1" if phase == "restored" else "v2"
    outputs = [[1], [4, 11, 17], [10, 11, 14, 17], [28, 56, 35, 8, 17]] if cases else []
    if phase == "failed":
        outputs[2][-1] = 18
    view["rollout"] = {
        **r, "members": g["members"][:], "cell": g["cell"], "generation": g["generation"],
        "manifest": manifest, "variant": variant,
        "artifact_digest": "sha256:" + hashlib.sha256(bytes([2, 3, 1])).hexdigest() if evidence else "",
        "profile_digest": "sha256:" + digest([manifest, variant]) if evidence and phase != "staged" else "",
        "canary_cases": cases, "canary_passed": cases - int(phase == "failed"),
        "outputs": outputs,
    }
    return view


class ReleaseTest(unittest.TestCase):
    request = base.FactoryLabTest.request
    snapshot = base.FactoryLabTest.snapshot
    preview = base.FactoryLabTest.preview
    apply = base.FactoryLabTest.apply
    change = base.FactoryLabTest.change

    def setUp(self):
        base.FactoryLabTest.setUp(self)
        self.restart()

    def restart(self, callback=project):
        self.lab = lab.FactoryLab(self.path, callback)

    def advance(self, last="activate", group="G1"):
        self.change("drain", {"G1": "N1", "G2": "N5", "G3": "N9", "G4": "N13"}[group])
        for action in STEPS:
            result = self.change(action, group)
            if last == action:
                return result
        self.fail("unknown phase")

    def denied(self, action, target="G1", code=None):
        current = self.snapshot()
        proposal = self.preview(action, target)
        self.assertFalse(proposal["allowed"])
        if code:
            self.assertEqual(proposal["code"], code)
        error = self.apply(proposal, "denied", 409)
        self.assertEqual((error["error"], error["message"]), (proposal["code"], proposal["reason"]))
        self.assertEqual(self.snapshot()["events"], current["events"])
        self.request("GET", "receipt?scope=platform&idempotency_key=denied", status=404)

    def test_happy_path_pins_each_revision_and_keeps_other_group_unchanged(self):
        snapshots = [self.snapshot(), self.change("drain", "N1")]
        for action, phase in zip(STEPS, PHASES):
            before = snapshots[-1]
            proposal = self.preview(action, "G1")
            self.assertTrue(proposal["allowed"])
            self.assertEqual(self.snapshot()["revision"], before["revision"])
            result = self.apply(proposal, action)
            self.restart()
            self.assertEqual(self.apply(proposal, action), {**result, "replayed": True})
            now = self.snapshot()
            snapshots.append(now)
            self.assertEqual((now["rollout"]["phase"], now["rollout"]["since"]), (phase, now["revision"]))
            self.assertEqual(now["groups"][1], before["groups"][1])
            self.assertEqual(now["nodes"][4:], before["nodes"][4:])
            self.assertEqual(now["ready_groups"], 2 if phase == "active" else 1)
            self.assertNotIn("rollout", result["receipt"])
            if phase != "active":
                self.assertEqual(now["nodes"], before["nodes"])
        active = snapshots[-1]
        self.assertEqual({n["generation"] for n in active["nodes"][:4]}, {active["revision"]})
        self.assertEqual(active["rollout"]["variant"], "v2")
        snapshots.append(self.change("submit", "agent"))
        self.assertEqual(snapshots[-1]["rollout"], active["rollout"])
        restored = self.change("revert", "G1")
        snapshots.append(restored)
        self.assertEqual((restored["rollout"]["phase"], restored["rollout"]["variant"]), ("restored", "v1"))
        self.assertEqual({n["generation"] for n in restored["nodes"][:4]}, {restored["revision"]})
        self.assertNotEqual(restored["rollout"]["manifest"], active["rollout"]["manifest"])
        self.assertEqual(restored["nodes"][4:], active["nodes"][4:])
        snapshots.append(self.change("cancel", "R007"))
        self.assertNotIn("rollout", snapshots[-1])
        self.restart()
        for i, seen in enumerate(snapshots, 1):
            history = self.request("GET", f"history?scope=platform&revision={i}")
            for key in ("nodes", "groups", "runs", "events", "rollout"):
                self.assertEqual(history.get(key), seen.get(key))
            if i < 3:
                self.assertNotIn("rollout", history)

    def test_failure_is_recorded_once_and_cannot_be_activated(self):
        self.advance("publish")
        old = self.preview("canary", "G1")
        experiment = self.preview("bad_canary", "G1")
        self.assertTrue(experiment["allowed"])
        self.assertIn("失败", experiment["reason"])
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(lambda _: self.apply(experiment, "bad-run"), range(2)))
        self.assertEqual(sorted(r["replayed"] for r in results), [False, True])
        self.assertEqual(results[0]["receipt"], results[1]["receipt"])
        self.restart()
        r = self.snapshot()["rollout"]
        self.assertEqual((r["phase"], r["canary_cases"], r["canary_passed"]), ("failed", 4, 3))
        self.assertEqual(self.apply(old, "stale", 409)["error"], "stale_revision")
        self.assertEqual(self.apply(experiment, "other", 409)["error"], "already_applied")
        lookup = self.request("GET", "receipt?scope=platform&preview_id=" + experiment["id"])
        self.assertEqual(lookup["receipt"], results[0]["receipt"])
        for action in ACTIONS:
            if action != "abort":
                self.denied(action)
        aborted = self.change("abort", "G1")
        self.assertNotIn("rollout", aborted)
        self.assertEqual(aborted["groups"][0]["state"], "drained")
        self.assertEqual(self.change("recover", "N1")["ready_groups"], 2)
        self.assertEqual(self.request("GET", "receipt?scope=platform&idempotency_key=bad-run"), lookup)

    def test_layout_and_rollback_preview_warn_before_losing_the_last_replica(self):
        self.advance("publish")
        self.change("bad_canary", "G1")
        self.change("abort", "G1")
        for action, target in (("layout", "single8"), ("rollback", "previous")):
            before = self.snapshot()
            proposal = self.preview(action, target)
            self.assertTrue(proposal["allowed"])
            self.assertEqual((proposal["before_groups"], proposal["after_groups"]), (1, 0))
            self.assertIn("暂停接单", proposal["reason"])
            self.assertEqual(self.snapshot()["revision"], before["revision"])
            result = self.change(action, target)
            self.assertEqual(result["ready_groups"], 0)
            self.assertEqual(result["events"][0]["reason"], proposal["reason"])
            self.assertEqual(self.change("recover", "N1")["ready_groups"], 1)

    def test_preconditions_target_lock_and_withdrawal(self):
        for target in ("N1", "G0", "G3", "G01", "G1/other"):
            self.preview("reprobe", target, status=400)
        for action in ACTIONS:
            self.denied(action)
        self.advance("reprobe")
        self.assertIn("中止", self.preview("fail", "N2")["reason"])
        for action, target in (("recover", "N1"), ("drain", "N2"), ("fail", "N2"),
                               ("layout", "fleet16"), ("reset", "dual4"), ("rollback", "previous")):
            self.denied(action, target)
        for action in ACTIONS:
            self.denied(action, "G2")
        for action in ("publish", "reprobe", "canary", "bad_canary", "activate", "revert"):
            self.denied(action)
        old = self.preview("stage", "G1")
        withdrawal = self.preview("abort", "G1")
        self.request("POST", "dismiss", {"scope": "platform", "preview_id": withdrawal["id"]})
        self.assertEqual(self.apply(withdrawal, "dismissed", 409)["error"], "preview_dismissed")
        self.assertEqual(self.snapshot()["rollout"]["phase"], "probed")
        self.change("abort", "G1")
        self.assertEqual(self.apply(old, "late", 409)["error"], "stale_revision")
        self.assertEqual(self.change("reprobe", "G1")["rollout"]["phase"], "probed")

    def test_protection_loss_and_recovery_never_clear_an_existing_phase(self):
        self.advance("canary")
        self.change("fail", "N5")
        self.restart()
        self.denied("activate", code="pending_cleanup")
        self.denied("rollback", "previous", "pending_cleanup")
        self.denied("recover", "N1")
        self.change("recover", "N5")
        self.change("activate", "G1")
        self.change("drain", "N5")
        self.denied("revert")
        self.denied("drain", "N1", "last_group")
        self.change("fail", "N1")
        recovered = self.change("recover", "N1")
        self.assertEqual((recovered["ready_groups"], recovered["rollout"]["phase"]), (0, "interrupted"))
        self.denied("recover", "N1")
        self.assertEqual(self.change("revert", "G1")["ready_groups"], 1)

    def test_abort_needs_no_healthy_protector(self):
        self.advance("stage")
        failed = self.change("fail", "N5")
        self.assertEqual(failed["ready_groups"], 0)
        self.denied("publish", code="pending_cleanup")
        aborted = self.change("abort", "G1")
        self.assertEqual(aborted["pending_gpus"], 32)
        self.assertNotIn("rollout", aborted)
        self.assertEqual(self.change("recover", "N5")["ready_groups"], 1)

    def test_active_interruptions_sequence_across_cells(self):
        self.change("layout", "fleet16")
        active = self.advance(group="G4")
        self.assertEqual(active["rollout"]["cell"], "C2")
        self.assertEqual(active["rollout"]["members"], [13, 14, 15, 16])
        first = self.change("fail", "N14")
        self.assertEqual((first["rollout"]["phase"], first["rollout"]["since"]),
                         ("interrupted", first["revision"]))
        self.assertEqual(first["rollout"]["artifact_digest"], "")
        self.change("fail", "N16")
        self.change("recover", "N14")
        self.restart()
        self.denied("revert", "G4", "pending_cleanup")
        self.denied("abort", "G4")
        partial = self.snapshot()
        self.assertEqual((partial["pending_gpus"], partial["rollout"]["since"]), (32, first["revision"]))
        final = self.change("recover", "N16")
        self.assertEqual((final["pending_gpus"], final["groups"][3]["state"]), (0, "drained"))
        self.assertEqual(final["nodes"][15]["state"], "drained")
        self.denied("recover", "N16")
        self.denied("reset", "dual4")
        self.change("fail", "N1")
        self.denied("revert", "G4", "pending_cleanup")
        self.change("recover", "N1")
        restored = self.change("revert", "G4")
        self.assertEqual({n["generation"] for n in restored["nodes"][12:]}, {restored["revision"]})
        self.assertNotIn("rollout", self.change("layout", "split4"))

    def test_drain_of_active_group_requires_explicit_revert(self):
        self.change("layout", "split4")
        self.advance(group="G2")
        drained = self.change("drain", "N6")
        self.assertEqual((drained["rollout"]["phase"], drained["pending_gpus"]), ("interrupted", 0))
        self.denied("recover", "N6")
        self.denied("abort", "G2")
        self.assertIn("回退", self.preview("fail", "N7")["reason"])
        self.assertEqual(self.change("revert", "G2")["rollout"]["phase"], "restored")

    def test_rollout_is_never_disclosed_to_another_scope(self):
        self.advance("canary")
        offer = self.preview("activate", "G1")
        for scope in ("alpha", "alpha-one", "alpha-two", "beta"):
            view = self.snapshot(scope)
            self.assertFalse(view.keys() & {"rollout", "nodes", "groups", "pending_gpus"})
            self.assertEqual(view["events"], [])
            self.assertNotIn("manifest", json.dumps(view))
            for route in ("events", "proposals", "history", "receipt"):
                self.request("GET", f"{route}?scope={scope}", status=403)
            for route, values in (("preview", {"revision": view["revision"], "action": "activate", "target": "G1"}),
                                  ("apply", {"preview_id": offer["id"], "idempotency_key": "wrong-scope"}),
                                  ("dismiss", {"preview_id": offer["id"]})):
                self.request("POST", route, {"scope": scope, **values}, status=403)
        self.assertEqual(self.apply(offer, "correct-scope")["receipt"]["action"], "activate")

    def test_unavailable_projection_still_allows_receipt_and_event_reconciliation(self):
        current = self.advance("stage")
        self.restart(base.work_fixture)
        self.request("GET", "snapshot?scope=platform", status=503)
        self.request("GET", "history?scope=platform&revision=4", status=503)
        self.preview("abort", "G1", revision=4, status=503)
        receipt = self.request("GET", "receipt?scope=platform&idempotency_key=lab-3")
        self.assertEqual(receipt["receipt"], current["events"][0])
        self.assertEqual(self.request("GET", "events?scope=platform")["events"], current["events"])

    def test_old_or_inconsistent_projection_cannot_confirm_an_action(self):
        self.change("drain", "N1")
        offer = self.preview("reprobe", "G1")

        def old(state):
            return {**base.work_fixture(state), "source": lab.SOURCE}

        self.restart(old)
        self.preview("reprobe", "G1", revision=2, status=503)
        self.assertEqual(self.apply(offer, "old-projector", 503)["error"], "projection_unavailable")
        self.restart()
        self.apply(offer, "probe")
        self.change("stage", "G1")
        self.change("publish", "G1")
        offer = self.preview("canary", "G1")
        for patch in ({"group": "G2"}, {"cell": "C2"}, {"phase": "active"}, {"since": 1},
                      {"members": [True, 2, 3, 4]}, {"members": [1, 2, 3, 5]}, {"generation": True},
                      {"manifest": "A" * 64}, {"manifest": "0" * 64}, {"variant": "v1"}, {"extra": 0},
                      {"canary_cases": 0}, {"canary_passed": True}, {"canary_cases": 3, "canary_passed": 3},
                      {"artifact_digest": "sha256:" + "9" * 64}, {"profile_digest": "sha256:" + "8" * 64}):
            def mismatch(state):
                view = project(state)
                if "change" in state:
                    view["rollout"].update(patch)
                return view
            with self.subTest(patch=patch):
                self.restart(mismatch)
                self.assertEqual(self.apply(offer, "mismatch", 503)["error"], "projection_unavailable")
        self.restart()
        self.assertEqual(self.snapshot()["revision"], 5)
        self.assertEqual(self.apply(offer, "canary-ok")["revision"], 6)

    def test_unexpected_rollout_hidden_or_extra_is_rejected(self):
        self.restart(lambda s: {**project(s), "rollout": None})
        self.request("GET", "snapshot?scope=alpha", status=503)
        self.restart()
        self.advance("publish")
        p = self.preview("abort", "G1")

        def broken(state):
            view = project(state)
            if state.get("change", {}).get("action") == "abort":
                view["rollout"] = {}
            return view

        self.restart(broken)
        self.apply(p, "bad-abort", 503)
        self.restart()
        self.assertEqual(self.snapshot()["rollout"]["phase"], "published")

    def test_first_artifact_must_match_the_frozen_model_before_confirmation(self):
        self.advance("reprobe")
        proposal = self.preview("stage", "G1")

        def substituted(state):
            view = project(state)
            if "change" in state:
                view["rollout"]["artifact_digest"] = "sha256:" + "1" * 64
            return view

        self.restart(substituted)
        self.preview("stage", "G1", revision=3, status=503)
        self.apply(proposal, "replace-artifact", 503)
        self.assertEqual(self.snapshot()["rollout"]["phase"], "probed")
        self.request("GET", "receipt?scope=platform&idempotency_key=replace-artifact", status=404)

    def test_proof_only_actions_cannot_change_task_history(self):
        self.advance("stage")
        before = self.snapshot()

        def mutated(state):
            view = project(state)
            if "change" in state:
                view["next_work"][0]["attempts"] += 1
            return view

        self.restart(mutated)
        for action in ("publish", "abort"):
            self.preview(action, "G1", revision=4, status=503)
        self.assertEqual(self.snapshot()["events"], before["events"])

    def test_changed_profile_between_preview_and_confirmation_requires_fresh_approval(self):
        before = self.advance("stage")
        proposed = self.preview("publish", "G1")

        def drift(state):
            view = project(state)
            if "change" in state:
                view["rollout"]["profile_digest"] = "sha256:" + "a" * 64
            return view

        self.restart(drift)
        self.assertEqual(self.apply(proposed, "publish", 409)["error"], "projection_changed")
        self.assertEqual(self.snapshot()["events"], before["events"])
        self.request("GET", "receipt?scope=platform&idempotency_key=publish", status=404)

    def test_each_new_command_is_verified_twice_and_never_reexecuted_on_replay(self):
        samples = []

        def observing(state):
            if "change" in state:
                samples.append((state["revision"], state["change"], state.get("rollout")))
            return project(state)

        self.change("drain", "N1")
        self.restart(observing)
        for action, phase in (("reprobe", "probed"), ("stage", "staged"), ("publish", "published"),
                              ("bad_canary", "failed"), ("abort", None), *zip(STEPS, PHASES),
                              ("revert", "restored")):
            samples.clear()
            preview = self.preview(action, "G1")
            version = preview["revision"] + 1
            binding = {"group": "G1", "since": version, "phase": phase} if phase else None
            expected = (version, {"action": action, "target": "G1"}, binding)
            self.assertEqual(samples, [expected])
            key = f"release-{version}"
            self.apply(preview, key)
            self.restart(observing)
            self.assertTrue(self.apply(preview, key)["replayed"])
            self.request("GET", f"history?scope=platform&revision={version}")
            self.assertEqual(samples, [expected, expected])

    def test_simultaneous_abort_and_activation_have_only_one_receipt(self):
        self.advance("canary")
        offers = [self.preview(action, "G1") for action in ("abort", "activate")]
        dbs = [lab.FactoryLab(self.path, project) for _ in offers]

        def confirm(pair):
            db, p = pair
            return db.handle("POST", "/api/lab/apply", {
                "scope": "platform", "idempotency_key": p["action"], "preview_id": p["id"]})

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = sorted(pool.map(confirm, zip(dbs, offers)), key=lambda pair: pair[0])
        self.assertEqual([code for code, _ in results], [200, 409])
        self.assertEqual(results[1][1]["error"], "stale_revision")
        self.restart()
        latest = self.snapshot()
        self.assertEqual(latest["revision"], 7)
        self.assertEqual(latest["events"][0], results[0][1]["receipt"])
        for offer in offers:
            won = latest["events"][0]["action"] == offer["action"]
            self.request("GET", "receipt?scope=platform&idempotency_key=" + offer["action"],
                         status=200 if won else 404)

    def test_frozen_outputs_are_complete_ordered_and_exact_including_the_negative_trial(self):
        self.advance("publish")
        good = [[1], [4, 11, 17], [10, 11, 14, 17], [28, 56, 35, 8, 17]]
        bad = [good[0], good[1], [10, 11, 14, 18], good[3]]
        for action, outputs in (("canary", None), ("canary", []), ("canary", good[:-1]),
                                ("canary", list(reversed(good))), ("canary", [[True], *good[1:]]),
                                ("canary", [[1.0], *good[1:]]), ("canary", bad), ("bad_canary", good),
                                ("bad_canary", [[2], *good[1:]]), ("bad_canary", [[2], *bad[1:]])):
            def drift(state):
                view = project(state)
                if "change" in state:
                    r = view["rollout"]
                    if outputs is None:
                        del r["outputs"]
                    else:
                        r["outputs"] = outputs
                return view
            with self.subTest(action=action, outputs=outputs):
                self.restart(drift)
                self.preview(action, "G1", revision=5, status=503)
        self.restart()
        failed = self.change("bad_canary", "G1")
        self.assertEqual(failed["rollout"]["outputs"], bad)

    def test_schema_does_not_expose_private_input_or_add_rollout_to_old_versions(self):
        self.advance("reprobe")
        with closing(sqlite3.connect(self.path)) as db:
            rows = [json.loads(row[0]) for row in db.execute("SELECT state FROM lab_history ORDER BY revision")]
        self.assertTrue(all("rollout" not in r for r in rows[:2]))
        self.assertEqual(rows[-1]["rollout"], {"group": "G1", "phase": "probed", "since": 3})
        self.assertEqual(self.request("GET", "history?scope=platform&revision=1")["revision"], 1)


if __name__ == "__main__":
    unittest.main()
