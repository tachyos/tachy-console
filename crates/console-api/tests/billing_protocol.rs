//! Strict C46 transport, input ranges and the local stdio boundary.
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};
use tachy_console_api::billing::project_json;
use tachy_console_contracts::billing::{BillingError, MAX_REQUEST_BYTES, decode_request};

const DEMO: &str = r#"{"schema":"tachy.token.billing.v1",
    "usage":{"input":10000000,"read":8000000,"write":1000000,"output":1000000},
    "rates":{"normal":200,"hit":4,"write":400,"output":800},"write_mode":"exclusive",
    "context":32768,"batch":false,"boundary":30,"commitment":0,"revision":1,"repeat":false}"#;

fn demo() -> Value {
    serde_json::from_str(DEMO).unwrap()
}

fn rejected(v: &Value) {
    let bytes = serde_json::to_vec(v).unwrap();
    assert!(decode_request(&bytes).is_err(), "{v}");
    assert!(project_json(&bytes).is_err(), "{v}");
}

#[test]
fn cli_decode_and_api_both_require_a_complete_closed_object() {
    assert_eq!(
        serde_json::to_value(decode_request(DEMO.as_bytes()).unwrap()).unwrap(),
        demo()
    );
    for path in ["", "/usage", "/rates"] {
        for key in demo().pointer(path).unwrap().as_object().unwrap().keys() {
            let mut missing = demo();
            missing
                .pointer_mut(path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(key);
            rejected(&missing);
            let mut null = demo();
            null.pointer_mut(path).unwrap()[key] = Value::Null;
            rejected(&null);
        }
        let mut extra = demo();
        extra.pointer_mut(path).unwrap()["extra"] = json!(0);
        rejected(&extra);
    }
    for (key, value) in [
        ("rates", json!([200, 4, 400, 800])),
        ("usage", json!([10000000, 8000000, 1000000, 1000000])),
        ("write_mode", json!({"exclusive":null})),
        ("write_mode", json!(0)),
        ("write_mode", json!("other")),
        ("schema", json!("tachy.token.billing.v2")),
        ("environment", json!("production")),
        ("tenant", json!("alpha")),
        ("settled", json!(1232)),
        ("refund", json!(200)),
        ("idempotency_key", json!("fake-key")),
    ] {
        let mut v = demo();
        v[key] = value;
        rejected(&v);
    }
}

#[test]
fn never_coerce_json_numbers_or_merge_repeated_fields() {
    for (before, after) in [
        ("10000000", "1e7"),
        ("10000000", "10000000.0"),
        ("10000000", "-1"),
        ("8000000", "true"),
        ("200", r#""200""#),
        (r#""commitment":0"#, r#""commitment":-0"#),
        (r#""batch":false"#, r#""batch":0"#),
        (r#""repeat":false"#, r#""repeat":"false""#),
        (
            r#""input":10000000"#,
            r#""input":10000000,"input":10000000"#,
        ),
        (r#""normal":200"#, r#""normal":200,"normal":200"#),
        (r#""boundary":30"#, r#""boundary":30,"boundary":29"#),
    ] {
        let raw = DEMO.replacen(before, after, 1);
        assert_ne!(raw, DEMO);
        assert!(project_json(raw.as_bytes()).is_err(), "{raw}");
    }
    for raw in [
        format!("[{DEMO}]"),
        format!("{DEMO} null"),
        format!("{DEMO}{DEMO}"),
    ] {
        assert!(project_json(raw.as_bytes()).is_err());
    }
}

#[test]
fn validate_counts_and_limits_before_any_multiply_or_subtract() {
    for (path, n) in [
        ("/usage/input", 1_000_000_001),
        ("/usage/output", 1_000_000_001),
        ("/usage/read", 10_000_001),
        ("/usage/write", 10_000_001),
        ("/rates/normal", 1_000_001),
        ("/rates/hit", 1_000_001),
        ("/rates/write", 1_000_001),
        ("/rates/output", 1_000_001),
        ("/context", 0),
        ("/context", 1_000_001),
        ("/commitment", 1_000_001),
        ("/boundary", 0),
        ("/boundary", 60),
        ("/revision", 0),
        ("/revision", 6),
    ] {
        let mut v = demo();
        *v.pointer_mut(path).unwrap() = json!(n);
        rejected(&v);
        v["write_mode"] = json!("additive");
        rejected(&v);
    }
    let mut v = demo();
    v["usage"]["write"] = json!(2_000_001);
    rejected(&v);
    v["write_mode"] = json!("additive");
    assert_eq!(
        decode_request(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .normal_tokens(),
        2_000_000
    );
    v["batch"] = json!(true);
    v["context"] = json!(32769);
    rejected(&v);
    for revision in 1..=3 {
        let mut early = demo();
        early["revision"] = json!(revision);
        early["repeat"] = json!(true);
        rejected(&early);
    }
}

fn invoke(bytes: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tachy-billing-projection"))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn bounded_stdio_reports_only_complete_results_or_a_stable_diagnostic() {
    let mut raw = DEMO.as_bytes().to_vec();
    raw.resize(MAX_REQUEST_BYTES, b' ');
    let ok = invoke(&raw);
    assert!(ok.status.success());
    assert!(ok.stderr.is_empty());
    let mut expected = project_json(&raw).unwrap();
    expected.push(b'\n');
    assert_eq!(ok.stdout, expected);
    raw.push(b' ');
    assert_eq!(project_json(&raw), Err(BillingError::TooLarge));
    for (bytes, error) in [
        (raw.as_slice(), BillingError::TooLarge),
        (&[0xff], BillingError::InvalidRequest),
        (b"{}", BillingError::InvalidRequest),
    ] {
        let invalid = invoke(bytes);
        assert_eq!(invalid.status.code(), Some(2));
        assert!(invalid.stdout.is_empty());
        assert_eq!(
            invalid.stderr,
            format!("{}\n", error.diagnostic()).as_bytes()
        );
    }
    let wrong_arg = Command::new(env!("CARGO_BIN_EXE_tachy-billing-projection"))
        .arg("--production")
        .env_clear()
        .output()
        .unwrap();
    assert_eq!(wrong_arg.status.code(), Some(2));
    assert!(wrong_arg.stdout.is_empty());
}
