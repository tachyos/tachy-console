//! C42 command and wire boundary, independent of the HTTP gateway.
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};
use tachy_console_api::cost::project_json;
use tachy_console_contracts::cost::{CostError, MAX_REQUEST_BYTES, decode_request};

const DEMO: &str = r#"{"schema":"tachy.token.cost.v1","environment":"demo",
    "purchase":{"kind":"rental","rent":"12","other":"16"},
    "qualified_tps":10000,"input_ratio":"10","hit_percent":"80","price":{"kind":"A"}}"#;
const PRODUCTION: &str = r#"{"schema":"tachy.token.cost.v1","environment":"production"}"#;

fn demo() -> Value {
    serde_json::from_str(DEMO).unwrap()
}

fn blocked(input: &Value) {
    let bytes = serde_json::to_vec(input).unwrap();
    assert!(decode_request(&bytes).is_err(), "{input}");
    assert!(project_json(&bytes).is_err(), "{input}");
}

#[test]
fn require_named_fields_and_a_single_object_with_unique_keys() {
    for (original, replacement) in [
        ("\"demo\"", "\"production\""),
        ("\"demo\"", "\"demo\",\"environment\":\"demo\""),
        ("\"12\"", "\"12\",\"rent\":\"12\""),
        ("10000", "10000,\"qualified_tps\":10000"),
        ("10000", "1e4"),
        ("10000", "-0"),
        ("10000", "10000.0"),
        (r#"{"kind":"A"}"#, r#"["A"]"#),
        (r#"{"kind":"A"}"#, r#"{"kind":"A","kind":"B"}"#),
        (r#"{"kind":"A"}"#, r#"{"kind":"A","hit":null}"#),
        (
            r#"{"kind":"rental","rent":"12","other":"16"}"#,
            r#"["rental","12","16"]"#,
        ),
    ] {
        let input = DEMO.replacen(original, replacement, 1);
        assert_ne!(input, DEMO);
        assert_eq!(
            project_json(input.as_bytes()),
            Err(CostError::InvalidRequest),
            "{input}"
        );
    }
    for invalid in [
        String::new(),
        format!("[{DEMO}]"),
        format!("{DEMO}{PRODUCTION}"),
        format!("{PRODUCTION} null"),
        format!("[{}]", PRODUCTION),
        r#"{"schema":"tachy.token.cost.v1","environment":"production","price":null}"#.to_owned(),
    ] {
        assert_eq!(
            project_json(invalid.as_bytes()),
            Err(CostError::InvalidRequest)
        );
    }
    assert_eq!(project_json(&[0xff]), Err(CostError::InvalidRequest));
    for field in [
        "schema",
        "environment",
        "input_ratio",
        "hit_percent",
        "price",
        "purchase",
        "qualified_tps",
    ] {
        let mut missing = demo();
        missing.as_object_mut().unwrap().remove(field);
        blocked(&missing);
    }
    for (key, value) in [
        ("schema", json!("tachy.token.cost.v2")),
        ("environment", json!("platform")),
        ("qualified_tps", json!(true)),
        ("qualified_tps", json!("10000")),
        ("input_ratio", json!(10)),
        ("hit_percent", json!(false)),
        ("price", json!(null)),
        ("tenant", json!("alpha")),
        ("execution_allowed", json!(true)),
        ("settled", json!("12")),
    ] {
        let mut input = demo();
        input[key] = value;
        blocked(&input);
    }
}

#[test]
fn discriminators_are_strings_never_serde_variant_indices() {
    for index in [0, 1, 2] {
        let mut input = demo();
        input["price"]["kind"] = json!(index);
        blocked(&input);
    }
    let mut input = demo();
    input["purchase"]["kind"] = json!(0);
    blocked(&input);
    input["purchase"] = json!({"kind":"owned","purchase":"100","residual_percent":"0",
        "years":1,"energy":{"kind":1,"kwh":"0"},"electricity":"0","other":"0"});
    blocked(&input);
    blocked(&json!({"schema":"tachy.token.cost.v1","environment":1}));
}

#[test]
fn incompatible_cost_coverage_and_price_overrides_are_rejected() {
    let mut input = demo();
    for price in [
        json!({"kind":"A","normal":"1"}),
        json!({"kind":"B","output":"0"}),
        json!({"kind":"none","price":null}),
        json!({"kind":"custom","normal":"1","hit":"0.1"}),
        json!({"kind":"custom","normal":"1","hit":"0.1","output":"10000.000001"}),
    ] {
        input["price"] = price;
        blocked(&input);
    }
    input = demo();
    for purchase in [
        json!({"kind":"inclusive","hourly":"400","other":"0"}),
        json!({"kind":"inclusive","hourly":"400","electricity":"1"}),
        json!({"kind":"rental","rent":"12","other":"16","energy":{"kind":"facility","kwh":"0"}}),
        json!({"kind":"rental","rent":"12","other":"16","cards":64}),
        json!({"kind":"rental","rent":"12"}),
        json!({"kind":"inclusive","hourly":"1000000.000001"}),
    ] {
        input["purchase"] = purchase;
        blocked(&input);
    }
    input["purchase"] = json!({"kind":"owned","purchase":"40","residual_percent":"0",
        "years":4,"energy":{"kind":"facility","kwh":"1"},"electricity":"1","other":"0"});
    for invalid in [
        json!({"kind":"facility","kwh":"1","pue":"1.25"}),
        json!({"kind":"it","kw":"1","pue":"0.999999"}),
        json!({"kind":"it","kw":"1","pue":"10.000001"}),
        json!({"kind":"it","kw":"1"}),
        json!({"kind":"gpu","kw":"1","pue":"1"}),
        json!(["facility", "1"]),
    ] {
        let mut changed = input.clone();
        changed["purchase"]["energy"] = invalid;
        blocked(&changed);
    }
    for (field, value) in [
        ("residual_percent", json!("100.01")),
        ("purchase", json!("1000000000000.000001")),
        ("years", json!(0)),
        ("years", json!(101)),
        ("years", json!("4")),
        ("electricity", json!("100.000001")),
        ("other", json!("1000001")),
    ] {
        let mut changed = input.clone();
        changed["purchase"][field] = value;
        blocked(&changed);
    }
}

#[test]
fn reject_non_decimal_or_out_of_bounds_inputs() {
    for text in [
        "",
        "-0",
        "+1",
        "-1",
        "0.",
        ".1",
        "01",
        " 1",
        "1 ",
        "1e1",
        "NaN",
        "Inf",
        "１",
        "1.0.0",
        "0.0000001",
        "1000.000001",
        "340282366920938463463374607431768211456",
    ] {
        let mut input = demo();
        input["input_ratio"] = json!(text);
        blocked(&input);
    }
    for text in ["0.000", "100.01", "-10"] {
        let mut input = demo();
        input["hit_percent"] = json!(text);
        blocked(&input);
    }
    let mut input = demo();
    input["qualified_tps"] = json!(10_000_001);
    assert_eq!(
        project_json(&serde_json::to_vec(&input).unwrap()),
        Err(CostError::OutOfRange)
    );
    // Rates are valid but the exact break-even point exceeds the interoperable integer range.
    let mut tiny = demo();
    tiny["price"] = json!({"kind":"custom","normal":"0.000001","output":"0","hit":"0"});
    tiny["input_ratio"] = json!("0.000001");
    tiny["hit_percent"] = json!("99.99");
    assert_eq!(
        project_json(&serde_json::to_vec(&tiny).unwrap()),
        Err(CostError::OutOfRange)
    );
}

fn run(args: &[&str], bytes: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tachy-cost-projection"))
        .env_clear()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn binary_processes_one_document_and_reports_errors_only_on_stderr() {
    let mut input = DEMO.as_bytes().to_owned();
    input.resize(MAX_REQUEST_BYTES, b' ');
    for good in [input.as_slice(), PRODUCTION.as_bytes()] {
        let output = run(&[], good);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert_eq!(
            output.stdout.strip_suffix(b"\n").unwrap(),
            project_json(good).unwrap()
        );
    }
    input.push(b' ');
    for (args, bad, reason) in [
        (&[][..], input.as_slice(), "too_large"),
        (&[], b"{}", "invalid_request"),
        (&[], b"", "invalid_request"),
        (&["--help"], b"", "invalid_request"),
    ] {
        let output = run(args, bad);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error, json!({"error":reason}));
    }
}
