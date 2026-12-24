from __future__ import annotations

from copy import deepcopy
from datetime import datetime, timedelta, timezone
import hashlib
import json
import sys
from pathlib import Path
import unittest
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

import management_evidence as evidence
import cluster
from management_observations import snapshot
from management_plan import save


def digest(value):
    raw = json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def message(*, now_ms=1_735_000_000_000, event_kind="consume", source="tachy-infer"):
    observed = now_ms - 100
    body = {
        "event_id": "event-001", "event_kind": event_kind, "state": "consumed" if event_kind == "consume" else "accepted",
        "source": {"tachy-infer": "infer", "warp-runtime": "warp"}[source], "scope": "inference",
        "subject": {"kind": "rank", "id": "rank-03", "instance": "flash-b"}, "source_revision": "rev-001",
        "generation": 3, "observed_at_ms": observed, "fact_expires_at_ms": now_ms + 60_000,
        "quality": "observed", "attempt": "attempt-001", "previous_event": None,
        "run_id": "run-001", "attempt_id": "attempt-001", "rank": 3, "tokens": 24576,
    }
    body["event_sha256"] = digest(body)
    issued = datetime.fromtimestamp((now_ms - 500) / 1000, tz=timezone.utc).isoformat().replace("+00:00", "Z")
    expires = datetime.fromtimestamp((now_ms + 30_000) / 1000, tz=timezone.utc).isoformat().replace("+00:00", "Z")
    return {
        "schema": evidence.SCHEMA, "schema_version": evidence.VERSION, "message_type": evidence.MESSAGE_TYPE,
        "message_id": "message-001", "correlation_id": "corr-001", "run_id": "run-001", "attempt_id": "attempt-001",
        "deployment_epoch": 3, "environment_epoch": 7, "sequence": 1,
        "source": {"owner": source, "instance_id": "infer-01"},
        "destination": {"owner": "tachy-console", "instance_id": "console"},
        "tenant_scope": {"tenant": "factory"}, "layout_fingerprint": "layout-001", "issued_at": issued,
        "expires_at": expires, "idempotency_key": "run-001/attempt-001/001", "body_sha256": digest(body),
        "body": body, "signature": {"algorithm": "ed25519", "key_id": "test-key", "value": "redacted"},
    }


class Evidence(unittest.TestCase):
    now = 1_735_000_000_000

    def test_valid_consume_projects_without_permission(self):
        result = evidence.read(json.dumps([message(now_ms=self.now)]).encode(), now_ms=self.now)
        self.assertEqual(result["state"], "current")
        self.assertEqual(result["events"][0]["event_kind"], "consume")
        self.assertFalse(result["execution_allowed"])

    def test_digest_and_unknown_fields_rejected(self):
        bad = message(now_ms=self.now)
        bad["body"]["tokens"] = 1
        self.assertEqual(evidence.read(json.dumps([bad]).encode(), now_ms=self.now)["reasons"], ["body_digest"])
        bad = message(now_ms=self.now)
        bad["unexpected"] = True
        self.assertEqual(evidence.read(json.dumps([bad]).encode(), now_ms=self.now)["reasons"], ["unknown_field"])
        bad = message(now_ms=self.now)
        bad["extensions"] = {"unsafe": {}}
        self.assertEqual(evidence.read(json.dumps([bad]).encode(), now_ms=self.now)["reasons"], ["extensions"])

    def test_unregistered_loom_owner_rejected(self):
        bad = message(now_ms=self.now, source="tachy-infer")
        bad["source"] = {"owner": "loom-orchestrator", "instance_id": "loom"}
        self.assertEqual(evidence.read(json.dumps([bad]).encode(), now_ms=self.now)["reasons"], ["owner"])

    def test_stale_and_future_fact_are_visible(self):
        stale = message(now_ms=self.now)
        stale["body"]["fact_expires_at_ms"] = self.now - 1
        stale["body"]["event_sha256"] = digest({k: v for k, v in stale["body"].items() if k != "event_sha256"})
        stale["body_sha256"] = digest(stale["body"])
        result = evidence.read(json.dumps([stale]).encode(), now_ms=self.now)
        self.assertEqual(result["state"], "stale")
        future = message(now_ms=self.now)
        future["body"]["observed_at_ms"] = self.now + 1
        future["body"]["fact_expires_at_ms"] = self.now + 60_000
        future["body"]["event_sha256"] = digest({k: v for k, v in future["body"].items() if k != "event_sha256"})
        future["body_sha256"] = digest(future["body"])
        self.assertEqual(evidence.read(json.dumps([future]).encode(), now_ms=self.now)["state"], "future")

    def test_nullable_release_counters_remain_unknown(self):
        release = message(now_ms=self.now, event_kind="release", source="warp-runtime")
        release["body"]["state"] = "released"
        release["body"]["tokens"] = None
        release["body"]["bytes"] = None
        release["body"]["event_sha256"] = digest({k: v for k, v in release["body"].items() if k != "event_sha256"})
        release["body_sha256"] = digest(release["body"])
        result = evidence.read(json.dumps([release]).encode(), now_ms=self.now)
        self.assertEqual(result["state"], "current")
        self.assertIsNone(result["events"][0]["tokens"])

    def test_attempt_and_sequence_conflicts_are_rejected(self):
        bad = message(now_ms=self.now)
        bad["body"]["attempt"] = "other-attempt"
        bad["body"]["event_sha256"] = digest({k: v for k, v in bad["body"].items() if k != "event_sha256"})
        bad["body_sha256"] = digest(bad["body"])
        self.assertEqual(evidence.read(json.dumps([bad]).encode(), now_ms=self.now)["reasons"], ["attempt_mismatch"])
        first = message(now_ms=self.now)
        second = deepcopy(first)
        second["message_id"] = "message-002"
        second["idempotency_key"] = "run-001/attempt-001/002"
        second["sequence"] = 1
        second["body"]["event_id"] = "event-002"
        second["body"]["previous_event"] = "event-001"
        second["body"]["event_sha256"] = digest({k: v for k, v in second["body"].items() if k != "event_sha256"})
        second["body_sha256"] = digest(second["body"])
        result = evidence.read(json.dumps([first, second]).encode(), now_ms=self.now)
        self.assertIn("sequence_rollback", result["reasons"])

    def test_management_snapshot_exposes_evidence_without_authorizing_execution(self):
        plan = cluster.proposed("local-compute", "local-kv")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cluster_path = root / "cluster.json"
            observations = root / "obs"
            observations.mkdir()
            save(cluster_path, plan)
            (observations / "evidence.json").write_text(json.dumps([message(now_ms=self.now)]))
            result = snapshot(plan, observations, now=self.now)
        self.assertEqual(result["observations"]["evidence"]["state"], "current")
        self.assertEqual(result["execution_evidence"]["accepted_messages"], 1)
        self.assertFalse(result["execution_allowed"])
        self.assertFalse(result["readiness"]["execution_allowed"])


if __name__ == "__main__":
    unittest.main()
