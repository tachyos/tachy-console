"""Private, temporary files. No serving process, device or existing observations are used."""

import io
import json
import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import cluster
import management
import management_cell as cell
from management_import import ingest, receive
from management_observations import snapshot
from management_plan import Problem, save


class LocalFrames(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.obs = self.root / "samples"
        self.obs.mkdir()
        self.cluster = self.root / "cluster.json"
        self.plan = cluster.proposed("lab", "shared")
        save(self.cluster, self.plan)
        now = time.time_ns() // 1_000_000
        self.now = now
        self.agent = {
            "schema": "tachy.warp.agent.v1",
            "cluster": "lab",
            "domain": "shared",
            "generation": 1,
            "node": "gpu-01",
            "source": "node_agent",
            "observed_at_ms": now - 100,
            "heartbeat": {
                "environment": 1,
                "sequence": 1,
                "expires_ms": now + 30_000,
                "processes": [{"epoch": 1, "cards": [], "state": "running", "instance": None}],
            },
        }
        self.path = self.obs / "agent.gpu-01.json"

    def write(self, value):
        self.path.write_text(json.dumps(value))

    def result(self):
        return snapshot(self.plan, self.obs, now=self.now)

    def test_absent_component_preserves_inventory_with_no_fallback(self):
        with patch.dict(os.environ, {"TACHY_CELL_REPORT_BIN": str(self.root / "absent")}):
            self.write(self.agent)
            value = self.result()
            self.assertEqual(value["totals"]["hosts"], 6)
            self.assertEqual(value["cell"]["state"], "unavailable")
            self.assertEqual(value["cell"]["sources"][0]["state"], "rejected")
            self.assertNotIn("heartbeat", json.dumps(value))
            with self.assertRaises(Problem):
                ingest(self.cluster, self.obs, str(self.path))

    def test_refuse_incorrect_identity_source_extra_fields_and_float(self):
        for change in (
            {"domain": "other"},
            {"node": "gpu-02"},
            {"source": "demo"},
            {"prompt": "hush"},
            {"generation": True},
            {"observed_at_ms": self.now + 50},
            {"heartbeat": dict(self.agent["heartbeat"], environment=1.0)},
        ):
            with self.subTest(change=change):
                self.write(dict(self.agent, **change))
                result = self.result()
                self.assertEqual(result["cell"]["sources"][0]["state"], "rejected")
                self.assertNotIn("hush", json.dumps(result))

    def test_all_sources_have_independent_lifetimes(self):
        self.write(dict(self.agent, heartbeat=dict(self.agent["heartbeat"], expires_ms=self.now)))
        self.assertEqual(self.result()["cell"]["sources"][0]["state"], "stale")

    def test_no_revival(self):
        old = {"at": self.now - 100, "body": self.agent["heartbeat"]}
        next_frame = {"at": self.now, "body": dict(old["body"], sequence=2)}
        self.assertTrue(cell.advances("agent", old, next_frame))
        for frame in (
            old,
            dict(next_frame, at=self.now + 30_000),
            dict(next_frame, body=dict(next_frame["body"], processes=[])),
        ):
            self.assertFalse(cell.advances("agent", old, frame))
        newer = {"at": self.now + 40_000, "body": dict(old["body"], environment=2)}
        self.assertTrue(cell.advances("agent", old, newer))

    @unittest.skipUnless(cell.binary().is_file(), "build tools/cell-report first for component checks")
    def test_pinned_ingest_epoch_and_lost_state(self):
        def send(frame, node="gpu-01"):
            raw = io.BytesIO((json.dumps(frame) + "\n").encode())
            return next(receive(self.cluster, self.obs, "agent", node, raw))["changed"]

        self.assertTrue(send(self.agent))
        self.assertFalse(send(self.agent))
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.result()["cell"]["nodes"][0]["agent"]["state"], "current")
        with self.assertRaises(Problem):
            send(self.agent, "gpu-03")
        with self.assertRaises(Problem):
            send(dict(self.agent, heartbeat=dict(self.agent["heartbeat"], private_address="hush")))
        lost = dict(
            self.agent["heartbeat"], sequence=2, processes=[{"epoch": 1, "cards": [], "state": "lost"}]
        )
        self.assertTrue(send(dict(self.agent, observed_at_ms=self.now - 50, heartbeat=lost)))
        registry = management.Registry(self.cluster, self.obs)
        self.assertEqual(registry.read()["cell"]["nodes"][0]["agent"]["heartbeat"]["sequence"], 2)
        with self.assertRaises(Problem):
            send(
                dict(
                    self.agent,
                    observed_at_ms=self.now,
                    heartbeat=dict(self.agent["heartbeat"], sequence=3),
                )
            )
        self.write(self.agent)
        self.assertEqual(registry.read()["cell"]["sources"][0]["reason"], "revision")

    @unittest.skipUnless(cell.binary().is_file(), "build tools/cell-report first for component checks")
    def test_reject_nested_extra_fields_without_losing_other_sources(self):
        self.write(self.agent)
        member = {
            "schema": "tachy.kv.member.v1",
            "source": "member_observation",
            "generation": 1,
            "node": "kvbox-01",
            "cluster": "lab",
            "domain": "shared",
            "observed_at_ms": self.now,
            "member": {
                "index": 4,
                "weight": 1,
                "owner": "a" * 64,
                "epoch": 11,
                "state": "online",
                "ring": 2,
                "ports": [{"port": 1, "shards": [{"shard": 0, "private": "hush"}]}],
            },
        }
        path = self.obs / "member.kvbox-01.json"
        path.write_text(json.dumps(member))
        result = self.result()["cell"]
        self.assertEqual(result["rejected"], [path.name])
        self.assertEqual(result["nodes"][0]["agent"]["state"], "current")
        self.assertNotIn("hush", json.dumps(result))
        self.assertNotIn("a" * 64, json.dumps(result))
        self.assertEqual([s["sessions"] for s in result["scenarios"]], [54, 108, 150, 198, 216])
        self.assertFalse(result["external_reuse"])


if __name__ == "__main__":
    unittest.main()
