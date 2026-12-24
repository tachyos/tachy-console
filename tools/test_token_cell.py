"""Exercise preparation, admission and member routes without a journal."""
from copy import deepcopy
import json
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

with patch.object(sys, "path", [str(Path(__file__).resolve().parent), *sys.path]):
    from test_factory_http import StatelessGatewayCase
    import token_reports as reports

CONFIG = dict(slot_ms=80, local_ms=110, rate_kib_ms=1, busy_kib=17, resident_ranks=2, fresh=True)
GRAVITY = dict(token_gravity=CONFIG)
CELL = dict(token_cell="unmetered")
WINDOW = json.loads((Path(__file__).parent / "cell-lab/window-cases.json").read_text())


BATCH = json.loads((Path(__file__).parent / "cell-lab/batch-cases.json").read_text())
STREAM = json.loads((Path(__file__).parent / "cell-lab/stream-cases.json").read_text())
WORK = json.loads((Path(__file__).parent / "cell-lab/work-cases.json").read_text())
READY = json.loads((Path(__file__).parent / "cell-lab/ready-cases.json").read_text())


def comparison():
    # 17 + 48 exceeds the speculative limit. Two resident shards leave room for 24.
    rows = []
    for policy, group, times, start, extra, copy, reason, count in (
        ("A", "G1", [110, 120, 140, 180], 180, 100, 48, "on_demand", 1),
        ("B", "G2", [0, 0, 0, 0], 110, 0, 0, "local", 2),
        ("C", "G1", [110, 120, 140, 180], 180, 100, 48, "protected", 1),
        ("D", "G1", [0, 0, 36, 76], 80, 0, 24, "overlap", 1),
        ("E", "G1", [0, 0, 36, 76], 80, 0, 24, "overlap", 2),
        ("F", "G1", [0, 0, 36, 76], 80, 0, 24, "overlap", 1),
    ):
        rows.append(dict(policy=policy, group=group, slot_ms=110 if group == "G2" else 80,
                         visible_ms=times, start_ms=start, extra_ms=extra, copy_kib=copy,
                         reason=reason, preload=reason == "overlap", evaluated=count))
    return dict(schema="tachy.token.gravity.v1", synthetic=True, source="projection",
                execution_allowed=False, resource_lease=False, inputs=CONFIG.copy(), rows=rows)


def unmetered():
    return dict(
        schema="tachy.token.cell.v1", synthetic=True, source="host-process",
        execution_allowed=False, resource_lease=False, case="unmetered", slot_ms=80,
        scope=["C1", "G1", 1, "alpha", "alpha-one", "T001", 1, 2, "host-window-sum-2-v1", "u8-v1"],
        processes=dict(spawned=4, distinct=4, reaped=4), reference_output=[87, 131, 218],
        checks=dict(committed=True, first_open=True, ready=True, held_at_cancel=False,
                    held_at_110=False, cleanup_ms=110, free_with_beta=1,
                    egress_before_bytes=49152, egress_after_bytes=0),
        totals=dict(first_active=4, active=4, visible=4, starts=1, start_ms=100, extra_ms=20,
                    copied_bytes=49152, unread_bytes=0, readers=12, logical_input=45,
                    exact_reuse=None, prefill=None, output=3, beta_held=True,
                    pending_devices=0, first_difference="usage_gap"),
        members=[dict(node=node, prepared=True, active=True, visible_ms=t, copied_bytes=12288,
                      unread_bytes=0, readers=3, released=True)
                 for node, t in enumerate([30, 40, 60, 100], 1)],
    )


class Routes(StatelessGatewayCase):
    def tearDown(self):
        super().tearDown()
        self.project.assert_not_called()

    def query(self, kind, src, status=200, scope="platform"):
        result = self.api("POST", reports.PREFIX + kind, dict(scope=scope, input=src), status)
        if status == 200:
            self.assertEqual(result["scope"], "platform")
            self.assertEqual(result["input"], src)
            return result["result"]
        self.assertNotIn("input", result)
        self.assertNotIn("result", result)
        if status == 503:
            self.assertEqual(result["error"], "token_unavailable")

    def projection(self, kind, src, data, status=200, code=0):
        with patch("subprocess.run", return_value=subprocess.CompletedProcess([], code, data)) as run:
            value = self.query(kind, src, status)
            run.assert_called_once()
            self.assertEqual(run.call_args.args, ([str(reports.CELL_BIN)],))
            self.assertEqual(json.loads(run.call_args.kwargs["input"]), src)
            self.assertEqual(run.call_args.kwargs["env"], {"LANG": "C"})
            self.assertLessEqual(run.call_args.kwargs["timeout"], 5)
            return value

    def test_batch_is_platform_only_with_closed_bounds(self):
        params = BATCH["default"]
        src = {"token_batch": params}
        self.query("batch", {"token_expand": params, **src}, 400)
        self.query("batch", {"token_expand": dict(params, matched=8)}, 400)
        self.query("batch", {"token_expand": params}, 403, "alpha")
        with patch("subprocess.run") as run:
            for scope in ("alpha", "alpha-one", "beta", "production"):
                self.query("batch", src, 403, scope)
            self.query("batch", {"token_batch": list(params.values())}, 400)
            for k in params:
                self.query("batch", {"token_batch": {a: b for a, b in params.items() if a != k}}, 400)
            for k, v in [("wire_kib_ms", 0), ("wire_kib_ms", 5), ("held_kib", 113), ("root_kib", 385),
                         ("gap_ms", False), ("lead_ms", 0), ("target_ms", 1601), ("target_ms", 1.0),
                         ("case", {"late": None}), ("case", "gap"), ("case", "cut"), ("url", "invalid")]:
                self.query("batch", {"token_batch": {**params, k: v}}, 400)
            run.assert_not_called()
        self.projection("batch", src, b'{"ok":true,"ok":true}', 503)

    def test_stream_closed_input_and_no_journal(self):
        src = {"token_stream": STREAM["default"]}
        self.query("stream", src, 403, "alpha")
        self.query("stream", src, 403, "alpha-one")
        self.query("stream", {"token_stream": list(STREAM["default"].values())}, 400)
        for k in STREAM["default"]:
            v = deepcopy(src)
            del v["token_stream"][k]
            self.query("stream", v, 400)
        for k, v in [("gap_ms", 121), ("gap_ms", False), ("net_kib_ms", -1), ("root_kib", 385),
                     ("price_fen_gib", 12.0), ("held_kib", 145), ("lead_ms", 0), ("case", {"cut": None}),
                     ("case", "write"), ("source", "http://invalid")]:
            self.query("stream", {"token_stream": dict(STREAM["default"], **{k: v})}, 400)
        self.projection("stream", src, b'{"ok":true,"ok":true}', 503)

    def test_reject_before_start(self):
        for kind, src in (("cell", CELL), ("gravity", GRAVITY), ("window", WINDOW["input"])):
            path = reports.PREFIX + kind
            for scope in ("alpha", "beta", "alpha-one", "production", "", None):
                self.query(kind, src, 403, scope)
            self.api("GET", path, status=404)
            self.query(kind + "?scope=platform", src, 404)
            self.api("POST", path, dict(scope="platform", input=src, command="run"), 400)
            for invalid in (None, {}, [], dict(src, other=None), {"token_cell": "z" * 8192}):
                self.query(kind, invalid, 400)
        for invalid in ("", "production", "READY", None, 1, ["ready"], "ready\n"):
            self.query("cell", {"token_cell": invalid}, 400)
        for key, maximum in (("slot_ms", 600), ("local_ms", 600), ("rate_kib_ms", 64),
                             ("busy_kib", 32), ("resident_ranks", 4)):
            for bad in (True, 1.0, "1", -1, maximum + 1):
                self.query("gravity", {"token_gravity": {**CONFIG, key: bad}}, 400)
            self.query("gravity", {"token_gravity": {k: v for k, v in CONFIG.items() if k != key}}, 400)
        for bad in (None, [], dict(CONFIG, fresh=1), dict(CONFIG, extra=1), dict(CONFIG, rate_kib_ms=0)):
            self.query("gravity", {"token_gravity": bad}, 400)
        raw = json.dumps(dict(scope="platform", input=GRAVITY))
        for bad in ('"slot_ms": 80, "slot_ms": 80', '"slot_ms": -0'):
            self.api("POST", reports.PREFIX + "gravity", raw.replace('"slot_ms": 80', bad), 400)
        subprocess.run.assert_not_called()

    def test_ready_scope_and_shape_gate_precedes_any_process(self):
        src = READY["input"]
        with patch("subprocess.run") as local:
            for role in ("alpha", "alpha-one", "beta", ""):
                self.query("ready", src, 403, role)
            for field, wrong in [("groups", True), ("groups", 1), ("groups", 9),
                                 ("case", []), ("case", "invalid"), ("backup_ms", -1),
                                 ("backup_ms", 301), ("headroom_kib", 0.0), ("headroom_kib", 49),
                                 ("raw", "payload"), ("destination", "G1")]:
                self.query("ready", {"token_ready": {**src["token_ready"], field: wrong}}, 400)
            for request in ({"token_ready": []}, {"token_ready": {}}, {"token_cell": "revoked"}):
                self.query("ready", request, 400)
            self.query("cell", {"token_cell": "revoked"}, 400)
            self.query("cell", {"token_cell": "budget"}, 400)
            local.assert_not_called()

    def test_window_checks_numeric_types_and_reserve_before_projection(self):
        valid = WINDOW["input"]["token_window"]
        with patch("subprocess.run") as child:
            for key, bad in (("gap_ms", 0), ("gap_ms", 201), ("gap_ms", 1.0),
                             ("link_kib_ms", 9), ("protect_kib_ms", 3), ("held_kib", 145),
                             ("root_kib", 385), ("cancel_first", 1), ("fresh", "false"),
                             ("link_kib_ms", True), ("extra", False)):
                self.query("window", {"token_window": {**valid, key: bad}}, 400)
            for key in valid:
                self.query("window", {"token_window": {k: v for k, v in valid.items() if k != key}}, 400)
            child.assert_not_called()

    def test_preserve_only_verified_report(self):
        for kind, src, report in (("cell", CELL, unmetered()), ("gravity", GRAVITY, comparison())):
            actual = self.projection(kind, src, json.dumps(report).encode())
            self.assertEqual(actual, report)

    def test_ambiguity_unavailable_and_exit_status(self):
        for kind, src, report in (("cell", CELL, unmetered()), ("gravity", GRAVITY, comparison())):
            ok = json.dumps(report).encode()
            with patch("subprocess.run", side_effect=FileNotFoundError()):
                self.query(kind, src, 503)
            with patch("subprocess.run", side_effect=subprocess.TimeoutExpired("lab", 5)):
                self.query(kind, src, 503)
            self.projection(kind, src, ok, 400, 2)
            self.projection(kind, src, ok, 503, 1)
            for invalid in (b"", b"\xff", ok + b"{}", ok + b" " * 32768,
                            ok.replace(b'"synthetic": true', b'"synthetic": true, "synthetic": true'),
                            ok.replace(b": 0,", b": -0,", 1)):
                self.assertNotEqual(invalid, ok)
                self.projection(kind, src, invalid, 503)

    def test_mixed_or_fabricated_evidence(self):
        for kind, src, original, mutations in (
            ("cell", CELL, unmetered(), [
                (("scope", 3), "beta"), (("case",), "ready"), (("processes", "distinct"), 3),
                (("totals", "exact_reuse"), 0), (("totals", "output"), 12),
                (("totals", "starts"), True), (("members", 3, "copied_bytes"), 12288.0),
                (("members", 0, "node"), 2), (("members", 1, "pid"), 100),
                (("reference_output", 0), 86), (("checks", "free_with_beta"), 2),
            ]),
            ("gravity", GRAVITY, comparison(), [
                (("inputs", "busy_kib"), 0), (("rows", 1, "group"), "G1"),
                (("rows", 2, "preload"), True), (("rows", 2, "reason"), "overlap"),
                (("rows", 3, "visible_ms", 3), 75), (("rows", 0, "policy"), "F"),
                (("rows", 5, "evaluated"), 2), (("rows", 0, "slot_ms"), 80.0),
            ]),
        ):
            for path, value in mutations + [(("source",), "other"), (("synthetic",), 1),
                                             (("resource_lease",), True), (("execution_allowed",), True)]:
                with self.subTest(path=path):
                    report = deepcopy(original)
                    part = report
                    for key in path[:-1]:
                        part = part[key]
                    part[path[-1]] = value
                    self.projection(kind, src, json.dumps(report).encode(), 503)


@unittest.skipUnless(reports.CELL_BIN.is_file(), "build tachy-cell-lab or set TACHY_CELL_BIN")
class RealRoutes(StatelessGatewayCase):
    real = True

    def observe(self, kind, src):
        packet = self.api("POST", reports.PREFIX + kind, dict(scope="platform", input=src))
        self.assertEqual(packet["input"], src)
        return packet["result"]

    def reject_edit(self, kind, src, original, path, replacement):
        edited = deepcopy(original)
        part = edited
        for key in path[:-1]:
            part = part[key]
        self.assertNotEqual(json.dumps(part[path[-1]]), json.dumps(replacement))
        part[path[-1]] = replacement
        process = subprocess.CompletedProcess([], 0, json.dumps(edited).encode())
        with patch("subprocess.run", return_value=process):
            error = self.api("POST", reports.PREFIX + kind, dict(scope="platform", input=src), 503)
        self.assertEqual(error["error"], "token_unavailable")
        self.assertNotIn("result", error)

    def test_expansion_compares_every_plan_even_without_eight_starts(self):
        for case in BATCH["cases"]:
            src = {"token_expand": dict(BATCH["default"], case=case)}
            r = self.observe("batch", src)
            self.assertEqual(r["schema"], "tachy.token.expand.v1")
            self.reject_edit("batch", src, r, ("schema",), "tachy.token.batch.v1")
            for mode in BATCH["order"]:
                work = r[mode]["work"]
                self.assertEqual(work["planned_shards"], 32)
                self.assertEqual(work["matched"], 8)
                self.assertEqual(work["reference_shards"], 60 if case == "late" and mode != "queued" else 64)
                for k in work:
                    self.reject_edit("batch", src, r, (mode, "work", k), work[k] + 1)

    def test_batch_fallback_is_counted_and_partial_results_are_never_compared(self):
        for case in BATCH["cases"]:
            src = {"token_batch": dict(BATCH["default"], case=case)}
            r = self.observe("batch", src)
            ok = case in ("normal", "late")
            self.assertIs(r["comparable"], ok)
            self.reject_edit("batch", src, r, ("comparable",), not ok)
            for mode in BATCH["order"]:
                t = r[mode]["totals"]
                self.assertEqual(t["copy_kib"], 384)
                self.assertEqual(t["starts"], 8 if ok else 7)
                self.assertEqual(t["unread_kib"], 0 if ok else 48)
                self.reject_edit("batch", src, r, (mode, "totals", "met"), t["met"] + 1)
                self.reject_edit("batch", src, r, (mode, "rows", 0, "wire_end_ms"), True)
                self.reject_edit("batch", src, r, (mode, "rows", 0, "handoff", "tokens"), [87])
        for probe in BATCH["probes"].values():
            r = self.observe("batch", {"token_batch": {**BATCH["default"], **probe["change"]}})
            for key, expected in probe.items():
                if key != "change":
                    self.assertEqual([r[m]["totals"][key] for m in BATCH["order"]], expected)

    def test_stream_each_fault_and_price(self):
        for case in STREAM["cases"]:
            src = {"token_stream": dict(STREAM["default"], case=case)}
            r = self.observe("stream", src)
            self.assertEqual(r["inputs"], src["token_stream"])
            for mode in ["once", "queued"]:
                totals = r[mode]["totals"]
                self.assertEqual(totals["readers"], totals["starts"]*12)
                self.assertEqual(totals["charged_kib"], totals["copy_kib"])
                self.assertEqual(totals["output_tokens"], totals["starts"]*3)
                self.reject_edit("stream", src, r, (mode, "totals", "starts"), totals["starts"]+1)
                self.reject_edit("stream", src, r, (mode, "rows", 0, "checks", 0, "at_ms"), False)
        for probe in STREAM["probes"]:
            src = {"token_stream": dict(STREAM["default"], **probe["change"])}
            r = self.observe("stream", src)
            for key, expected in probe.items():
                if key != "change":
                    self.assertEqual([r[k]["rows"][1]["outcome"] if key == "phase2" else r[k]["totals"][key]
                                      for k in ["once", "queued"]], expected)

    def test_stream_work_and_authority_interrupt(self):
        for probe in WORK.values():
            src = {"token_stream": {**STREAM["default"], **probe["change"]}}
            r = self.observe("stream", src)
            w = r["queued"]
            phase = probe["expect"][3]
            row = w["rows"][phase-1]
            self.assertEqual([w["totals"]["checks"], w["work"]["poll_checks"], w["totals"]["grants"],
                              phase, row["checks"][-1]["at_ms"], row["outcome"]], probe["expect"])
            self.assertEqual(r["once"]["work"]["poll_checks"], 8)
            self.assertEqual(w["work"]["full_plans"], 2*w["totals"]["grants"])

    def test_stream_rejects_altered_scope_occupancy_clock_charges_and_consumption(self):
        for fault, path, fake in [
                ("normal", ("source",), "foreign"), ("normal", ("execution_allowed",), True),
                ("normal", ("queued", "rows", 5, "outcome"), "started"),
                ("normal", ("once", "rows", 0, "handoff", "tokens", 1), 87),
                ("normal", ("queued", "rows", 1, "checks", 1, "credit_kib"), 47),
                ("late", ("queued", "rows", 0, "handoff", "release_ms"), 100),
                ("rebound", ("once", "totals", "unread_nano"), 0),
                ("corrupt", ("queued", "rows", 0, "handoff", "visible_ms", 3), 58),
                ("cut", ("queued", "rows", 1, "handoff", "guard_calls"), 1),
                ("cut", ("queued", "totals", "charged_kib"), 0),
                ("normal", ("queued", "work", "poll_checks"), 247),
                ("normal", ("queued", "work", "full_plans"), 7),
                ("gap", ("once", "work", "previews"), 4),
                ("cut", ("queued", "rows", 2, "checks", 1, "at_ms"), 96),
                ("gap", ("once", "rows", 0, "handoff"), {})]:
            src = {"token_stream": dict(STREAM["default"], case=fault)}
            self.reject_edit("stream", src, self.observe("stream", src), path, fake)

    def test_worker_faults_cannot_be_reported_as_success(self):
        for case, path, edit in (
            ("ready", ("totals", "logical_input"), 180),
            ("prefix", ("totals", "prefill"), 45),
            ("full", ("totals", "exact_reuse"), 32),
            ("duplicate", ("members", 3, "active"), True),
            ("stale", ("members", 3, "visible_ms"), 100),
            ("corrupt", ("totals", "first_difference"), "stale_registration"),
            ("corrupt", ("members", 3, "copied_bytes"), 8192),
            ("corrupt", ("members", 3, "visible_ms"), 100),
            ("rebound", ("totals", "first_difference"), "no_consumer"),
            ("rebound", ("members", 3, "visible_ms"), None),
            ("rebound", ("members", 0, "readers"), 1),
            ("rebound", ("totals", "starts"), 1),
            ("cancelled", ("checks", "held_at_cancel"), False),
            ("unused", ("totals", "unread_bytes"), 0),
            ("late_reader", ("checks", "cleanup_ms"), 110),
            ("recovered", ("totals", "starts"), 2),
            ("lost_member", ("totals", "pending_devices"), 0),
            ("unmetered", ("totals", "prefill"), 0),
        ):
            with self.subTest(case=case):
                src = {"token_cell": case}
                report = self.observe("cell", src)
                self.reject_edit("cell", src, report, path, edit)
                self.assertEqual(self.observe("cell", src), report)

    def test_window_reconciles_each_approval_and_the_final_balances(self):
        for changes, expected in WINDOW["edits"]:
            src = {"token_window": {**WINDOW["input"]["token_window"], **changes}}
            report = self.observe("window", src)
            self.assertEqual([report["totals"][k] for k in WINDOW["totals"]], expected)
            if not changes:
                self.assertEqual([[r[k] for k in WINDOW["columns"]] for r in report["rows"]], WINDOW["default"])
            self.reject_edit("window", src, report, ("totals", "end_ms"), 0)

    def test_window_rejects_false_refunds_and_misleading_declines(self):
        src = {"token_window": dict(WINDOW["input"]["token_window"], cancel_first=True)}
        report = self.observe("window", src)
        for path, wrong in (
            (("rows", 0, "release_ms"), 0), (("rows", 1, "budget_kib"), 384),
            (("rows", 1, "room_kib"), 144), (("rows", 1, "credit_kib"), 48),
            (("rows", 1, "outcome"), "admitted"), (("rows", 3, "group"), "G1"),
            (("totals", "grants"), 3), (("totals", "final_held_kib"), 48),
            (("totals", "rate_fit"), True), (("source",), "host-process"),
            (("synthetic",), False), (("execution_allowed",), True),
        ):
            self.reject_edit("window", src, report, path, wrong)

    def test_every_ready_fault_and_queue_boundary(self):
        for case in (*READY["expect"], "budget"):
            p = dict(READY["input"]["token_ready"], case=case)
            result = self.observe("ready", {"token_ready": p})
            self.assertEqual(result["inputs"], p)
            self.assertFalse(result["actual"]["execution_allowed"])
        for p, at, group, start, count in READY["controls"]:
            result = self.observe("ready", {"token_ready": p})
            row = next(row for row in result["rows"] if row["at_ms"] == at)["indexed"]
            self.assertEqual([row[k] for k in ("group", "start_ms", "evaluated")], [group, start, count])

    def test_no_export_for_swapped_evidence_or_an_invented_timing(self):
        for case, edits in {
            "relist": [(("rows", 3, "events", 1, "kind"), "next"),
                       (("rows", 3, "events", 0, "sequence"), 4),
                       (("first_difference",), None)],
            "gap": [(("rows", 3, "indexed", "copy_kib"), 0),
                    (("rows", 3, "indexed", "start_ms"), 100)],
            "expired": [(("rows", 2, "events", 0, "expires_ms"), 101)],
            "stale": [(("rows", 3, "host", 3), False),
                      (("rows", 3, "barrier", "remaining"), 0)],
            "budget": [(("limit", "current_bytes"), 49152), (("limit", "debited_bytes"), 0),
                       (("limit", "guard_calls"), 1), (("limit", "admitted_bytes"), 49151),
                       (("limit", "at_ms"), 99), (("actual", "case"), "revoked")],
            "revoked": [(("actual", "totals", "readers"), 1),
                        (("actual", "totals", "unread_bytes"), 0)],
            "ready": [(("actual", "scope", 4), "alpha-two"),
                      (("actual", "execution_allowed"), True), (("execution_allowed",), True),
                      (("initial", "visible_ms", 1), 39), (("initial", "copy_bytes"), 4096),
                      (("rows", 1, "visible"), [False, True, True, False]),
                      (("rows", 0, "indexed", "start_ms"), 120),
                      (("rows", 3, "cold", "group"), "G1"),
                      (("rows", 3, "prepared_shards"), 0),
                      (("rows", 3, "indexed", "online_shards"), 4),
                      (("rows", 3, "full", "evaluated"), 1),
                      (("rows", 3, "adaptive", "reason"), "overlap")],
        }.items():
            src = {"token_ready": dict(READY["input"]["token_ready"], case=case)}
            r = self.observe("ready", src)
            for path, edit in edits:
                self.reject_edit("ready", src, r, path, edit)

    def test_queue_edges_and_independent_budget(self):
        for edits, index, expected in (
            ({"busy_kib": 16}, 2, ("G1", 100, "overlap", 1)),
            ({"busy_kib": 17}, 2, ("G1", 180, "protected", 1)),
            ({"rate_kib_ms": 7}, 3, ("G1", 80, "overlap", 1)),
            ({"local_ms": 100, "resident_ranks": 0, "busy_kib": 0}, 5, ("G1", 100, "overlap", 2)),
            ({"local_ms": 80, "resident_ranks": 0}, 5, ("G2", 80, "local", 2)),
            ({"slot_ms": 0}, 5, ("G1", 76, "no_overlap", 2)),
            ({"slot_ms": 600, "local_ms": 0}, 5, ("G2", 0, "local", 1)),
            ({"fresh": False, "resident_ranks": 4}, 4, ("G1", None, "stale", 1)),
        ):
            with self.subTest(edits=edits):
                src = {"token_gravity": {**CONFIG, **edits}}
                report = self.observe("gravity", src)
                row = report["rows"][index]
                self.assertEqual(tuple(row[k] for k in ("group", "start_ms", "reason", "evaluated")), expected)
                self.reject_edit("gravity", src, report, ("rows", index, "evaluated"), 3 - row["evaluated"])


if __name__ == "__main__":
    unittest.main()
