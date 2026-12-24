"""An independently authored operator handoff. No cluster calls or sample loads in the UI."""
from copy import deepcopy
import io
import json
from pathlib import Path
import sys
import tempfile
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from cluster import proposed
from management import Registry
from management_import import ingest, receive
from management_observations import snapshot
from management_plan import Problem, save


def documents(now):
    plan = proposed("case-c", "case-d")
    plan["instances"] = [dict(id="one", node="gpu-01", engine="0", model="GLM-5.3", tp=8,
                              pp=1, allocations=[dict(node="gpu-01", cards=list(range(8)))])]
    first = now - 10_000
    done = dict(id="request17", kind="token", project="main", model="GLM-5.3", instance="one",
                state="succeeded", submitted_ms=first, started_ms=first+150, first_token_ms=first+400,
                finished_ms=first+1300, input_tokens=1000, output_tokens=60, delivered_tokens=54,
                qualified_tokens=51)
    other = dict(done, id="task3", kind="agent", state="queued", project="tools", submitted_ms=first+50,
                 model=None, instance=None, started_ms=None, first_token_ms=None, finished_ms=None,
                 input_tokens=None, output_tokens=None, delivered_tokens=None, qualified_tokens=None)
    failed = dict(done, id="request18", state="failed", delivered_tokens=None, qualified_tokens=None)
    req = dict(id="p1", project="main", action="drain", target="gpu-01", requested_by="duty",
               submitted_ms=first, expires_ms=now+60000, decision="approved",
               reviewed_by="duty2", reviewed_ms=first+800)
    ticket = dict(req, id="p2", decision="pending", reviewed_by=None, reviewed_ms=None)
    log = [dict(id="event1", action="submit", target="request17", actor="caller", at_ms=first),
           dict(id="event2", action="approve", target="p1", actor="duty2", at_ms=first+800),
           dict(id="event3", action="finish", target="request17", actor="worker", at_ms=first+1300)]
    records = dict(schema="tachy.console.operations.v1", cluster=plan["cluster"], domain=plan["domain"],
                   generation=1, revision=7, issuer="operations", window_start_ms=first, observed_at_ms=now,
                   tenants=[{"id": "client"}], projects=[dict(id="main", tenant="client", gpu_quota=8),
                                                        dict(id="tools", tenant="client", gpu_quota=None)],
                   runs=[done, other, failed], proposals=[req, ticket], events=log)
    return plan, records


class OperatorTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.path = self.root / "cluster.json"
        self.obs = self.root / "obs"
        self.obs.mkdir()
        self.now = time.time_ns() // 1_000_000 - 1000
        self.plan, self.data = documents(self.now)
        save(self.path, self.plan)
        self.file = self.obs / "operations.json"

    def send(self, doc):
        f = self.root / "incoming"
        f.write_text(json.dumps(doc))
        return ingest(self.path, self.obs, str(f))

    def read(self, now=None):
        return snapshot(self.plan, self.obs, now=now or self.now)

    def test_empty_current_history_and_old_generation(self):
        self.assertEqual(self.read()["operations"]["state"], "missing")
        self.assertEqual(self.send(self.data)["file"], "operations.json")
        self.assertFalse(self.send(self.data)["changed"])
        ready = self.read()
        self.assertEqual(ready["operations"]["data"], self.data)
        self.assertEqual(ready["operations"]["state"], "current")
        self.assertIsNone(ready["observations"]["counts"]["output_tps"])
        self.assertEqual(self.read(self.now+60_001)["operations"]["state"], "historical")
        self.plan["generation"] += 1
        self.assertEqual(self.read()["operations"]["reason"], "generation")

    def test_operator_corrections_do_not_restore_old_data(self):
        self.send(self.data)
        registry = Registry(self.path, self.obs)
        self.assertEqual(registry.read()["operations"]["state"], "current")
        amended = deepcopy(self.data)
        amended["revision"] += 1
        amended["runs"][0]["qualified_tokens"] = 50
        self.assertTrue(self.send(amended)["changed"])
        self.assertEqual(registry.read()["operations"]["data"], amended)
        for record in (self.data, dict(self.data, revision=8), dict(amended, issuer="someone"),
                       dict(amended, revision=9, observed_at_ms=self.now-1)):
            with self.assertRaises(Problem):
                self.send(record)
        self.file.write_text(json.dumps(self.data))
        self.assertEqual(registry.read()["operations"]["state"], "rejected")
        self.file.write_text(json.dumps(amended))
        self.assertEqual(registry.read()["operations"]["state"], "current")

    def test_one_invalid_reference_or_value_rejects_the_entire_file(self):
        for key, index, field, value in [
            ("projects", 0, "tenant", "missing"), ("projects", 1, "id", "MAIN"),
            ("runs", 0, "instance", "unknown"), ("runs", 0, "model", "GLM-5.3-Flash"),
            ("runs", 0, "started_ms", self.now), ("runs", 0, "project", "not-listed"),
            ("runs", 0, "state", "queued"), ("runs", 1, "delivered_tokens", 0),
            ("runs", 2, "qualified_tokens", 1), ("runs", 0, "delivered_tokens", 61),
            ("runs", 0, "qualified_tokens", 55), ("runs", 0, "input_tokens", True),
            ("runs", 0, "prompt", "private-raw"), ("tenants", 0, "id", "192.0.2.1"),
            ("proposals", 0, "reviewed_by", "duty"), ("proposals", 0, "decision", "pending"),
            ("proposals", 1, "action", "shell"), ("proposals", 1, "target", "unknown"),
            ("proposals", 0, "expires_ms", self.now-9900), ("events", 0, "actor", "A/B"),
            ("events", 1, "actor", "duty"), ("events", 1, "at_ms", self.now),
            ("events", 1, "action", "reject"), ("events", 2, "target", "task3"),
        ]:
            with self.subTest(key=key, field=field, value=value):
                other = deepcopy(self.data)
                other[key][index][field] = value
                self.file.write_text(json.dumps(other))
                result = self.read()["operations"]
                self.assertEqual(result["state"], "rejected")
                self.assertNotIn("data", result)
                self.assertNotIn("private", json.dumps(result))

    def test_only_emitted_events_can_be_replayed(self):
        self.send(dict(self.data, events=[]))
        self.assertEqual(self.read()["operations"]["data"]["events"], [])
        for field in ("events", "runs", "projects", "tenants", "proposals"):
            bad = deepcopy(self.data)
            bad[field].append(dict(bad[field][0]))
            self.file.write_text(json.dumps(bad))
            self.assertEqual(self.read()["operations"]["state"], "rejected", field)

    def test_output_before_start_same_millisecond_order_and_typed_replay(self):
        for state in ("queued", "failed", "cancelled"):
            bad = deepcopy(self.data)
            bad["runs"][1].update(state=state, output_tokens=1,
                                  finished_ms=None if state == "queued" else self.now)
            with self.assertRaises(Problem):
                self.send(bad)
        same = deepcopy(self.data)
        stamp = same["window_start_ms"]
        same["runs"][0].update(started_ms=stamp, first_token_ms=stamp, finished_ms=stamp)
        same["proposals"][0].update(id="request17", reviewed_ms=stamp)
        for e in same["events"]:
            e.update(at_ms=stamp, target="request17")
        same["events"].insert(1, dict(id="event4", action="propose", target="request17",
                                      actor="duty", at_ms=stamp))
        for a, b in ((0, 3), (1, 2)):
            wrong = deepcopy(same)
            rows = wrong["events"]
            rows[a], rows[b] = rows[b], rows[a]
            with self.assertRaises(Problem):
                self.send(wrong)
        self.assertTrue(self.send(same)["changed"])
        same["projects"][0]["gpu_quota"] = 1
        same["revision"] = 8
        self.assertTrue(self.send(same)["changed"])
        self.assertFalse(self.send(dict(reversed(list(same.items()))))["changed"])
        for wrong_type in (True, 1.0):
            bad = deepcopy(same)
            bad["projects"][0]["gpu_quota"] = wrong_type
            self.file.write_text(json.dumps(bad))
            self.assertEqual(self.read()["operations"]["state"], "rejected")
            with self.assertRaises(Problem):
                self.send(same)

    def test_single_linux_link_with_errors(self):
        link = dict(schema="tachy.warp.link.v1", cluster="case-c", domain="case-d", generation=1,
                    node="gpu-01", role="nodev", start_ms=self.now-2000, end_ms=self.now,
                    observed_at_ms=self.now, up=True, speed_mbps=25000,
                    rx_bytes=250000000, tx_bytes=0, rx_errors=1, tx_errors=0, rx_dropped=0, tx_dropped=0)
        error = {k:link[k] for k in ("schema", "node", "role", "domain", "cluster", "generation")}
        error.update(observed_at_ms=self.now+1, error="window")
        stream = io.BytesIO("".join(json.dumps(d)+"\n" for d in (link, error)).encode())
        rows = receive(self.path, self.obs, "link", "gpu-01", stream)
        self.assertEqual(next(rows)["file"], "link.gpu-01.json")
        self.assertEqual(self.read()["observations"]["hosts"][0]["link"]["data"], link)
        self.assertEqual(next(rows)["state"], "error")
        self.assertNotIn("data", self.read(self.now+2)["observations"]["hosts"][0]["link"])
        for replacement in ({"up":1}, {"observed_at_ms":self.now+1}, {"end_ms":0},
                            {"speed_mbps":0}, {"rx_bytes":-1}, {"interface":"private-raw"}):
            (self.obs / "link.gpu-01.json").write_text(json.dumps({**link, **replacement}))
            self.assertEqual(self.read()["observations"]["hosts"][0]["link"]["state"], "rejected")


if __name__ == "__main__":
    unittest.main()
