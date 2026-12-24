use super::*;

const PATHS: [&str; 3] = ["demand", "once", "queued"];

fn defaults() -> Value {
    serde_json::from_str::<Value>(include_str!("../../batch-cases.json")).unwrap()["default"]
        .clone()
}

#[test]
fn complete_plans_and_original_wire_results_agree() {
    let a: Value = serde_json::from_str(include_str!("../../expand-cases.json")).unwrap();
    let review: Value = serde_json::from_str(include_str!("../../expand-review.json")).unwrap();
    for (name, spec) in a["probes"].as_object().unwrap() {
        let mut b = defaults();
        for (key, v) in spec["change"].as_object().unwrap() {
            b[key] = v.clone();
        }
        let original = check(&json!({"token_batch":b}), "batch", "host-batch");
        let expanded = check(&json!({"token_expand":b}), "expand", "host-expand");
        assert_eq!(expanded["inputs"], b);
        assert_eq!(expanded["comparable"], original["comparable"]);
        for (i, m) in PATHS.into_iter().enumerate() {
            let before = &original[m];
            let after = &expanded[m];
            assert_eq!(after["rows"], before["rows"]);
            assert_eq!(after["totals"], before["totals"]);
            let mut work = a["per_path"].clone();
            let groups = before["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["handoff"]["f_groups"].as_u64().unwrap())
                .sum::<u64>();
            work["groups"] = json!(groups);
            work["reference_shards"] = json!(4 * groups);
            assert_eq!(after["work"], work);
            let fixed = if name == "late" {
                &review["late"]
            } else {
                spec
            };
            if fixed["groups"].is_array() {
                assert_eq!(work["groups"], fixed["groups"][i]);
                assert_eq!(work["reference_shards"], fixed["reference_shards"][i]);
            }
            if spec["starts"].is_array() {
                assert_eq!(after["totals"]["starts"], spec["starts"][i]);
            }
        }
        if name == "late" {
            // Two G2 preparation slots are still occupied here. G1 is
            // the only feasible group even on the original planner.
            for event in review["late"]["only_g1"].as_array().unwrap() {
                let rows = original[event["mode"].as_str().unwrap()]["rows"]
                    .as_array()
                    .unwrap();
                let h = &rows[event["phase"].as_u64().unwrap() as usize - 1]["handoff"];
                assert_eq!(h["admit_ms"], event["at"]);
                assert_eq!(h["group"], "G1");
                assert_eq!(h["f_groups"], 1);
                let at = event["at"].as_u64().unwrap();
                let mut ends: Vec<_> = rows
                    .iter()
                    .map(|r| &r["handoff"])
                    .filter(|h| h["group"] == "G2" && h["admit_ms"].as_u64().unwrap() < at)
                    .map(|h| h["release_ms"].as_u64().unwrap())
                    .filter(|&end| end > at)
                    .collect();
                ends.sort_unstable();
                assert_eq!(json!(ends), event["until"]);
            }
        }
    }
}

#[test]
fn expansion_requests_have_a_single_unambiguous_identity() {
    let d = defaults();
    let good = json!({"token_expand":d}).to_string();
    for input in [
        json!({"token_expand":d,"token_batch":d}).to_string(),
        json!({"token_batch":d,"token_expand":d}).to_string(),
        good.replace("\"case\":", "\"case\":\"normal\",\"case\":"),
        good.replace("\"normal\"", "{\"normal\":null}"),
        good.replace("\"case\":", "\"work\":{},\"case\":"),
        good.replace(
            "\"token_expand\":",
            &format!("\"token_expand\":{d},\"token_expand\":"),
        ),
        json!({"token_expand":["late",32,80,1,0,384,180]}).to_string(),
    ] {
        let out = run(input.as_bytes());
        assert_eq!(out.status.code(), Some(2), "{input}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
    }
}
