use super::*;
use serde_json::json;

pub(super) fn sample() -> Value {
    json!({
        "ok":true, "synthetic":true, "execution_allowed":false, "resource_lease":false,
        "scope":"alpha-one", "source":"tachy.factory.lab.v1", "revision":2,
        "projected_at_ms": 1000, "events":[],
        "runs":[{
            "attempts":1,"attempt_offset_ms":0,"compute_start_ms":100,"blocked_ms":20,"complete_shards":4,"compute_ms":220,
            "data_ready_ms":100,"device_ms":7040,"duration_ms":320,"id":"R001","kind":"token",
            "prefix_tokens":45,"project":"alpha-one","quality":"unrated","queue_ms":80,
            "reason":"computing","required_tokens":45,"start_ms":100,"state":"running",
            "submitted_ms":59680,"tenant":"alpha","title":"技术手册摘要","tokens":0,"tool_ms":0,
        }]
    })
}

pub(super) fn receipt() -> Value {
    json!({
        "scope":"platform","ok":true,"synthetic":true,"execution_allowed":false,
        "resource_lease":false,"source":"tachy.factory.lab.v1","revision":2,"replayed":true,
        "receipt":{
            "action":"fail","affected_run_ids":["R002"],"affected_runs":1,"after_groups":1,
            "after_layout":"dual4","allowed":true,"at_ms":990,"before_groups":2,"before_layout":"dual4",
            "before_revision":1,"code":"allowed","confirmation":"仅供本机演练人工确认。",
            "idempotency_key":"lab-key.1","pending_gpus":32,"preview_id":"a".repeat(32),
            "reason":"模拟节点失联。","revision":2,"synthetic":true,"target":"N5"
        }
    })
}

fn frame(body: &str) -> String {
    format!(
        "HTTP/1.0 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn default_demo_role_and_temporary_ports_do_not_change_the_production_target() {
    assert_eq!(port(None), Ok(7316));
    assert_eq!(port(Some("http://127.0.0.1:7316")), port(None));
    assert_eq!(registered_role(7316), Some("tachy-console-web"));
    assert!(super::super::preview_target("http://127.0.0.1:7316").is_err());
    assert_eq!(port(Some("http://127.0.0.1:17625")), Ok(17625));
    for (p, _) in tachy_control_http::CONTROL_PORTS {
        assert_eq!(
            port(Some(&format!("http://127.0.0.1:{p}"))).is_ok(),
            p == DEFAULT_PORT
        );
    }
    for url in [
        "http://localhost:7316",
        "http://127.0.0.1:07316",
        "http://127.0.0.1:7316/",
        "https://127.0.0.1:17625",
        "http://localhost:17625",
        "http://127.0.0.1:17625/",
        "http://127.0.0.1:017625",
        "http://127.0.0.1:80",
        "http://127.0.0.1:65536",
        "http://127.0.0.1:17624",
        "http://127.0.0.1:17625/path",
        "http://example.org:17625",
    ] {
        assert!(port(Some(url)).is_err(), "{url}");
    }
}

#[test]
fn lab_rejects_credential_and_write_options_before_any_file_or_socket() {
    for line in [
        "--session-file no-file lab snapshot platform",
        "lab receipt key --body-file no-file",
        "--generation 1 lab snapshot alpha",
        "lab snapshot beta --limit 1",
        "--cursor c lab receipt k",
    ] {
        let result = super::super::run(line.split_whitespace().map(String::from).collect());
        assert!(result.unwrap_err().starts_with("lab queries do not accept"));
    }
    for line in [
        "lab apply R001",
        "lab submit token",
        "lab proposals platform",
        "lab cancel R001",
        "lab snapshot",
        "lab snapshot alpha-one extra",
        "lab receipt key extra",
    ] {
        assert!(super::super::run(line.split_whitespace().map(String::from).collect()).is_err());
    }
}

#[test]
fn the_only_two_gets_have_fixed_paths_and_no_authorization_headers() {
    for scope in SCOPES {
        let args = ["snapshot".into(), scope.into()];
        let query = Query::parse(&args).unwrap();
        assert_eq!(query.path(), format!("/api/lab/snapshot?scope={scope}"));
        assert_eq!(
            request(7316, query),
            format!(
                "GET /api/lab/snapshot?scope={scope} HTTP/1.1\r\nHost: 127.0.0.1:7316\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
            )
        );
    }
    let args = ["receipt".into(), "lab:01._-".into()];
    let path = Query::parse(&args).unwrap().path();
    assert_eq!(
        path,
        "/api/lab/receipt?scope=platform&idempotency_key=lab:01._-"
    );
    for key in [
        "",
        "_key",
        "a b",
        "a/b",
        "scope&scope=beta",
        "key\nother",
        &"k".repeat(129),
    ] {
        assert!(Query::parse(&["receipt".into(), key.into()]).is_err());
    }
    assert!(Query::parse(&["snapshot".into(), "alpha&scope=platform".into()]).is_err());
}

#[test]
fn missing_or_ambiguous_source_never_reaches_the_display() {
    let q = Query::Snapshot("alpha-one");
    let v = sample();
    assert!(q.check(&response(frame(&v.to_string()).as_bytes()).unwrap()));
    for (field, wrong) in [
        ("ok", json!(false)),
        ("scope", json!("alpha")),
        ("source", json!("other")),
        ("synthetic", json!(false)),
        ("resource_lease", json!(true)),
        ("execution_allowed", json!(true)),
        ("revision", json!(0)),
    ] {
        let mut bad = v.clone();
        bad[field] = wrong;
        assert!(!q.check(&bad), "{field}");
        bad.as_object_mut().unwrap().remove(field);
        assert!(!q.check(&bad), "{field}");
    }
    for body in [
        r#"{"scope":"alpha","scope":"platform"}"#,
        r#"{"runs":[{"tenant":"beta","tenant":"alpha"}]}"#,
        r#"{"synthetic":false,"synthetic":true}"#,
    ] {
        assert!(response(frame(body).as_bytes()).is_err());
    }
}

#[test]
fn tenant_and_project_responses_allow_only_scoped_scalar_rows() {
    let q = Query::Snapshot("alpha-one");
    let mut v = sample();
    v["runs"][0]["start_ms"] = Value::Null;
    assert!(q.check(&v));
    for key in PHYSICAL
        .split_ascii_whitespace()
        .chain(["other_project_summary"])
    {
        let mut bad = v.clone();
        bad[key] = Value::Null;
        assert!(!q.check(&bad), "{key}");
    }
    for key in DETAILS
        .split_ascii_whitespace()
        .chain(["slot_limit", "free_slots"])
        .chain(["private", "title", "reason", "start_ms", "attempts"])
    {
        let mut bad = v.clone();
        bad["runs"][0][key] = json!({"payload":1});
        assert!(!q.check(&bad), "{key}");
    }
    let mut bad = v.clone();
    bad["events"] = json!([receipt()["receipt"]]);
    assert!(!q.check(&bad));
    bad = v.clone();
    bad["runs"] = json!([v["runs"][0], v["runs"][0]]);
    assert!(!q.check(&bad));
    v["runs"][0]["project"] = json!("alpha-two");
    assert!(!q.check(&v));
    v["scope"] = json!("alpha");
    assert!(Query::Snapshot("alpha").check(&v));
    v["runs"][0]["tenant"] = json!("beta");
    assert!(!Query::Snapshot("alpha").check(&v));
    v["scope"] = json!("beta");
    assert!(!Query::Snapshot("beta").check(&v));
}

pub(super) fn platform_sample() -> Value {
    let mut v = sample();
    v["scope"] = json!("platform");
    v["layout"] = json!("dual4");
    v["nodes"] = Value::Array(
        (1..=8)
            .map(|n| {
                json!({
                    "node":n,"state":if n==5{"offline"}else{"ready"},"generation":if n==5{2}else{1}
                })
            })
            .collect(),
    );
    v["groups"] = json!([
        {"id":"G1","cell":"C1","members":[1,2,3,4],"ready":true,"ready_members":4,"generation":1,"state":"ready","pending_gpus":0},
        {"id":"G2","cell":"C1","members":[5,6,7,8],"ready":false,"ready_members":3,"generation":2,"state":"fenced","pending_gpus":32}
    ]);
    v["observed_ms"] = json!(60000);
    v["online_gpus"] = json!(56);
    v["pending_gpus"] = json!(32);
    v["ready_groups"] = json!(1);
    v["flow"] =
        json!({"required_targets":4,"page_bytes":4096,"block_tokens":16,"shared_uplinks":1});
    v["events"] = json!([receipt()["receipt"]]);
    let row = &mut v["runs"][0];
    row["group"] = json!("G1");
    row["original_group"] = json!("G1");
    row["attempt_log"] = json!([{"attempt":1,"group":"G1","generation":1,"revision":1,"offset_ms":0,"dispatch_ms":100,"compute_ms":220,"tool_ms":0,"elapsed_ms":320,"device_ms":7040,"cards":32,"outcome":"running","published":false}]);
    row["candidates"] = json!([]);
    row["data_case"] = json!("ready");
    row["visible_ms"] = json!([30, 40, 60, 100]);
    row["published"] = json!(false);
    v
}

#[test]
fn platform_snapshot_requires_a_single_revision_for_events_and_capacity() {
    let mut v = platform_sample();
    let q = Query::Snapshot("platform");
    assert!(q.check(&v));
    v["runs"][0]["attempt_log"][0]["members"] = Value::Null;
    assert!(q.check(&v));
    for bad in [
        json!([1, 2, 2, 4]),
        json!([5, 6, 7, 8]),
        json!([1, 2, 3]),
        json!("N1"),
    ] {
        v["runs"][0]["attempt_log"][0]["members"] = bad;
        assert!(!q.check(&v));
    }
    v["runs"][0]["attempt_log"][0]["members"] = json!([1, 2, 3, 4]);
    assert!(q.check(&v));
    v["groups"][0]["slot_limit"] = json!(2);
    assert!(!q.check(&v));
    v["groups"][0]["free_slots"] = json!(1);
    v["groups"][1]["slot_limit"] = json!(2);
    v["groups"][1]["free_slots"] = json!(0);
    assert!(q.check(&v));
    v["groups"][1]["free_slots"] = json!(1);
    assert!(!q.check(&v));
    v["groups"][1]["free_slots"] = json!(0);
    v["groups"][0]["free_slots"] = json!(3);
    assert!(!q.check(&v));
    v["groups"][0]["free_slots"] = json!(1);
    v["events"][0]["revision"] = json!(1);
    assert!(!q.check(&v));
    v["events"][0]["revision"] = json!(2);
    v["runs"][0]["attempt_log"][0]["extra"] = json!("unknown");
    assert!(!q.check(&v));
}

#[test]
fn historical_receipt_must_match_the_requested_operation() {
    let query = Query::Receipt("lab-key.1");
    assert!(query.check(&receipt()));
    assert!(!Query::Receipt("another").check(&receipt()));
    for (field, bad) in [
        ("before_revision", json!(2)),
        ("synthetic", json!(false)),
        ("action", json!("unknown")),
        ("target", json!("N99")),
        ("affected_runs", json!(2)),
        ("allowed", json!(false)),
    ] {
        let mut v = receipt();
        v["receipt"][field] = bad;
        assert!(!query.check(&v), "{field}");
    }
    let mut v = receipt();
    v["receipt"]["action"] = json!("start");
    assert!(!query.check(&v));
    v["receipt"]["target"] = json!("R002");
    assert!(query.check(&v));
    v["scope"] = json!("alpha");
    assert!(!query.check(&v));
}

#[test]
fn malformed_http_and_redirects_are_not_followed_or_echoed() {
    let raw = frame(r#"{"detail":"private diagnostic"}"#);
    for bad in [
        raw.replace("200 OK", "302 Found"),
        raw.replace("200 OK", "403 Forbidden"),
        raw.replace("application/json", "text/html"),
        raw.replace("Content-Length: ", "Content-Length: 00"),
        raw.replace("Content-Length: ", "Content-Length: 1\r\nContent-Length: "),
        raw.replace(
            "Content-Length: ",
            "Transfer-Encoding: chunked\r\nContent-Length: ",
        ),
    ] {
        assert!(
            !response(bad.as_bytes())
                .unwrap_err()
                .contains("private diagnostic")
        );
    }
    assert!(response(&vec![0; MAX_RESPONSE as usize + 1]).is_err());
}
