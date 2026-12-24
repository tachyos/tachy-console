//! Independent hand calculations for the read-only window protocol. No running
//! service, scheduler, or embedded projection program is needed for these tests.
use super::*;

fn parse(command: &str, input: &str) -> Result<Query, &'static str> {
    let args: Vec<_> = command
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect();
    Query::parse(&args, input.as_bytes())
}

fn config() -> Value {
    json!({"gap_ms":32,"link_kib_ms":2,"protect_kib_ms":1,"held_kib":0,
           "root_kib":384,"cancel_first":false,"fresh":true})
}

fn query(cfg: &Value) -> Query {
    parse("window -", &json!({"token_window":cfg}).to_string()).unwrap()
}

fn packet(cfg: &Value, rows: Value, totals: Value) -> Value {
    json!({"ok":true,"source":"tachy.factory.lab.v1","scope":"platform","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"input":{"token_window":cfg},
        "result":{"schema":"tachy.token.window.v1","source":"admission-replay","synthetic":true,
          "execution_allowed":false,"resource_lease":false,"inputs":cfg,"rows":rows,"totals":totals}})
}

fn default_packet() -> Value {
    let rows = [
        (0, "G1", 144, 48, 384, "admitted", Some(100)),
        (32, "G1", 96, 32, 336, "rate", None),
        (64, "G1", 96, 48, 336, "admitted", Some(164)),
        (96, "G2", 48, 32, 288, "rate", None),
        (128, "G1", 96, 48, 288, "admitted", Some(228)),
        (160, "G2", 48, 32, 240, "rate", None),
        (192, "G1", 96, 48, 240, "admitted", Some(292)),
        (224, "G2", 48, 32, 192, "rate", None),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (at, g, room, credit, budget, outcome, end))| {
        json!({
            "phase":i+1,"at_ms":at,"group":g,"room_kib":room,"credit_kib":credit,
            "budget_kib":budget,"outcome":outcome,"release_ms":end
        })
    })
    .collect::<Vec<_>>();
    packet(
        &config(),
        json!(rows),
        json!({"grants":4,"cancelled":0,"deferred":4,
        "charged_kib":192,"peak_held_kib":96,"final_held_kib":0,"end_ms":292,
        "required_kib_s":1500,"available_kib_s":1000,"rate_fit":false}),
    )
}

#[test]
fn window_fixed_post_and_isolated_options() {
    let q = parse("window demo", "").unwrap();
    let wire = q.request(7316);
    let (head, body) = wire.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        head,
        format!(
            "POST /api/lab/token/window HTTP/1.1\r\nHost: 127.0.0.1:7316\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close",
            body.len()
        )
    );
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        json!({"scope":"platform","input":{"token_window":config()}})
    );
    assert_eq!(q.parts(), query(&config()).parts());
    for cmd in [
        "window",
        "window demo -",
        "window - -",
        "window production",
        "window ready",
        "window alpha demo",
    ] {
        assert!(parse(cmd, "").is_err(), "{cmd}");
    }
    let reject = |cmd: &str| {
        crate::run(cmd.split_ascii_whitespace().map(str::to_owned).collect()).unwrap_err()
    };
    assert_eq!(
        reject("--url http://127.0.0.1:7314 lab window -"),
        super::super::BAD_URL
    );
    for arg in [
        "--session-file dummy",
        "--body-file dummy",
        "--generation 1",
        "--limit 1",
    ] {
        assert_eq!(
            reject(&format!("{arg} lab window -")),
            "lab queries do not accept credentials, paging or --body-file"
        );
    }
    for cmd in [
        "lab window demo -",
        "lab window - -",
        "lab window --",
        "lab cell -",
    ] {
        assert_eq!(reject(cmd), "unknown, repeated or empty option");
    }
}

#[test]
fn window_input_has_seven_named_fields_and_exact_integer_bounds() {
    let mut src = json!({"token_window":config()});
    let raw = src.to_string();
    let parse_stdin = |s: &str| parse("window -", s);
    assert!(parse_stdin(&format!("{raw:8192}")).is_ok());
    for bad in [
        format!("{raw:8193}"),
        format!("{raw}{raw}"),
        raw.replace("\"held_kib\":0", "\"held_kib\":-0"),
        raw.replace("\"held_kib\":0", "\"held_kib\":0.0"),
        raw.replace("\"held_kib\":0", "\"held_kib\":0,\"held_kib\":0"),
        format!(
            "{{\"token_window\":{},\"token_window\":{}}}",
            config(),
            config()
        ),
        json!({"token_window":[32,2,1,0,384,false,true]}).to_string(),
        json!({"token_window":config(),"extra":null}).to_string(),
    ] {
        assert_ne!(bad, raw);
        assert!(parse_stdin(&bad).is_err(), "{bad}");
    }
    for (key, lo, hi) in [
        ("gap_ms", 1, 200),
        ("link_kib_ms", 1, 8),
        ("protect_kib_ms", 0, 2),
        ("held_kib", 0, 144),
        ("root_kib", 0, 384),
    ] {
        for n in [lo - 1, lo, hi, hi + 1] {
            src["token_window"][key] = json!(n);
            assert_eq!(
                parse_stdin(&src.to_string()).is_ok(),
                (lo..=hi).contains(&n),
                "{key} {n}"
            );
        }
        for v in [json!(true), json!("1"), Value::Null] {
            src["token_window"][key] = v;
            assert!(parse_stdin(&src.to_string()).is_err());
        }
        src["token_window"] = config();
    }
    for key in ["fresh", "cancel_first"] {
        src["token_window"][key] = json!(1);
        assert!(parse_stdin(&src.to_string()).is_err());
        src["token_window"] = config();
    }
    for key in config().as_object().unwrap().keys() {
        let mut missing = src.clone();
        missing["token_window"].as_object_mut().unwrap().remove(key);
        assert!(parse_stdin(&missing.to_string()).is_err());
    }
    src["token_window"]["extra"] = Value::Null;
    assert!(parse_stdin(&src.to_string()).is_err());
}

#[test]
fn window_rejects_mismatched_scope_inputs_rows_and_totals() {
    let q = parse("window demo", "").unwrap();
    let valid = default_packet();
    assert!(q.check(&valid));
    for (key, edit) in [
        ("/scope", json!("alpha")),
        ("/source", json!("production")),
        ("/execution_allowed", json!(true)),
        ("/input/token_window/gap_ms", json!(31)),
        ("/result/inputs/fresh", json!(false)),
        ("/result/schema", json!("tachy.token.gravity.v1")),
        ("/result/source", json!("host-process")),
        ("/result/synthetic", json!(1)),
        ("/result/resource_lease", json!(true)),
        ("/result/rows/0/phase", json!(true)),
        ("/result/rows/0/release_ms", json!(99)),
        ("/result/rows/3/group", json!("G1")),
        ("/result/rows/1/outcome", json!("space")),
        ("/result/rows/1/release_ms", json!(0)),
        ("/result/rows/4/room_kib", json!(144)),
        ("/result/rows/0/credit_kib", json!(0)),
        ("/result/rows/1/budget_kib", json!(384)),
        ("/result/totals/rate_fit", json!(0)),
    ] {
        let mut packet = valid.clone();
        let item = packet.pointer_mut(key).unwrap();
        assert_ne!(*item, edit);
        *item = edit;
        assert!(!q.check(&packet), "{key}");
    }
    for key in [
        "",
        "/result",
        "/result/inputs",
        "/result/rows/2",
        "/result/totals",
    ] {
        let mut packet = valid.clone();
        packet.pointer_mut(key).unwrap()["extra"] = Value::Null;
        assert!(!q.check(&packet));
        for name in valid.pointer(key).unwrap().as_object().unwrap().keys() {
            let mut packet = valid.clone();
            packet
                .pointer_mut(key)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(name);
            assert!(!q.check(&packet), "{key}/{name}");
        }
    }
    for index in 0..8 {
        let mut packet = valid.clone();
        packet["result"]["rows"][index]["at_ms"] = json!(index * 32 + 1);
        assert!(!q.check(&packet));
    }
    let mut shorter = valid.clone();
    shorter["result"]["rows"].as_array_mut().unwrap().pop();
    assert!(!q.check(&shorter));
}

#[test]
fn window_response_keeps_duplicate_and_number_checks() {
    let decode = |body: &str| {
        let wire = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        super::super::response(wire.as_bytes())
    };
    let q = parse("window demo", "").unwrap();
    let original = default_packet().to_string();
    assert!(q.check(&decode(&original).unwrap()));
    for bad in [
        original.replace("\"phase\":1", "\"phase\":1,\"phase\":1"),
        original.replace("\"at_ms\":0", "\"at_ms\":-0"),
        original.replace("\"charged_kib\":192", "\"charged_kib\":192.0"),
        original.replace(
            "\"scope\":\"platform\"",
            "\"scope\":\"platform\",\"scope\":\"platform\"",
        ),
    ] {
        assert_ne!(bad, original);
        assert!(decode(&bad).is_err());
    }
}

mod traces;
