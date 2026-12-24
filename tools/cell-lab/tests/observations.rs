//! Compare the executable, including child cleanup, to the hand-computed
//! protocol. Expectations are never compiled into the executable.
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(raw: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tachy-cell-lab"))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(raw).unwrap();
    child.wait_with_output().unwrap()
}

fn check(request: &Value, kind: &str, source: &str) -> Value {
    let result = run(request.to_string().as_bytes());
    assert!(
        result.status.success(),
        "{request} {:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stderr.is_empty());
    let v: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(v["schema"], format!("tachy.token.{kind}.v1"));
    assert_eq!(v["source"], source);
    assert_eq!(v["execution_allowed"], false);
    assert_eq!(v["synthetic"], true);
    assert_eq!(v["resource_lease"], false);
    v
}

fn columns(names: &Value, row: &Value) -> Value {
    Value::Array(
        names
            .as_array()
            .unwrap()
            .iter()
            .map(|key| row.get(key.as_str().unwrap()).unwrap().clone())
            .collect(),
    )
}

#[test]
fn all_eleven_independent_process_reports_balance_on_replay() {
    let v: Value = serde_json::from_str(include_str!("../cell-cases.json")).unwrap();
    for (name, expected) in v["expect"].as_object().unwrap() {
        let input = json!({"token_cell":name});
        let report = check(&input, "cell", "host-process");
        assert_eq!(report["case"], name.as_str());
        assert_eq!(report["scope"], v["scope"]);
        assert_eq!(report["slot_ms"], v["slot_ms"]);
        assert_eq!(
            report["processes"],
            json!({"spawned":4,"distinct":4,"reaped":4})
        );
        assert_eq!(
            columns(&v["columns"], &report["totals"]),
            *expected,
            "{name}"
        );
        let members = report["members"].as_array().unwrap();
        assert_eq!(members.len(), 4);
        for (i, m) in members.iter().enumerate() {
            assert_eq!(m["node"], i + 1);
            assert_eq!(m["prepared"], true);
            assert_eq!(m["released"], name != "lost_member" || i < 3);
            if !m["visible_ms"].is_null() {
                assert_eq!(m["visible_ms"], v["visible_ms"][i]);
            }
        }
        let c = &report["checks"];
        assert_eq!(c["held_at_cancel"], name == "cancelled");
        assert_eq!(c["held_at_110"], name == "late_reader");
        assert_eq!(c["committed"], true);
        assert_eq!(c["egress_after_bytes"], 0);
        let retry = run(input.to_string().as_bytes());
        assert!(retry.status.success());
        assert_eq!(
            String::from_utf8(retry.stdout).unwrap(),
            format!("{report}\n")
        );
    }
}

#[test]
fn consumption_needs_both_original_bytes_and_current_registration() {
    let legacy: Value = serde_json::from_str(include_str!("../cell-cases.json")).unwrap();
    let faults: Value = serde_json::from_str(include_str!("../read-cases.json")).unwrap();
    let normal = json!({"token_cell":"ready"});
    let ready = check(&normal, "cell", "host-process");
    for (name, other) in [("corrupt", "stale"), ("rebound", "unused")] {
        let mut observed = check(&json!({"token_cell":name}), "cell", "host-process");
        assert_eq!(observed["case"], name);
        assert_eq!(
            columns(&legacy["columns"], &observed["totals"]),
            faults["expect"][name]
        );
        assert_eq!(observed["reference_output"], json!([]));
        let similar = check(&json!({"token_cell":other}), "cell", "host-process");
        assert_ne!(
            observed["totals"]["first_difference"],
            similar["totals"]["first_difference"]
        );
        observed["case"] = similar["case"].clone();
        observed["totals"]["first_difference"] = similar["totals"]["first_difference"].clone();
        assert_eq!(observed, similar);
        assert_eq!(check(&normal, "cell", "host-process"), ready);
    }
}

#[test]
fn cold_local_overlap_and_shared_egress_match_the_frozen_comparisons() {
    let v: Value = serde_json::from_str(include_str!("../gravity-cases.json")).unwrap();
    let report = check(&v["input"], "gravity", "projection");
    assert_eq!(report["rows"].as_array().unwrap().len(), 6);
    for r in report["rows"].as_array().unwrap() {
        let name = r["policy"].as_str().unwrap();
        assert_eq!(columns(&v["columns"], r), v["default"][name], "{name}");
    }
    assert_eq!(report["rows"][2]["visible_ms"], json!([30, 40, 60, 100]));
    assert_eq!(report["rows"][3]["visible_ms"], json!([0, 0, 36, 76]));
    assert_eq!(report["rows"][5]["evaluated"], 1);
    for edit in v["edits"].as_array().unwrap() {
        let mut input = v["input"].clone();
        for (k, value) in edit[0].as_object().unwrap() {
            input["token_gravity"][k] = value.clone();
        }
        let report = check(&input, "gravity", "projection");
        let row = report["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["policy"] == edit[1])
            .unwrap();
        assert_eq!(columns(&v["columns"], row), edit[2], "{input}");
    }
}

#[test]
fn reject_positional_duplicate_wrong_type_unknown_and_out_of_range_inputs() {
    for raw in [
        r#"["ready"]"#,
        r#"{"token_cell":"ready","token_cell":"stale"}"#,
        r#"{"token_cell":{"ready":null}}"#,
        r#"{"token_cell":"example"}"#,
        r#"{"token_cell":"ready","command":"open"}"#,
        r#"{"token_cell":null}"#,
        r#"{"token_gravity":[80,110,1,0,2,true]}"#,
        r#"{"token_gravity":{"slot_ms":80,"slot_ms":80,"local_ms":110,"rate_kib_ms":1,"busy_kib":0,"resident_ranks":2,"fresh":true}}"#,
        r#"{"token_gravity":{"slot_ms":80,"local_ms":110,"rate_kib_ms":0,"busy_kib":0,"resident_ranks":2,"fresh":true}}"#,
        r#"{"token_gravity":{"slot_ms":80,"local_ms":110,"rate_kib_ms":1,"busy_kib":0,"resident_ranks":5,"fresh":true}}"#,
        r#"{"token_gravity":{"slot_ms":80,"local_ms":110,"rate_kib_ms":1,"busy_kib":0,"resident_ranks":2,"fresh":1}}"#,
        &format!("{}{}", " ".repeat(8192), r#"{"token_cell":"ready"}"#),
    ] {
        let out = run(raw.as_bytes());
        assert_eq!(out.status.code(), Some(2), "{raw}");
        assert!(out.stdout.is_empty());
    }
}
#[test]
fn rates_and_exits_match_every_hand_computed_window() {
    let v: Value = serde_json::from_str(include_str!("../window-cases.json")).unwrap();
    for (case, edit) in v["edits"].as_array().unwrap().iter().enumerate() {
        let mut input = v["input"].clone();
        for (k, value) in edit[0].as_object().unwrap() {
            input["token_window"][k] = value.clone();
        }
        let report = check(&input, "window", "admission-replay");
        assert_eq!(report, check(&input, "window", "admission-replay"));
        assert_eq!(report["inputs"], input["token_window"]);
        assert_eq!(columns(&v["totals"], &report["totals"]), edit[1], "{input}");
        let rows = report["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 8);
        if case == 0 {
            let actual = rows
                .iter()
                .map(|row| columns(&v["columns"], row))
                .collect::<Vec<_>>();
            assert_eq!(Value::Array(actual), v["default"]);
        }
        if case == 3 {
            assert_eq!(rows[3]["credit_kib"], 48);
            assert_eq!(rows[3]["room_kib"], 0);
            assert_eq!(rows[3]["outcome"], "space");
            assert_eq!(rows[7]["outcome"], "space");
        }
        if case == 9 {
            assert_eq!(rows[0]["outcome"], "cancelled");
            assert_eq!(rows[1]["room_kib"], 96);
            assert_eq!(rows[1]["credit_kib"], 32);
            assert_eq!(rows[1]["budget_kib"], 336);
        }
    }
}

#[test]
fn only_named_complete_window_inputs_are_accepted() {
    let v: Value = serde_json::from_str(include_str!("../window-cases.json")).unwrap();
    for (key, value) in [
        ("gap_ms", json!(0)),
        ("gap_ms", json!(201)),
        ("link_kib_ms", json!(9)),
        ("held_kib", json!(145)),
        ("protect_kib_ms", json!(3)),
        ("cancel_first", json!(1)),
        ("fresh", json!("true")),
        ("root_kib", json!(385)),
        ("held_kib", json!(0.0)),
        ("arbitrary", json!(0)),
    ] {
        let mut bad = v["input"].clone();
        bad["token_window"][key] = value;
        assert_eq!(run(bad.to_string().as_bytes()).status.code(), Some(2));
    }
    let raw = v["input"].to_string();
    for bad in [
        r#"{"token_window":[32,2,1,0,384,false,true]}"#.to_owned(),
        raw.replace(r#""held_kib":0"#, r#""held_kib":-0"#),
        raw.replace(r#""held_kib":0"#, r#""held_kib":0,"held_kib":0"#),
    ] {
        assert_eq!(run(bad.as_bytes()).status.code(), Some(2));
    }
}

fn count(flags: &Value) -> u64 {
    let array = flags.as_array().unwrap();
    assert_eq!(array.len(), 4);
    array.iter().filter(|v| v.as_bool().unwrap()).count() as u64
}

#[test]
fn one_execution_yields_four_shadow_checks_and_exactly_one_ledger() {
    let mut samples: Value = serde_json::from_str(include_str!("../ready-cases.json")).unwrap();
    let cap: Value = serde_json::from_str(include_str!("../limit-case.json")).unwrap();
    samples["expect"]["budget"] = cap["expect"].clone();
    for (case, expected) in samples["expect"].as_object().unwrap() {
        let mut input = samples["input"].clone();
        input["token_ready"]["case"] = json!(case);
        let r = check(&input, "ready", "host-shadow");
        assert_eq!(r["inputs"], input["token_ready"]);
        assert_eq!(
            r["initial"],
            json!({"copy_bytes":49152,"start_ms":100,"extra_ms":20,
            "visible_ms":[30,40,60,100]})
        );
        let rows = r["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        let last = &rows[3];
        let actual = &r["actual"];
        let t = &actual["totals"];
        assert_eq!(
            json!([
                count(&last["host"]),
                count(&last["visible"]),
                last["sequence"],
                last["state"],
                last["indexed"]["group"],
                last["indexed"]["start_ms"],
                r["first_difference"],
                t["starts"],
                t["readers"],
                t["unread_bytes"],
                t["output"]
            ]),
            *expected,
            "{case}"
        );
        for (step, row) in rows.iter().enumerate() {
            let remaining = 4 - count(&row["visible"]);
            assert_eq!(
                row["barrier"],
                json!({"remaining":remaining,"ready_ms":(remaining==0).then_some(100)})
            );
            if step != 3 || matches!(case.as_str(), "ready" | "budget") {
                let a = &row["indexed"];
                assert_eq!(
                    json!([
                        row["at_ms"],
                        count(&row["host"]),
                        count(&row["visible"]),
                        row["sequence"],
                        a["group"],
                        a["start_ms"],
                        a["extra_ms"],
                        a["copy_kib"],
                        a["reason"],
                        a["evaluated"],
                        row["prepared_shards"],
                        a["online_shards"]
                    ]),
                    samples["normal"][step]
                );
                assert_eq!(row["full"]["online_shards"], 32);
                assert_eq!(row["cold"]["group"], "G8");
            }
        }
        if case == "relist" {
            assert_eq!(last["events"][0]["state"], "gap");
            assert_eq!(last["events"][1]["state"], "relisted");
        }
        assert_eq!(actual["checks"]["egress_after_bytes"], 0);
        assert_eq!(t["copied_bytes"], 49152);
        assert_eq!(t["beta_held"], true);
        assert_eq!(actual["processes"]["reaped"], 4);
        assert_eq!(
            actual["reference_output"].as_array().unwrap().len(),
            t["output"].as_u64().unwrap() as usize
        );
        if case == "budget" {
            assert_eq!(actual["case"], "budget");
            assert_eq!(t["first_difference"], "root_limit");
            assert_eq!(r["limit"], cap["limit"]);
            assert!(!run(br#"{"token_cell":"budget"}"#).status.success());
        } else {
            assert!(r.get("limit").is_none());
        }
        if !matches!(case.as_str(), "revoked" | "budget") {
            let separate = check(
                &json!({"token_cell":actual["case"]}),
                "cell",
                "host-process",
            );
            assert_eq!(*actual, separate);
        }
    }
}

#[test]
fn only_the_shadow_responds_to_group_order_and_room_boundaries() {
    let samples: Value = serde_json::from_str(include_str!("../ready-cases.json")).unwrap();
    let actual = check(&json!({"token_cell":"ready"}), "cell", "host-process");
    for c in samples["controls"].as_array().unwrap() {
        let r = check(&json!({"token_ready":c[0]}), "ready", "host-shadow");
        let row = r["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["at_ms"] == c[1])
            .unwrap();
        let a = &row["indexed"];
        assert_eq!(
            (&a["group"], &a["start_ms"], &a["evaluated"]),
            (&c[2], &c[3], &c[4])
        );
        assert_eq!(r["actual"], actual);
    }
}

#[test]
fn only_a_complete_named_bounded_advisory_request_is_accepted() {
    let samples: Value = serde_json::from_str(include_str!("../ready-cases.json")).unwrap();
    for (k, v) in [
        ("groups", json!(9)),
        ("groups", json!(1)),
        ("groups", json!(true)),
        ("headroom_kib", json!(49)),
        ("backup_ms", json!(301)),
        ("case", json!("other")),
        ("headroom_kib", json!(-1)),
        ("tenant", json!("other")),
        ("case", Value::Null),
    ] {
        let mut bad = samples["input"].clone();
        bad["token_ready"][k] = v;
        assert_eq!(run(bad.to_string().as_bytes()).status.code(), Some(2));
    }
    let raw = samples["input"].to_string();
    for bad in [
        r#"{"token_ready":["ready",8,120,48]}"#.into(),
        r#"{"token_cell":"revoked"}"#.into(),
        raw.replace(r#""groups":8"#, r#""groups":8,"groups":8"#),
        raw.replace(r#""groups":8"#, r#""groups":8.0"#),
    ] {
        assert_eq!(run(bad.as_bytes()).status.code(), Some(2));
    }
}

#[path = "observations/batch.rs"]
mod batch;
#[path = "observations/expand.rs"]
mod expand;
#[path = "observations/stream.rs"]
mod stream;
