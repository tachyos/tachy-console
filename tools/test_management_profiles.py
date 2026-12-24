"""A historical profile never counts as a live run or current readiness."""

import json
import tempfile
import time
import unittest
from copy import deepcopy
from pathlib import Path

from management_import import ingest
from management_observations import snapshot
from management_plan import Problem, save
from management_samples import inspect
from test_management import instance, inventory, observation

END = 1_798_000_000_000


def trial(objective="ttft", end=END):
    plan = inventory()
    plan["instances"] = [instance(), instance(2)]
    tag = plan["instances"][0]["model"]
    config = {
        "revision": "a" * 64,
        "tokenizer": "b" * 64,
        "hardware": "c" * 64,
        "layout": "d" * 64,
        "backend": "e" * 64,
        "weights": "BF16",
        "compute": "BF16",
        "kv": "BF16",
        "workload": "shared",
        "seed": 1,
        "warmup": 12,
        "requests": 3,
        "concurrency": 2,
        "rate_milli": 1500,
        "ttft_us": 120000,
        "tpot_us": 50000,
        "minimum_basis_points": 6600,
    }
    rows = []
    for i, path in enumerate(("A0", "A1", "B3")):
        finish = end - 3000 * (2 - i)
        engines = [observation(finish, j) for j in (1, 2)]
        for eng in engines:
            eng["source"] = "prometheus_file"
            if path == "A0":
                eng["metrics"]["prefix_hits"] = 0
            if path == "B3":
                eng["metrics"].update(output_tokens=300, output_tps=150, tps_per_gpu=18.75)
        start = 100000 - 10000 * i
        clients = [
            {
                "sequence": 0,
                "state": "succeeded",
                "sent_us": 1000,
                "first_generated_us": start + 1000,
                "last_generated_us": start + 51000,
                "delivered": 2,
            },
            {
                "sequence": 1,
                "state": "succeeded",
                "sent_us": 0,
                "first_generated_us": 10000,
                "last_generated_us": 10000,
                "delivered": 1,
            },
            {
                "sequence": 2,
                "state": "cancelled",
                "sent_us": 0,
                "first_generated_us": None,
                "last_generated_us": None,
                "delivered": None,
            },
        ]
        rows.append(
            {
                "pair": 1,
                "path": path,
                "apc": i != 0,
                "external": i == 2,
                "control": deepcopy(config),
                "start_ms": finish - 2000,
                "end_ms": finish,
                "engines": engines,
                "clients": clients,
                "quality_checked": True,
            }
        )
    sample = {
        "schema": "tachy.console.profile.v1",
        "cluster": plan["cluster"],
        "domain": plan["domain"],
        "generation": 1,
        "model": tag,
        "objective": objective,
        "observed_at_ms": end,
        "source": "approved_history",
        "rounds": rows,
    }
    return plan, sample


class Paired(unittest.TestCase):
    def check(self, frame):
        model = next(m for m in self.plan["models"] if m["id"] == frame["model"])
        return inspect(
            frame,
            "latency" if frame["objective"] == "ttft" else "throughput",
            model,
            self.plan,
            END + 100_000,
        )

    def setUp(self):
        self.plan, self.sample = trial()

    def test_nearest_rank_tails_and_tps(self):
        v = self.check(self.sample)
        self.assertEqual(v["state"], "historical")
        group = v["data"]["rounds"][2]
        self.assertEqual(group["a1_delta_ms"], -10)
        self.assertEqual(group["client"]["ttft_ms"], [10, 80, 80])
        self.assertEqual(group["client"]["tpot_ms"], [50, 50, 50])
        self.assertEqual(group["client"]["qualified"], 2)
        self.assertEqual(group["client"]["cancelled"], 1)
        self.assertEqual(group["slo_tps"], 1.5)
        self.assertIsNone(group["a1_delta_tps"])
        self.sample["objective"] = "tps"
        out = self.check(self.sample)["data"]
        self.assertEqual(out["rounds"][2]["output_tps"], 300)
        self.assertEqual(out["rounds"][2]["per_gpu"], 18.75)
        self.assertEqual(out["rounds"][2]["a1_delta_tps"], 60)
        self.assertNotIn("first_generated_us", json.dumps(out))
        self.assertNotIn("a" * 64, json.dumps(out))

    def test_wrong_pair_or_identity(self):
        for error in (
            "source",
            "field",
            "duplicate",
            "clock",
            "deployment",
            "profile",
            "mode",
            "mismatch",
            "sequence",
        ):
            with self.subTest(error=error):
                sample = deepcopy(self.sample)
                row = sample["rounds"][1]
                if error == "source":
                    sample["source"] = "synthetic_offline"
                if error == "field":
                    row["clients"][0]["prompt"] = "x"
                if error == "duplicate":
                    row["engines"][0] = row["engines"][1]
                if error == "clock":
                    row["start_ms"] -= 1500
                if error == "deployment":
                    row["engines"][0]["model"] = "wrong"
                if error == "profile":
                    row["control"]["hardware"] = "9" * 64
                if error == "mode":
                    row["external"] = True
                if error == "mismatch":
                    row["control"]["concurrency"] = 4
                if error == "sequence":
                    row["clients"][1]["sequence"] = 0
                self.assertEqual(self.check(sample)["state"], "rejected")

    def test_partial_windows_and_no_comparison(self):
        for error in (
            "no_a0",
            "no_a1",
            "incomplete",
            "unaligned",
            "counter",
            "quality",
            "native",
            "client",
            "slo",
        ):
            with self.subTest(error=error):
                sample = deepcopy(self.sample)
                row = sample["rounds"][-1]
                if error == "no_a0":
                    sample["rounds"].pop(0)
                if error == "no_a1":
                    sample["rounds"].pop(1)
                if error == "incomplete":
                    row["engines"].pop()
                if error == "unaligned":
                    row["engines"][0]["start_ms"] -= 1
                    row["engines"][0]["end_ms"] -= 1
                if error == "counter":
                    row["engines"][0].update(error="restart", metrics=None, start_ms=0, end_ms=0)
                if error == "quality":
                    row["quality_checked"] = False
                if error == "native":
                    sample["rounds"][0]["engines"][0]["metrics"]["prefix_hits"] = 1
                if error == "client":
                    row["clients"].pop()
                if error == "slo":
                    row["clients"][0]["last_generated_us"] += 1
                group = self.check(sample)["data"]["rounds"][-1]
                self.assertIsNone(group["a1_delta_ms"])
                if error in ("incomplete", "unaligned", "counter"):
                    self.assertIsNone(group["output_tps"])
                if error == "client":
                    self.assertIsNone(group["client"]["qualified"])
                    self.assertIsNone(group["slo_tps"])

    def test_separate_files_and_no_live_fill(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "obs").mkdir()
            save(root / "plan", self.plan)
            for objective, name in (("ttft", "latency"), ("tps", "throughput")):
                sample = dict(self.sample, objective=objective)
                (root / "doc").write_text(json.dumps(sample))
                v = ingest(root / "plan", root / "obs", str(root / "doc"))
                self.assertEqual(v["file"], name + "." + sample["model"] + ".json")
                (root / "doc").write_text(json.dumps(dict(sample, source="demo")))
                with self.assertRaises(Problem):
                    ingest(root / "plan", root / "obs", str(root / "doc"))
            d = snapshot(self.plan, root / "obs", now=max(END, time.time_ns() // 1_000_000))
            model = d["cell"]["profiles"][0]
            self.assertEqual(model["latency"]["state"], "historical")
            self.assertEqual(model["throughput"]["state"], "historical")
            self.assertIsNone(d["observations"]["counts"]["output_tps"])
            self.assertEqual(d["operations"]["state"], "missing")


if __name__ == "__main__":
    unittest.main()
