"""Exercise the T001 rehearsal through the private HTTP boundary and read-only CLI."""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parent), *sys.path]):
    from test_factory_http import StatelessGatewayCase
    import token_reports as reports

FIXTURE = json.loads((Path(__file__).parent / "cell-lab/prepare-cases.json").read_text())
ROUTE = reports.PREFIX + "prepare"


def request(**changes):
    return dict(scope="platform", input=dict(token_prepare={**FIXTURE["default"], **changes}))


class PreparationRoute(StatelessGatewayCase):
    def test_reject_before_projection(self):
        for key, values in (
            ("decode_ms", [True, None, -1, 301, 80.0, "80", [], {}]),
            ("hourly_yuan", [False, -1, 10001, 1.0, "0", None]),
            ("storage", ["shared ", "private", False]),
            ("proof", ["production", [], 0]),
            ("case", ["demo", "../", None, ["normal"]]),
            ("tenant", ["beta"]), ("execution_allowed", [True]), ("resource_lease", [False]),
        ):
            for value in values:
                with self.subTest(key=key, value=value):
                    self.api("POST", ROUTE, request(**{key: value}), 400)
        for key in FIXTURE["default"]:
            body = request()
            del body["input"]["token_prepare"][key]
            self.api("POST", ROUTE, body, 400)
        for body in [dict(request(), payload="unexpected"), dict(request(), input=[]),
                     dict(request(), input=dict(request()["input"], token_batch={})), {}]:
            self.api("POST", ROUTE, body, 403 if not body else 400)
        duplicate = json.dumps(request()).replace('"case":', '"case":"future","case":')
        self.api("POST", ROUTE, duplicate.encode(), 400)
        for scope in ["alpha", "tenant", "beta", "alpha-one", None]:
            result = self.api("POST", ROUTE, dict(request(), scope=scope), 403)
            self.assertNotIn("result", result)
            self.assertNotIn("input", result)
        self.project.assert_not_called()

    def test_unavailable_is_not_a_cached_result(self):
        with patch.object(reports.subprocess, "run", side_effect=OSError):
            result = self.api("POST", ROUTE, request(), 503)
        self.assertEqual(result["error"], "token_unavailable")
        self.assertNotIn("result", result)
        self.project.assert_not_called()


@unittest.skipUnless(reports.CELL_BIN.is_file(), "build the frozen cell lab first")
class HostPreparation(StatelessGatewayCase):
    real = True

    def project(self, **kwargs):
        body = request(**kwargs)
        packet = self.api("POST", ROUTE, body)
        self.assertEqual(packet["input"], body["input"])
        self.assertEqual(packet["scope"], body["scope"])
        return packet

    def test_controlled_cases_and_explicit_recovery(self):
        for case, diff in FIXTURE["difference"].items():
            for storage in ("staging", "shared"):
                with self.subTest(case=case, storage=storage):
                    r = self.project(case=case, storage=storage)["result"]
                    self.assertEqual(r["attempt"]["difference"], diff)
                    expected = int(diff in {"none", "prefix", "release"})
                    self.assertEqual(r["attempt"]["unique"], expected)
                    self.assertEqual(r["attempt"]["verified"] is not None, bool(expected))
                    self.assertEqual(r["stage"]["run"], "T001")
        first = self.project()
        self.assertEqual(first, self.project())
        self.assertEqual(first["result"]["attempt"]["verified"]["actual"]["output"], 3600)
        self.assertEqual(first["result"]["windows"]["cheapest"], ["mixed", "mixed", "reuse", "staging", None])

    def test_extremes_and_all_shadow_inputs(self):
        for proof in ("estimated", "fixed", "no_supply", "prefill", "filtered", "no_candidate"):
            for decode, hourly in ((0, 0), (80, 1373), (300, 10000)):
                r = self.project(proof=proof, decode_ms=decode, hourly_yuan=hourly)["result"]
                self.assertFalse(r["execution_allowed"])
                self.assertFalse(r["resource_lease"])
                self.assertEqual(r["decision"]["new_slots"], 0)
                self.assertEqual(r["decision"]["new_prefetch_bytes"], 0)
                if hourly == 0:
                    self.assertEqual(r["windows"]["cheapest"], [None] * 5)

    def test_derived_and_hidden_values_must_also_match(self):
        result = self.project()["result"]
        for path, value in [
            (["execution_allowed"], 0), (["resource_lease"], True), (["stage", "attempt"], True),
            (["stage", "tenant"], "beta"), (["inputs", "case"], "private"),
            (["analysis", "inference_plan_ref"], "0"*64),
            (["attempt", "receipt", "rows", 3, "visible_ms"], 99),
            (["attempt", "unique"], 2), (["attempt", "verified", "actual", "next", 0], 120),
            (["decision", "selected", "shadow"], "G1"), (["decision", "full", "rows", 1, "work_ms"], 41),
            (["decision", "new_slots"], 1), (["windows", "cheapest", 4], "split"),
            (["windows", "methods", 1, "extra_yuan"], -1), (["unknown"], None),
        ]:
            other = json.loads(json.dumps(result))
            target = other
            for key in path[:-1]:
                target = target[key]
            target[path[-1]] = value
            with self.subTest(path=path), patch.object(reports.subprocess, "run",
                    return_value=subprocess.CompletedProcess([], 0, json.dumps(other).encode())):
                error = self.api("POST", ROUTE, request(), 503)
                self.assertNotIn("result", error)
                self.assertNotIn("input", error)

    @unittest.skipUnless(os.environ.get("TACHYCTL"), "supply TACHYCTL for the CLI comparison")
    def test_full_packet_including_refusals_and_zero_price(self):
        for edits in ({}, {"case": "corrupt"}, {"hourly_yuan": 0, "proof": "no_supply"},
                      {"case": "private", "decode_ms": 80, "storage": "shared"}):
            packet = self.project(**edits)
            data = subprocess.check_output(
                [os.environ["TACHYCTL"], "--url", "http://" + self.host, "--json", "lab", "prepare", "-"],
                input=json.dumps(packet["input"]).encode(), timeout=10,
            )
            self.assertEqual(json.loads(data), packet)


if __name__ == "__main__":
    unittest.main()
