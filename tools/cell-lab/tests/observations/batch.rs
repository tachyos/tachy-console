use super::*;

const PATHS: [&str; 3] = ["demand", "once", "queued"];

fn frozen() -> Value {
    serde_json::from_str(include_str!("../../batch-cases.json")).unwrap()
}

// The final drain alone can hide an incorrect hold on an earlier phase.
// Independently reconstruct every reader lifetime, including equal-time
// reuse of space, from the original inputs and a single wire admission.
fn receipt(input: &Value, row: &Value, j: usize) -> (u64, u64) {
    let at = row["handoff"]["admit_ms"].as_u64().unwrap();
    let gap = input["gap_ms"].as_u64().unwrap();
    let rate = input["wire_kib_ms"].as_u64().unwrap();
    let arrival = j as u64 * gap;
    let gate = arrival + input["lead_ms"].as_u64().unwrap();
    let h = &row["handoff"];
    assert_eq!(row["arrival_ms"], arrival);
    assert_eq!(row["gate_ms"], gate);
    assert_eq!(h["slot_ms"], at.max(gate));
    let tails = match h["group"].as_str().unwrap() {
        "G1" => [18, 16, 24, 52],
        "G2" => [8, 8, 8, 10],
        other => panic!("unknown group {other}"),
    };
    let fault = if j == 0 {
        input["case"].as_str().unwrap()
    } else {
        "normal"
    };
    let mut dispatch = gate;
    for (k, tail) in tails.into_iter().enumerate() {
        let visible = at + 12 * (k as u64 + 1) / rate + tail;
        dispatch = dispatch.max(visible);
        if k == 3 && fault == "corrupt" {
            assert!(h["visible_ms"][k].is_null());
        } else {
            assert_eq!(h["visible_ms"][k], visible);
        }
    }
    assert_eq!(h["predicted_ms"], dispatch);
    let success = matches!(fault, "normal" | "late");
    assert_eq!(h["start_ms"], json!(success.then_some(dispatch)));
    assert_eq!(row["outcome"], if success { "started" } else { fault });
    let release = dispatch + if fault == "late" { 72 } else { 8 };
    assert_eq!(h["release_ms"], release, "phase {} {fault}", j + 1);
    (at, release)
}

fn batch(change: Value) -> Value {
    let mut input = frozen()["default"].clone();
    for (key, x) in change.as_object().unwrap() {
        input[key] = x.clone();
    }
    let v = check(&json!({"token_batch":input}), "batch", "host-batch");
    assert_eq!(v["inputs"], input);
    for path in PATHS {
        let rows = v[path]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 8);
        let mut wire = Vec::new();
        let spans: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(j, r)| receipt(&input, r, j))
            .collect();
        let original = input["held_kib"].as_u64().unwrap();
        let mut peak = original;
        let mut charged = 0;
        let mut starts = 0;
        for (j, r) in rows.iter().enumerate() {
            let h = &r["handoff"];
            let at = h["admit_ms"].as_u64().unwrap();
            let end = r["wire_end_ms"].as_u64().unwrap();
            assert_eq!(r["phase"], j + 1);
            assert!(at >= r["arrival_ms"].as_u64().unwrap());
            assert_eq!((end - at) * input["wire_kib_ms"].as_u64().unwrap(), 48);
            wire.push((at, end));
            let early = at < r["gate_ms"].as_u64().unwrap();
            assert_eq!(r["route"], if early { "prefetch" } else { "demand" });
            let active = spans.iter().filter(|&&(a, b)| a <= at && at < b).count() as u64;
            let space = original + 48 * active;
            peak = peak.max(space);
            assert!(space <= if early { 112 } else { 160 });
            if early {
                charged += 48;
            }
            assert_eq!(h["f_groups"], h["index_groups"]);
            if let Some(t) = h["start_ms"].as_u64() {
                starts += 1;
                assert!(t >= end && t >= r["gate_ms"].as_u64().unwrap());
                assert_eq!(h["tokens"], json!([87, 131, 218]));
                assert_eq!(h["readers"], 12);
                assert_eq!(h["input_tokens"], 45);
                assert_eq!(h["guard_calls"], 1);
            }
        }
        wire.sort_unstable();
        assert!(wire.windows(2).all(|s| s[0].1 <= s[1].0));
        let t = &v[path]["totals"];
        assert_eq!(t["peak_held_kib"], peak);
        assert_eq!(t["end_ms"], spans.iter().map(|p| p.1).max().unwrap());
        assert_eq!(t["starts"], starts);
        assert_eq!(t["readers"], 12 * starts);
        assert_eq!(t["input_tokens"], 45 * starts);
        assert_eq!(t["output_tokens"], 3 * starts);
        assert_eq!(t["charged_kib"], charged);
        assert_eq!(t["copy_kib"], 384);
        assert_eq!(t["unread_kib"], 48 * (8 - starts));
        assert_eq!(t["final_held_kib"], input["held_kib"]);
        assert_eq!(t["wire_ms"], 384 / input["wire_kib_ms"].as_u64().unwrap());
    }
    v
}

#[test]
fn pinned_wire_schedule_includes_all_fallback_work() {
    let v = batch(json!({}));
    assert_eq!(v["comparable"], true);
    let f = frozen();
    for (i, path) in PATHS.iter().enumerate() {
        let rows = v[path]["rows"].as_array().unwrap();
        for key in ["start", "admit"] {
            let times: Vec<_> = rows
                .iter()
                .map(|r| &r["handoff"][format!("{key}_ms")])
                .collect();
            assert_eq!(json!(times), f["normal"][key][i]);
        }
        for name in ["met", "prefetch", "worst_start_ms", "end_ms"] {
            assert_eq!(v[path]["totals"][name], f["normal"][name][i]);
        }
    }
    let at = &v["queued"]["rows"][5];
    assert_eq!(at["gate_ms"], 240);
    assert_eq!(at["handoff"]["admit_ms"], 240);
    assert_eq!(at["route"], "demand");
    for phase in [3, 6] {
        let t = |key: &str| {
            v[key]["rows"][phase - 1]["handoff"]["start_ms"]
                .as_u64()
                .unwrap()
        };
        assert!(t("queued") > t("once"));
    }
}

#[test]
fn frozen_edges_include_the_late_reader_counterexample_and_exact_thresholds() {
    for (name, probe) in frozen()["probes"].as_object().unwrap() {
        let v = batch(probe["change"].clone());
        for (key, expected) in probe.as_object().unwrap() {
            if key != "change" {
                let observed = PATHS.map(|m| &v[m]["totals"][key]);
                assert_eq!(json!(observed), *expected, "{name} {key}");
            }
        }
    }
    for gap in [1, 120] {
        for lead in [1, 160] {
            let _ = batch(json!({"case":"late","gap_ms":gap,"lead_ms":lead,
                "wire_kib_ms":4,"held_kib":112,"target_ms":1600,"root_kib":0}));
        }
    }
}

#[test]
fn a_missing_start_voids_the_latency_comparison_on_both_routes() {
    for case in ["cancel", "corrupt", "rebound"] {
        for root in [0, 384] {
            let v = batch(json!({"case":case,"root_kib":root}));
            assert_eq!(v["comparable"], false);
            for m in PATHS {
                let t = &v[m]["totals"];
                assert_eq!(t["starts"], 7);
                assert!(t["worst_start_ms"].is_null() && t["last_start_ms"].is_null());
                let r = &v[m]["rows"][0];
                assert_eq!(r["outcome"], case);
                let h = &r["handoff"];
                assert!(h["start_ms"].is_null());
                assert_eq!(h["tokens"], json!([]));
                assert_eq!(h["readers"], 0);
                assert_eq!(h["unread_kib"], 48);
                assert_eq!(h["guard_calls"], u64::from(case == "rebound"));
            }
        }
    }
}

#[test]
fn reject_ambiguous_shapes_permissions_and_unbounded_inputs() {
    let input = frozen()["default"].clone();
    let reject = |text: String| {
        let output = run(text.as_bytes());
        assert_eq!(output.status.code(), Some(2), "{text}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    };
    for (k, value) in [
        ("case", json!("cut")),
        ("case", json!("gap")),
        ("case", json!({"late":null})),
        ("lead_ms", json!(161)),
        ("gap_ms", json!(0)),
        ("gap_ms", json!(1.0)),
        ("wire_kib_ms", json!(0)),
        ("wire_kib_ms", json!(5)),
        ("root_kib", json!(385)),
        ("held_kib", json!(113)),
        ("target_ms", json!(0)),
        ("target_ms", json!(1601)),
        ("target_ms", json!(true)),
        ("execution_allowed", json!(true)),
    ] {
        let mut other = input.clone();
        other[k] = value;
        reject(json!({"token_batch":other}).to_string());
    }
    let text = json!({"token_batch":input}).to_string();
    reject(text.replace("\"case\":", "\"case\":\"late\",\"case\":"));
    reject(json!({"token_batch":["late",1,1,1,0,0,1]}).to_string());
    reject(json!({"token_batch":input,"token_stream":input}).to_string());
}
