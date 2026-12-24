"""Independent display contract for the local, synthetic Host reports."""
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import probe_report
else:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import probe_report


def report(n=2, seconds=20):
    width = min(4, n)
    groups = n // width
    launched = n + width
    start = datetime(2026, 12, 1, tzinfo=timezone.utc) + timedelta(minutes=n)
    elapsed = 1000 * seconds + 20
    pulses = n * (2 + (seconds * 4 or 10)) + 1
    frames = launched * 3 + pulses + 100 * width + 6
    workers = []
    for i in range(launched):
        node = i % n + 1
        blocks = 40 if i < width else 100 if i < n else 60
        samples = (5, 12, 7) if seconds else (2, 4, 2)
        workers.append(dict(node=node, generation=i + 1, group=(node - 1) // width + 1,
                            requests=blocks // groups, peak_rss_kib=2500,
                            rss_samples=samples[0 if i < width else 1 if i < n else 2],
                            phase="released", exit_code=0))
    return dict(schema="tachy.host.process.v1", scope="local_pipes_orderly_restart", synthetic=True,
                untested=["console_workload", "crash_recovery", "network", "gpu", "inference"],
                status="pass", error=None, errors=0, binary_sha256="a" * 64,
                nodes=n, group_width=width, groups=groups, previous_nodes={2: None, 8: 2, 16: 8}[n],
                started_utc=start.isoformat(timespec="milliseconds"),
                ended_utc=(start + timedelta(milliseconds=elapsed)).isoformat(timespec="milliseconds"),
                elapsed_ms=elapsed, steady_seconds=seconds, workload_ms=elapsed - 10,
                throttle_ms=seconds * 980, burst_requests=80 if seconds else 100,
                paced_requests=20 if seconds else 0, scheduled_ticks=seconds * 4, max_tick_lag_ms=1 if seconds else 0,
                heartbeat_samples=pulses, heartbeat_max_ms=3, old_reply_rejected=True,
                limits=dict(heartbeat_ms=1000, rss_kib_exclusive=131072, swap_growth_mib=64),
                sent=frames, received=frames, peak_backlog=n, backlog=0, completed=100,
                rejections=dict(wrong_phase=1, wrong_node=1, out_of_order=1, duplicate=1, bad_request=1, stale=1),
                started=launched, reaped=launched, request_replies=width * 100, workers=workers,
                swap_start_mib=100, swap_end_mib=99, swap_peak_mib=102, swap_delta_mib=-1, swap_growth_mib=2,
                memory_pressure="normal", host_samples=14 if seconds else 6,
                peak_node_rss_kib=2500, rss_samples=n * (12 if seconds else 4),
                cpu_samples=launched, worker_cpu_ms=elapsed / 100, worker_cpu_pct_one_core=1,
                controller_cpu_ms=elapsed / 200, controller_cpu_pct_one_core=0.5)


class ReportTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        env = patch.dict(os.environ, {"TACHY_FACTORY_PROBES": temp.name})
        env.start()
        self.addCleanup(env.stop)

    def write(self, n, data):
        path = self.root / f"host-{n}.json"
        path.write_text(json.dumps(data))
        return path

    def invalid(self):
        self.assertEqual(probe_report.summary(), {"status": "invalid", "items": []})

    def test_unconfigured_and_empty_have_no_observations(self):
        self.assertEqual(probe_report.summary(), {"status": "absent", "items": []})
        self.write(2, report())
        del os.environ["TACHY_FACTORY_PROBES"]
        self.assertEqual(probe_report.summary(), {"status": "absent", "items": []})

    def test_ordered_prefix_only_exposes_display_fields(self):
        for n in (2, 8, 16):
            self.write(n, report(n))
            out = probe_report.summary()
            self.assertEqual(out["status"], "recorded")
            self.assertEqual([row["nodes"] for row in out["items"]], [i for i in (2, 8, 16) if i <= n])
            self.assertEqual(set(out["items"][-1]), set("""
                nodes steady_seconds completed request_replies started reaped heartbeat_samples heartbeat_max_ms
                max_tick_lag_ms peak_node_rss_kib memory_pressure swap_growth_mib worker_cpu_pct_one_core
                backlog ended_utc status""".split()))
            self.assertEqual(out["items"][-1]["status"], "pass")

    def test_gap_build_clock_and_previous_budget_are_checked(self):
        self.write(8, report(8))
        self.invalid()
        self.write(2, report())
        earlier = report()
        for bad in [report(8, 21), {**report(8), "previous_nodes": 16},
                    {**report(8), "binary_sha256": "f" * 64},
                    {**report(8), "started_utc": earlier["started_utc"], "ended_utc": earlier["ended_utc"]}]:
            self.write(8, bad)
            self.invalid()
        self.write(8, report(8, 0))
        self.assertEqual(probe_report.summary()["status"], "recorded")
        self.write(16, report(16, 0))
        (self.root / "host-8.json").unlink()
        self.invalid()

    def test_corrupt_or_nonfinite_facts_never_appear_as_success(self):
        for field, value in [("completed", 99), ("started", 2), ("elapsed_ms", 99),
                             ("ended_utc", "2026-01-01"), ("synthetic", 1), ("nodes", 2.0),
                             ("schema", "other"), ("heartbeat_max_ms", float("nan")),
                             ("max_tick_lag_ms", float("inf")), ("error", "bad"),
                             ("heartbeat_samples", 10), ("steady_seconds", True), ("cpu_samples", 33),
                             ("peak_node_rss_kib", 999), ("worker_cpu_pct_one_core", 9),
                             ("backlog", -1), ("old_reply_rejected", False), ("swap_growth_mib", 0),
                             ("memory_pressure", "warning"), ("request_replies", 201),
                             ("status", "unknown"), ("status", "success")]:
            with self.subTest(field=field, value=value):
                self.write(2, {**report(), field: value})
                self.invalid()
        for field, value in [("generation", 1), ("node", 2), ("requests", 39),
                             ("exit_code", False), ("phase", "active")]:
            data = report()
            data["workers"][2][field] = value
            self.write(2, data)
            self.invalid()

    def test_unknown_or_failure_stops_the_chain(self):
        for status, pressure in [("unknown", None), ("fail", "critical")]:
            self.write(2, {**report(), "memory_pressure": pressure, "status": status})
            out = probe_report.summary()
            self.assertEqual(out["status"], "recorded")
            self.assertEqual(out["items"][0]["status"], status)
            self.write(8, report(8))
            self.invalid()
            (self.root / "host-8.json").unlink()

    def test_missing_metrics_are_visible_only_as_unknown(self):
        data = report()
        data.update(status="unknown", worker_cpu_ms=None, worker_cpu_pct_one_core=None, cpu_samples=3,
                    swap_peak_mib=None, swap_growth_mib=None)
        self.write(2, data)
        item = probe_report.summary()["items"][0]
        self.assertEqual(item["status"], "unknown")
        self.assertIsNone(item["worker_cpu_pct_one_core"])
        self.assertIsNone(item["swap_growth_mib"])
        self.write(2, {**data, "status": "pass"})
        self.invalid()

    def test_aborted_window_cannot_report_more_responses_than_frames(self):
        data = report()
        data.update(status="fail", error="exit_status", errors=1)
        data["workers"][-1]["exit_code"] = 1
        self.write(2, data)
        item = probe_report.summary()["items"][0]
        self.assertEqual(item["status"], "fail")
        self.assertNotIn("error", item)
        self.write(2, {**data, "sent": 0, "received": 0})
        self.invalid()

    def test_read_only_regular_bounded_json(self):
        path = self.write(2, report())
        for text in ("{", " " * 65537 + json.dumps(report()), '{"nodes":2,' + json.dumps(report())[1:]):
            path.write_text(text)
            self.invalid()
        path.unlink()
        target = self.write(4, report())
        path.symlink_to(target)
        self.invalid()
        path.unlink()
        os.mkfifo(path)
        self.invalid()


if __name__ == "__main__":
    unittest.main()
