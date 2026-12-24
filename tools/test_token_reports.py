"""HTTP and projection checks. The journal must stay unopened, even on a failed read."""
import json
from copy import deepcopy
from pathlib import Path
import sys
import unittest
from subprocess import CompletedProcess
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parent), *sys.path]):
    from test_factory_http import StatelessGatewayCase, gateway
    import token_reports as reports

COST = dict(schema="tachy.token.cost.v1", environment="demo", qualified_tps=10000, input_ratio="10",
            hit_percent="80", purchase=dict(kind="rental", rent="12", other="16"), price=dict(kind="A"))
PRODUCTION = dict(schema=COST["schema"], environment="production")
FLOW = dict(token_delivery="retry2", case="ready", quality="late")
ALLOCATION = dict(token_allocation="hour-v1", hourly_cents=1200, alpha_weight=2, beta_weight=1,
                  repeat=False, supply="ready")
BILLING = dict(schema="tachy.token.billing.v1",
               usage=dict(input=10000000, read=8000000, write=1000000, output=1000000),
               rates=dict(normal=200, hit=4, write=400, output=800), write_mode="exclusive", context=32768,
               batch=False, boundary=30, commitment=0, revision=1, repeat=False)


def modified(obj, path, value):
    new = deepcopy(obj)
    item = new
    for part in path[:-1]:
        item = item[part]
    item[path[-1]] = value
    return new


class Reports(StatelessGatewayCase):
    def query(self, name, config, status=200, scope="platform"):
        result = self.api("POST", reports.PREFIX + name, dict(scope=scope, input=config), status)
        if status == 200:
            self.assertEqual(result["scope"], "platform")
            self.assertEqual(result["input"], config)
            return result["result"]
        self.assertNotIn("result", result)
        self.assertNotIn("input", result)

    def test_reject_before_compute(self):
        for kind, src in (("cost", COST), ("delivery", FLOW), ("allocation", ALLOCATION), ("billing", BILLING)):
            for scope in ["alpha", "beta", "alpha-one", "", None]:
                self.query(kind, src, 403, scope)
        self.query("cost", dict(PRODUCTION, purchase=COST["purchase"]), 400)
        self.query("delivery", dict(FLOW, case="missing"), 400)
        self.query("delivery", dict(FLOW, amount="0"), 400)
        for bad in [dict(ALLOCATION, alpha_weight=True), dict(ALLOCATION, supply="unknown"),
                    dict(ALLOCATION, repeat=1), {k: v for k, v in ALLOCATION.items() if k != "beta_weight"}]:
            self.query("allocation", bad, 400)
        for bad in [dict(BILLING, context=32769, batch=True), dict(BILLING, repeat=True),
                    dict(BILLING, usage=dict(BILLING["usage"], read=9000001)),
                    dict(BILLING, revision=True), dict(BILLING, rates=dict(BILLING["rates"], write=400.0))]:
            self.query("billing", bad, 400)
        raw = json.dumps(dict(scope="platform", input=COST)).encode().replace(b"10000", b"-0")
        self.api("POST", reports.PREFIX + "cost", raw, 400)
        self.project.assert_not_called()


@unittest.skipUnless(gateway.RUST_BIN.is_file() and reports.COST_BIN.is_file(),
                     "build the two release lab projections for HTTP integration")
class RealReports(Reports):
    real = True

    def test_reject_before_compute(self):
        with patch.object(gateway, "project") as self.project, patch("subprocess.run") as cost:
            super().test_reject_before_compute()
            cost.assert_not_called()

    def test_real_replays_never_seed_or_mutate(self):
        for name, src in (("cost", COST), ("cost", PRODUCTION), ("delivery", FLOW)):
            result = self.query(name, src)
            self.assertEqual(result, self.query(name, src))
            if src == PRODUCTION:
                self.assertIsNone(result["inputs"])
                self.assertIsNone(result["cost"])
                self.assertIsNone(result["quotes"])
                self.assertIs(result["synthetic"], False)
        self.query("cost", dict(COST, purchase=dict(COST["purchase"], electricity="0")), 400)
        self.query("cost", dict(COST, qualified_tps=True), 400)

    def test_amount_and_shape_mismatches_do_not_leak(self):
        source = self.query("cost", COST)
        for path, value in [
                (("quotes",), ["A"]), (("quotes",), True), (("quotes", "A", "breakeven"), 9018),
                (("quotes", "B", "quote"), "443.52"), (("quotes", "A", "delta"), "0.00"),
                (("unit",), "11.12"), (("cards",), 32.0), (("window_seconds",), 3600.0),
                (("parts", "rounding"), "-0.00"), (("inputs", "price", "kind"), "B")]:
            raw = json.dumps(modified(source, path, value)).encode()
            with self.subTest(path=path, value=value), patch(
                    "subprocess.run", return_value=CompletedProcess([], 0, raw)):
                self.query("cost", COST, 503)
        self.assertEqual(self.query("cost", COST), source)

    def test_validate_every_checkpoint_and_original_attempt(self):
        source = self.query("delivery", FLOW)
        for path, value in [
                (("trace", 1, "groups", 0, "ready_members"), 999),
                (("trace", 1, "groups", 0, "free_slots"), 2),
                (("trace", 1, "deliveries"), 1), (("trace", 1, "device_ms"), 32),
                (("trace", 1, "device_ms"), 7041), (("trace",), source["trace"][1:]),
                (("requests", 0, "attempts", 0, "revision"), True),
                (("requests", 0, "attempts", 1, "revision"), 4),
                (("requests", 0, "attempts", 1, "supply", "consumed_tokens"), 44),
                (("requests", 0, "tenant"), "beta"), (("requests", 0, "next_window_tokens"), 89),
                (("requests", 0, "model"), "unknown"), (("requests", 0, "deliveries"), 2)]:
            with self.subTest(path=path), patch.object(gateway, "project", return_value=modified(source, path, value)):
                self.query("delivery", FLOW, 503)
        self.assertEqual(self.query("delivery", FLOW), source)

    def test_shared_charges_cannot_migrate_between_projects(self):
        s = self.query("allocation", ALLOCATION)
        self.assertEqual(s["totals"]["alpha"], 700)
        no_weight = dict(ALLOCATION, beta_weight=None, repeat=True)
        missing = self.query("allocation", no_weight)
        self.assertEqual(missing["totals"]["unallocated"], 600)
        self.assertEqual(missing["totals"]["duplicates"], 1)
        for path, value in [(("supply", "consumed_tokens"), 0), (("supply", "released"), False),
                            (("segments", 1, "alpha"), 299), (("totals", "alpha"), 300),
                            (("cash_savings",), 0), (("totals", "busy_minutes"), 46)]:
            with self.subTest(path=path), patch.object(gateway, "project", return_value=modified(s, path, value)):
                self.query("allocation", ALLOCATION, 503)
        self.assertEqual(self.query("allocation", ALLOCATION), s)

    @unittest.skipUnless(reports.BILLING_BIN.is_file(), "build tachy-billing-projection")
    def test_quote_rounding_and_historical_statement_reconcile_before_display(self):
        first = self.query("billing", BILLING)
        latest = dict(BILLING, revision=5, repeat=True)
        report = self.query("billing", latest)
        self.assertEqual(report["history"][:1], first["history"])
        self.assertIsNone(first["history"][0]["settled"])
        self.assertEqual(report["history"][-1]["margin"], -40352)
        for path, value in [(("quote", "total"), 1433), (("sales", 0, "plan"), "B"),
                            (("history", 0, "cash"), 0), (("history", 1, "cost"), 44500),
                            (("history", 3, "refund"), 400), (("history", 4, "cash"), 1448),
                            (("history",), report["history"][1:]), (("supplier_device_hours",), 0)]:
            raw = json.dumps(modified(report, path, value)).encode()
            with self.subTest(path=path), patch("subprocess.run", return_value=CompletedProcess([], 0, raw)):
                self.query("billing", latest, 503)
        self.assertEqual(self.query("billing", latest), report)


if __name__ == "__main__":
    unittest.main()
