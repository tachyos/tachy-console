"""Local journal tests. The independent cross-repository trace uses the Rust Host."""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import hashlib
import json
import sqlite3
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

if __package__:
    from . import factory_package as pkg
    from . import test_factory_release as release
else:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import factory_package as pkg
    import test_factory_release as release

lab = release.lab
SOURCE = b'Q' * 192 + b'K' * 218
MUTANT = SOURCE[:-1] + bytes([SOURCE[-1] ^ 1])


def sha(data):
    return hashlib.sha256(data).hexdigest()


def project(value):
    if "catalog" in value:
        request = value["catalog"]
        data = bytes(request["held"])
        read = request["op"] == "read"
        chunk = (SOURCE[192:] if data else SOURCE[:192]) if read else b""
        return {"source": "tachy.factory.package.v1", "slot": pkg.SLOT,
                "result": "range" if read else "valid" if data == SOURCE else "mismatch",
                "epoch": 1, "offset": len(data), "total": 410, "chunk": list(chunk),
                "expected": sha(SOURCE), "observed": sha(data), "model_digest": pkg.MODEL}
    supplied = value.pop("delivery", None)
    view = release.project(value)
    if supplied:
        if supplied != {"epoch": 1, "held": list(SOURCE)}:
            raise ValueError("wrong cached bytes")
        view["verified_delivery"] = True
    return view


class PackageTest(unittest.TestCase):
    request = release.ReleaseTest.request
    snapshot = release.ReleaseTest.snapshot
    preview = release.ReleaseTest.preview
    apply = release.ReleaseTest.apply
    change = release.ReleaseTest.change
    advance = release.ReleaseTest.advance
    denied = release.ReleaseTest.denied

    def setUp(self):
        self.enterContext(patch.multiple(pkg, DIGEST=sha(SOURCE), PART=sha(SOURCE[:192]),
                                         DAMAGED=sha(MUTANT), REFERENCE="fixture:" + sha(SOURCE)))
        release.base.FactoryLabTest.setUp(self)
        self.restart()

    def restart(self, callback=project):
        self.lab = lab.FactoryLab(self.path, callback)

    def do(self, *actions):
        for action in actions:
            snapshot = self.change("pkg_" + action, "window-1")
            self.assertTrue(snapshot["package"]["intact"])
        return snapshot["package"]

    def sql(self, sql, args=()):
        with closing(sqlite3.connect(self.path)) as db, db:
            return db.execute(sql, args).fetchall()

    def test_pause_then_commit_with_a_second_connection_and_exactly_one_winner(self):
        first = self.do("start")
        self.assertEqual(first["received"], 192)
        args = [self.preview("pkg_resume", "window-1") for _ in range(4)]
        workers = [lab.FactoryLab(self.path, project) for _ in args]

        def apply(i):
            return workers[i].handle("POST", "/api/lab/apply", {"scope":"platform",
                "idempotency_key": f"race{i}", "preview_id": args[i]["id"]})

        with ThreadPoolExecutor(4) as pool:
            results = list(pool.map(apply, range(4)))
        self.assertEqual(sorted(code for code, _ in results), [200, 409, 409, 409])
        index, event = next((i, d) for i, (s, d) in enumerate(results) if s == 200)
        self.restart()
        self.assertEqual(self.apply(args[index], f"race{index}"), {**event, "replayed": True})
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [(SOURCE,)])
        self.assertEqual(self.snapshot()["revision"], 3)

    def test_proposal_and_failure_before_journal_insert_leave_no_bytes(self):
        proposal = self.preview("pkg_start", "window-1")
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [])
        self.sql("CREATE TRIGGER stop BEFORE INSERT ON lab_history BEGIN SELECT RAISE(ABORT,'stop'); END")
        self.apply(proposal, "write", 503)
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [])
        self.assertEqual(self.snapshot()["revision"], 1)
        self.sql("DROP TRIGGER stop")
        self.apply(proposal, "write")
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [(SOURCE[:192],)])

    def test_scope_never_selects_a_cache_slot(self):
        self.do("start", "resume", "verify", "publish")
        self.preview("pkg_revoke", "other", status=400)
        # beta-one is a project in the fixture, not an exposed selector.
        self.request("GET", "snapshot?scope=beta-one", status=400)
        for scope in ("alpha", "alpha-one", "alpha-two", "beta"):
            view = self.snapshot(scope)
            self.assertNotIn("package", view)
            self.assertEqual(view["events"], [])
            self.assertNotIn(sha(SOURCE), json.dumps(view))
            self.request("POST", "preview", {"scope":scope, "revision":5,
                         "action":"pkg_revoke", "target":"window-1"}, 403)
        self.request("POST", "preview", {"scope":"platform", "revision":5, "slot":"other",
                     "action":"pkg_revoke", "target":"window-1"}, 400)
        self.assertEqual(self.snapshot()["package"]["status"], "published")

    def test_cancel_and_cleanup_never_touch_a_neighbor(self):
        self.sql("INSERT INTO lab_package VALUES('other', 2, 8, ?)", (b"elsewhere",))
        self.do("start", "cancel")
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [(b"elsewhere",)])
        self.do("start", "revoke", "purge")
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [(b"elsewhere",)])
        for a, t in [("layout","fleet16"), ("rollback","previous"), ("reset","dual4")]:
            self.assertEqual(self.change(a,t)["package"]["status"], "purged")
        self.denied("pkg_start", "window-1", "package_revoked")

    def test_disallowed_order_and_resume_after_revocation(self):
        self.denied("pkg_publish", "window-1", "package_phase")
        self.do("start")
        self.denied("pkg_verify", "window-1", "package_phase")
        prior = self.preview("pkg_resume", "window-1")
        self.do("revoke")
        self.assertEqual(self.apply(prior, "late", 409)["error"], "stale_revision")
        self.denied("pkg_resume", "window-1", "package_revoked")
        self.denied("pkg_publish", "window-1", "package_revoked")

    def test_corruption_cannot_silently_be_replaced_by_the_legacy_model(self):
        self.do("start", "resume", "verify", "publish")
        self.advance("reprobe")
        proposed = self.preview("stage", "G1")
        self.sql("UPDATE lab_package SET data=?", (MUTANT,))
        self.assertEqual(self.apply(proposed, "drift", 409)["error"], "projection_changed")
        self.restart()
        self.assertFalse(self.snapshot()["package"]["intact"])
        self.denied("stage", "G1", "package_drift")
        withdrawn = self.change("pkg_revoke", "window-1")
        self.assertEqual(withdrawn["package"]["status"], "revoked")
        self.assertFalse(withdrawn["package"]["intact"])
        self.assertEqual(self.sql("SELECT data FROM lab_package"), [(MUTANT,)])
        self.do("purge")
        self.assertNotIn("rollout", self.snapshot())

    def test_unavailable_grant_does_not_restore_implicit_download(self):
        self.do("start", "cancel")
        self.advance("reprobe")
        self.denied("stage", "G1", "package_required")
        self.change("abort", "G1")
        self.do("start", "resume", "verify", "publish")
        self.change("reprobe", "G1")
        self.assertEqual(self.change("stage", "G1")["rollout"]["phase"], "staged")

    def test_withdrawal_breaks_a_verified_candidate_and_its_old_approval(self):
        self.do("start", "resume", "verify", "publish")
        self.advance("canary")
        previous = self.preview("activate", "G1")
        self.do("revoke")
        self.assertEqual(self.apply(previous, "late", 409)["error"], "stale_revision")
        self.assertNotIn("rollout", self.snapshot())
        self.assertEqual(self.snapshot()["groups"][0]["state"], "drained")
        self.denied("pkg_publish", "window-1", "package_revoked")

    def test_only_current_cache_reaches_the_host_before_activation(self):
        self.do("start", "resume", "verify", "publish")
        self.advance("canary")

        def missing(value):
            result = project(value)
            result.pop("verified_delivery", None)
            return result

        self.restart(missing)
        self.preview("activate", "G1", status=503)
        self.assertEqual(self.snapshot()["rollout"]["phase"], "canary")
        self.restart()
        self.assertEqual(self.change("activate", "G1")["rollout"]["phase"], "active")

    def test_never_accept_a_delivery_echo_in_a_projection(self):
        self.do("start", "resume", "verify", "publish")
        self.advance("reprobe")

        def echo(value):
            supplied = value.get("delivery")
            view = project(value)
            if supplied is not None:
                view["delivery"] = supplied
            return view

        def nested(value):
            supplied = value.get("delivery")
            view = project(value)
            if supplied is not None:
                view["runs"][0]["extra"] = {"held": supplied["held"]}
            return view

        for callback in (echo, nested):
            self.restart(callback)
            self.preview("stage", "G1", status=503)
            self.assertEqual(self.snapshot()["rollout"]["phase"], "probed")

    def test_corrupt_prefix_cannot_resume_and_malformed_reports_never_persist(self):
        for field,value in [("offset",False),("slot","another"),("total",400),("result","valid"),
                            ("chunk",[True]*192),("chunk",[0]*192),("epoch",2),
                            ("model_digest",sha(SOURCE)),("extra",None)]:
            def changed(data):
                normal = project(data)
                return {**normal,field:value} if "catalog" in data else normal
            self.restart(changed)
            self.assertFalse(self.preview("pkg_start","window-1")["allowed"])
        self.restart()
        self.do("start")
        self.sql("UPDATE lab_package SET data=?", (b'A'*192,))
        self.denied("pkg_resume", "window-1", "package_drift")
        self.do("cancel")
        self.assertEqual(self.do("start")["attempt"],4)

    def test_one_byte_change_needs_a_clean_retry(self):
        before = self.do("start", "fault", "verify")
        self.assertEqual(before["status"], "invalid")
        self.assertEqual(before["observed"], sha(MUTANT))
        self.denied("pkg_publish", "window-1", "package_phase")
        replacement = self.do("start", "resume", "verify", "publish")
        self.assertNotEqual(before["attempt"],replacement["attempt"])
        self.assertEqual(replacement["observed"], sha(SOURCE))
        self.denied("pkg_publish", "window-1", "package_phase")
        for table, column in (("lab_history","state"),("lab_previews","preview")):
            for (raw,) in self.sql(f"SELECT {column} FROM {table}"):
                self.assertNotIn("delivery",raw)
                self.assertNotIn("held",raw)
                self.assertNotIn("chunk",raw)

    def test_last_group_withdrawal_warns_and_never_releases_a_lost_peer(self):
        self.do("start", "resume", "verify", "publish")
        self.advance()
        self.change("fail", "N5")
        proposal = self.preview("pkg_revoke", "window-1")
        self.assertIn("暂停接单", proposal["reason"])
        self.apply(proposal,"withdraw")
        after = self.snapshot()
        self.assertEqual((after["ready_groups"],after["pending_gpus"]), (0,32))
        self.denied("pkg_purge","window-1","package_busy")
        self.change("recover","N5")
        self.change("revert","G1")
        self.do("purge")

    def test_second_failed_member_holds_cards_until_all_recover(self):
        self.do("start", "resume", "verify", "publish")
        self.advance()
        for node in ("N1","N2"):
            self.change("fail",node)
        self.do("revoke")
        self.denied("pkg_purge","window-1","package_busy")
        self.assertEqual(self.change("recover","N1")["pending_gpus"],32)
        self.assertEqual(self.change("recover","N2")["pending_gpus"],0)
        self.denied("pkg_purge","window-1","package_busy")
        self.change("revert","G1")
        self.do("purge")
        self.assertEqual(self.snapshot()["ready_groups"],2)


if __name__ == "__main__":
    unittest.main()
