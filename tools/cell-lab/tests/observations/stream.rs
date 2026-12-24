use super::*;

fn cases() -> Value {
    serde_json::from_str(include_str!("../../stream-cases.json")).unwrap()
}

fn execute(change: Value) -> Value {
    let mut input = cases()["default"].clone();
    for (k, v) in change.as_object().unwrap() {
        input[k] = v.clone();
    }
    let result = check(&json!({"token_stream":input}), "stream", "host-stream");
    assert_eq!(result["inputs"], input);
    result
}

#[test]
fn arrivals_and_credit_events_have_different_boundary_outcomes() {
    let r = execute(json!({}));
    for (path, grants, at, starts) in [
        (
            "once",
            4,
            json!([0, null, 64, null, 128, null, 192, null]),
            json!([92, null, 156, null, 220, null, 284, null]),
        ),
        (
            "queued",
            7,
            json!([0, 48, 96, 144, 192, null, 240, 288]),
            json!([92, 124, 196, 202, 250, null, 298, 346]),
        ),
    ] {
        let view = &r[path];
        let rows = view["rows"].as_array().unwrap();
        let times =
            |key: &str| Value::Array(rows.iter().map(|r| r["handoff"][key].clone()).collect());
        assert_eq!(times("admit_ms"), at);
        assert_eq!(times("start_ms"), starts);
        let t = &view["totals"];
        assert_eq!(t["starts"], grants);
        assert_eq!(t["readers"], 12 * grants);
        assert_eq!(t["input_tokens"], 45 * grants);
        assert_eq!(t["output_tokens"], 3 * grants);
        assert_eq!(t["charged_kib"], 48 * grants);
        assert_eq!(t["unread_kib"], 0);
        assert_eq!(t["final_held_kib"], 0);
        assert_eq!(rows[0]["handoff"]["visible_ms"], json!([20, 32, 44, 58]));
        assert_eq!(rows[0]["handoff"]["release_ms"], 100);
    }
    let queued = &r["queued"]["rows"];
    assert_eq!(queued[2]["handoff"]["group"], "G1");
    assert_eq!(queued[2]["handoff"]["e_groups"], 1);
    assert_eq!(queued[5]["outcome"], "deadline");
    assert_eq!(queued[6]["checks"][0]["at_ms"], 240);
    assert_eq!(queued[6]["checks"][0]["credit_kib"], 48);
}

#[test]
fn no_unverified_start_and_no_refund_on_an_aborted_or_cut_batch() {
    for mode in cases()["cases"].as_array().unwrap() {
        let report = execute(json!({"case":mode}));
        for view in ["once", "queued"] {
            let path = &report[view];
            let row = &path["rows"][0];
            let h = &row["handoff"];
            match mode.as_str().unwrap() {
                "gap" => assert!(h.is_null() && row["outcome"] == "gap"),
                "cut" => {
                    assert_eq!(path["cut_ms"], 92);
                    assert_eq!(path["totals"]["starts"], 0);
                    assert_eq!(path["totals"]["unread_kib"], 96);
                    assert_eq!(path["totals"]["grants"], 2);
                    let phases = if view == "once" { [1, 3] } else { [1, 2] };
                    for phase in phases {
                        let r = &path["rows"][phase - 1];
                        assert_eq!(r["handoff"]["guard_calls"], 0);
                        assert_eq!(r["outcome"], "cut");
                    }
                }
                "late" => assert_eq!(h["release_ms"], 164),
                "normal" => assert_eq!(h["tokens"], json!([87, 131, 218])),
                _ => {
                    assert_eq!(h["readers"], 0);
                    assert_eq!(h["tokens"], json!([]));
                    assert_eq!(h["copy_kib"], 48);
                    assert_eq!(h["unread_kib"], 48);
                    assert_eq!(h["guard_calls"], u64::from(mode == "rebound"));
                    assert_eq!(h["visible_ms"][3].is_null(), mode == "corrupt");
                    assert_eq!(path["totals"]["unread_nano"], 5493);
                }
            }
        }
    }
}

#[test]
fn check_fixed_probes_and_no_price_feedback() {
    let default = execute(json!({}));
    for probe in cases()["probes"].as_array().unwrap() {
        let r = execute(probe["change"].clone());
        for (k, expected) in probe.as_object().unwrap() {
            if k == "change" {
                continue;
            }
            for (i, name) in ["once", "queued"].into_iter().enumerate() {
                let v = &r[name];
                let value = if k == "phase2" {
                    &v["rows"][1]["outcome"]
                } else {
                    &v["totals"][k]
                };
                assert_eq!(value, &expected[i], "{probe}");
                if k == "copy_nano" {
                    assert_eq!(v["rows"], default[name]["rows"]);
                }
            }
        }
    }
}

#[test]
fn reject_incomplete_positional_ambiguous_or_out_of_range_inputs() {
    let p = &cases()["default"];
    let reject = |s: String| {
        let out = run(s.as_bytes());
        assert_eq!(out.status.code(), Some(2), "{s}");
        assert!(out.stdout.is_empty());
    };
    let base = json!({"token_stream":p}).to_string();
    for k in p.as_object().unwrap().keys() {
        let mut v = p.clone();
        v.as_object_mut().unwrap().remove(k);
        reject(json!({"token_stream":v}).to_string());
        let field = format!("\"{k}\":");
        reject(base.replace(&field, &format!("{field}{},{field}", p[k])));
    }
    for (k, bad) in [
        ("case", json!({"normal":null})),
        ("case", json!("start")),
        ("lead_ms", json!(0)),
        ("gap_ms", json!(121)),
        ("lead_ms", json!(161)),
        ("gap_ms", json!(-1)),
        ("net_kib_ms", json!(5)),
        ("root_kib", json!(385)),
        ("held_kib", json!(145)),
        ("price_fen_gib", json!(1001)),
        ("root_kib", json!(false)),
        ("net_kib_ms", json!(1.0)),
        ("lease", json!(true)),
    ] {
        let mut v = p.clone();
        v[k] = bad;
        reject(json!({"token_stream":v}).to_string());
    }
    reject(json!({"token_stream":["normal",32,80,1,0,384,12]}).to_string());
}

#[test]
fn compare_eligible_work_and_wake_immediately_on_a_root_cut() {
    let probes: Value = serde_json::from_str(include_str!("../../work-cases.json")).unwrap();
    for (key, probe) in probes.as_object().unwrap() {
        let r = execute(probe["change"].clone());
        let v = &r["queued"];
        let phase = probe["expect"][3].as_u64().unwrap() as usize;
        let row = &v["rows"][phase - 1];
        assert_eq!(
            json!([
                v["totals"]["checks"],
                v["work"]["poll_checks"],
                v["totals"]["grants"],
                phase,
                row["checks"].as_array().unwrap().last().unwrap()["at_ms"],
                row["outcome"]
            ]),
            probe["expect"],
            "{key}"
        );
    }
    for case in cases()["cases"].as_array().unwrap() {
        let r = execute(json!({"case":case}));
        for mode in ["once", "queued"] {
            let path = &r[mode];
            let n = path["totals"]["grants"].as_u64().unwrap();
            let polls: u64 = path["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    let visits = row["checks"].as_array().unwrap();
                    visits.last().unwrap()["at_ms"].as_u64().unwrap()
                        - visits[0]["at_ms"].as_u64().unwrap()
                        + 1
                })
                .sum();
            assert_eq!(
                path["work"],
                json!({"published_shards":64,"previews":n+u64::from(case=="gap"),
                "full_plans":2*n,"poll_checks":polls})
            );
            if mode == "once" {
                assert_eq!(polls, 8);
            }
        }
        let q = &r["queued"];
        if case == "normal" {
            assert_eq!(q["totals"]["checks"], 16);
            assert_eq!(q["work"]["poll_checks"], 248);
        }
        if case == "cut" {
            assert_eq!(q["totals"]["checks"], 10);
            assert_eq!(q["work"]["poll_checks"], 52);
            assert_eq!(
                q["rows"][2]["checks"][1],
                json!({"at_ms":92,"reason":"budget",
                "credit_kib":44,"room_kib":48,"budget_kib":0})
            );
        }
    }
    let none = execute(json!({"net_kib_ms":0}));
    assert_eq!(
        none["queued"]["work"],
        json!({"published_shards":64,"previews":0,"full_plans":0,"poll_checks":8})
    );
}
