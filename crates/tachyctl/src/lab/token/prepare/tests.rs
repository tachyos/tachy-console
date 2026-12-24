use super::super::Query;
use super::*;

fn demo() -> Value {
    input("demo", std::io::empty()).unwrap()
}

#[test]
fn exactly_one_named_or_bounded_stdin_request() {
    let valid = demo();
    let parse = |data: &str| input("-", data.as_bytes());
    let raw = valid.to_string();
    assert_eq!(
        valid,
        json!({"token_prepare":{
        "case":"normal","storage":"staging","proof":"fixed","decode_ms":150,"hourly_yuan":360}})
    );
    assert_eq!(parse(&format!("{raw:<8192}")), Ok(valid.clone()));
    assert_eq!(input("normal", std::io::empty()), Ok(valid));
    for (case, _) in CASES {
        let named = input(case, std::io::empty()).unwrap();
        assert_eq!(named["token_prepare"]["case"], case);
        assert_eq!(parse(&named.to_string()), Ok(named));
    }
    for case in ["", "Normal", " demo", "-", "other", "demo/", "no_supply"] {
        assert!(input(case, std::io::empty()).is_err());
    }
    for invalid in [
        format!("{raw:<8193}"),
        format!("{raw}{raw}"),
        raw.replace("150", "301"),
        raw.replace("360", "10001"),
        raw.replace("150", "1e2"),
        raw.replace("150", "false"),
        raw.replace("360", "-0"),
        raw.replace("360", "360.0"),
        raw.replace("360", "null"),
        raw.replace("360", "18446744073709551616"),
        raw.replace("150", "\"150\""),
        raw.replace("normal", "demo"),
        raw.replace("staging", "local"),
        raw.replace("fixed", "unknown"),
        raw.replace("\"fixed\"", "{\"fixed\":null}"),
        raw.replace("150", "150,\"decode_ms\":150"),
        raw.replace(
            "token_prepare\":",
            "token_prepare\":null,\"token_prepare\":",
        ),
        raw.replace("360", "360,\"execute\":true"),
        raw.replace("hourly_yuan", "hourly"),
        raw.replace("token_prepare", "token_ready"),
        r#"{"token_prepare":["normal","shared","filtered",150,360]}"#.into(),
    ] {
        assert!(parse(&invalid).is_err(), "{invalid}");
    }
    for d in [0, 300] {
        for h in [0, 10000] {
            assert!(
                parse(
                    &raw.replace("150", &d.to_string())
                        .replace("360", &h.to_string())
                )
                .is_ok()
            );
        }
    }
}

#[test]
fn authoritative_stage_and_attempt_match_the_hand_computed_controls() {
    for (case, _) in CASES {
        let v = input(case, std::io::empty()).unwrap();
        let r = expected(&v).unwrap();
        let a = &r["attempt"];
        let success = matches!(
            case,
            "normal" | "materialize" | "gap" | "private" | "reader"
        );
        assert_eq!(a["unique"], u64::from(success));
        assert_eq!(a["verified"].is_object(), success);
        if success {
            let result = &a["verified"];
            assert_eq!(result["actual"], result["reference"]);
            assert_eq!(result["actual"]["output"], 3600);
            assert_eq!(
                result["actual"]["next"],
                json!([121, 123, 125, 127, 129, 131, 133, 135])
            );
            assert_eq!(result["work"]["overlap_executed"], 60);
            assert_eq!(a["receipt"]["start_ms"], 100);
            assert_eq!(a["receipt"]["extra_ms"], 20);
        }
        match case {
            "gap" | "private" => {
                assert_eq!(a["plan"]["bounds"][3]["safe"], 10);
                assert_eq!(a["verified"]["work"]["executed"], 70);
                assert_eq!(a["receipt"]["received_bytes"], 160);
            }
            "old_generation" | "missing" => {
                assert_eq!(a["receipt"]["received_bytes"], 360);
                assert!(a["receipt"]["rows"][3]["visible_ms"].is_null());
            }
            "unsynced" => {
                assert_eq!(a["receipt"]["rows"][3]["written_ms"], 96);
                assert!(a["receipt"]["rows"][3]["sync_ms"].is_null());
            }
            "cancelled" => {
                let rows = &a["receipt"]["rows"];
                assert_eq!(rows[3]["stop_ms"], 90);
                assert_eq!(rows[3]["sync_ms"], 100);
                assert!(rows[3]["visible_ms"].is_null());
                assert_eq!(a["receipt"]["unused_bytes"], 480);
            }
            "reader" => assert_eq!(a["receipt"]["released_ms"], 140),
            "corrupt" => {
                assert_eq!(a["receipt"]["rows"][3]["read_ms"], 100);
                assert_eq!(a["receipt"]["unused_bytes"], 480);
            }
            _ => (),
        }
    }
    let mut request = demo();
    request["token_prepare"]["storage"] = json!("shared");
    let shared = expected(&request).unwrap();
    let receipt = &shared["attempt"]["receipt"];
    assert_eq!(receipt["claim_ms"], 80);
    assert_eq!(receipt["start_ms"], 180);
    assert_eq!(receipt["rows"][0]["sent_ms"], 102);
    assert_eq!(receipt["rows"][0]["extra_bytes"], 0);
    assert_eq!(shared["decision"]["reason"], "shared");
    request["token_prepare"]["case"] = json!("revoked");
    for mode in [
        "fixed",
        "estimated",
        "filtered",
        "no_candidate",
        "no_supply",
        "prefill",
    ] {
        request["token_prepare"]["proof"] = json!(mode);
        let d = &expected(&request).unwrap()["decision"];
        assert_eq!(d["reason"], "revoked");
        assert!(d["selected"].is_null() && d["full"].is_null());
    }
}

#[test]
fn eligibility_expansion_and_equal_bounds_are_checked_separately() {
    let mut v = demo();
    for (ms, winner, n) in [
        (0, "G1", 1),
        (79, "G1", 1),
        (80, "G1", 2),
        (81, "G2", 1),
        (300, "G2", 1),
    ] {
        v["token_prepare"]["decode_ms"] = json!(ms);
        let d = &expected(&v).unwrap()["decision"];
        assert_eq!(d["selected"]["shadow"], winner);
        assert_eq!(d["full"]["shadow"], winner);
        assert_eq!(d["selected"]["expanded"], n);
        assert_eq!(d["full"]["expanded"], 2);
        assert_eq!(d["selected"]["f"], "G1");
    }
    for proof in [
        "estimated",
        "filtered",
        "prefill",
        "no_candidate",
        "no_supply",
    ] {
        v["token_prepare"]["proof"] = json!(proof);
        let d = &expected(&v).unwrap()["decision"];
        match proof {
            "estimated" => assert_eq!(d["selected"], d["full"]),
            "filtered" => {
                assert_eq!(d["selected"]["f"], "G2");
                assert_eq!(
                    d["selected"]["filtered"],
                    json!([{"index":0,"reason":"capacity"}])
                );
            }
            _ => {
                assert_eq!(d["reason"], proof);
                assert!(d["selected"].is_null() && d["full"].is_null());
            }
        }
    }
}

#[test]
fn empirical_peaks_remain_distinct_from_interpolation_and_estimated_cost() {
    let w = windows::projection(360).unwrap();
    assert_eq!(
        w["cheapest"],
        json!(["mixed", "mixed", "reuse", "staging", null])
    );
    let unknown = windows::projection(0).unwrap();
    assert_eq!(unknown["cheapest"], json!([null, null, null, null, null]));
    let other = windows::projection(10_000).unwrap();
    assert_ne!(w["cheapest"], other["cheapest"]);
    assert_eq!(w["methods"][3]["samples"][2]["fen_per_million"], 10041);
    for (i, crossing) in [10_000, 11_091, 12_667, 14_667, 15_556]
        .into_iter()
        .enumerate()
    {
        let m = &w["methods"][i];
        assert_eq!(m["peak_qps"], if i < 3 { 10 } else { 14 });
        assert_eq!(m["crossing_milli_qps"], crossing);
        for j in 0..5 {
            let a = &m["samples"][j];
            let b = &unknown["methods"][i]["samples"][j];
            assert!(b["fen_per_million"].is_null());
            assert_eq!(a["tokens"], b["tokens"]);
            assert_eq!(
                a["qualified"],
                other["methods"][i]["samples"][j]["qualified"]
            );
        }
    }
}

fn leaves(value: &Value, path: &str, paths: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (k, v) in fields {
                leaves(v, &format!("{path}/{k}"), paths);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                leaves(v, &format!("{path}/{i}"), paths);
            }
        }
        _ => paths.push(path.into()),
    }
}

#[test]
fn every_scalar_is_bound_before_printing_including_scope_cost_and_nulls() {
    let v = demo();
    let q = Query::parse(&["prepare".into(), "demo".into()], std::io::empty()).unwrap();
    let mut packet = json!({"ok":true,"source":"tachy.factory.lab.v1","scope":"platform",
        "synthetic":true,"execution_allowed":false,"resource_lease":false,
        "input":v,"result":expected(&v).unwrap()});
    assert!(q.check(&packet));
    let mut paths = Vec::new();
    leaves(&packet, "", &mut paths);
    assert!(paths.len() > 500);
    for path in paths {
        let value = packet.pointer_mut(&path).unwrap();
        let saved = value.take();
        if saved.is_null() {
            *value = json!(true);
        }
        assert!(!q.check(&packet), "{path}");
        *packet.pointer_mut(&path).unwrap() = saved;
    }
    let mut unauthorized = packet.clone();
    unauthorized["result"]["attempt"]["verified"]["actual"]["next"][0] = json!(120);
    unauthorized["result"]["attempt"]["verified"]["reference"]["next"][0] = json!(120);
    assert!(!q.check(&unauthorized));
    for path in [
        "/result/analysis",
        "/result/attempt/receipt/rows/0",
        "/result/decision",
        "/result/windows/methods/0/samples/2",
    ] {
        let mut extra = packet.clone();
        extra.pointer_mut(path).unwrap()["extra"] = json!(false);
        assert!(!q.check(&extra));
    }
    packet["result"]["windows"]["methods"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(!q.check(&packet));
}
