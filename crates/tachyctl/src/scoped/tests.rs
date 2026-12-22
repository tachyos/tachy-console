use super::*;
use serde_json::Value;
use tachy_console_contracts::tenancy::Scope;

fn scope(tenant: &str) -> Value {
    let s = Scope {
        tenant_id: tenant.into(),
        project_id: "campus".into(),
        isolation_domain: "campus-retrieval".into(),
        policy_revision: "policy-17".into(),
    };
    json!({"scope":s,"scope_digest":s.digest().unwrap()})
}

fn response() -> Value {
    json!({"ok":true,"mode":"synthetic-preview","resource_lease":false,
        "authority":"reference-only","execution_allowed":false,
        "generation":5,"session_expires_at_ms":120})
}

fn session() -> Value {
    let mut s = response();
    let a = scope("tenant-a");
    s["subject"] = json!("human:operator");
    s["scopes"] = json!([a, scope("tenant-b")]);
    s["active"] = a["scope"].clone();
    s
}

fn page() -> Value {
    let mut v = response();
    let a = &scope("tenant-a")["scope"];
    v["page"] = json!({"generation":5,"scope":a,"query":"providers","total":2,
        "rows":[{"scope":a,"status":"unobserved","object_id":"provider:small","cell":"cell-east"}],
        "next_cursor":"d".repeat(64),"observed_at_ms":51});
    v
}

fn quality() -> Value {
    let mut v = response();
    let row = json!({
        "factory":"token","scope":scope("tenant-a")["scope"],"generation":5,"status":"qualified",
        "execution_allowed":false,"observed_at_ms":90,"valid_until_ms":100,"run_epoch":0,
        "quality_revision":1,"attempts":2,"late_attempts":0,"resource_usage_partial":false,
        "data_only":0,"rejected":1,"failed":0,"canceled":0,"uncertain":0,"pending":0,
        "qualified_output_units":24,"qualified_tasks":0,
        "resource_usage":{"cpu_millis":32,"gpu_millis":15,"network_bytes":100,
                          "hbm_bytes":2,"dram_bytes":5,"nvme_bytes":3}
    });
    let mut agent = row.clone();
    agent["factory"] = json!("agent");
    agent["status"] = json!("pending");
    agent["quality_revision"] = json!(0);
    agent["pending"] = json!(1);
    agent["qualified_output_units"] = json!(0);
    v["source"] = json!("loom-quality-ledger-synthetic");
    v["rows"] = json!([row, agent]);
    v
}

fn verified(path: &str, input: &Value, response: Value, current: &Value) -> Result<Value, String> {
    checked_response(path, input, response, current, 91)
}

#[test]
fn current_session_and_selected_scope_are_checked_independently() {
    let s = session();
    let mut selection = response();
    selection["active"] = s["active"].clone();
    let req = json!({"generation":4,"scope_digest":s["scopes"][0]["scope_digest"]});
    assert_eq!(
        verified(SELECT, &req, selection.clone(), &s).unwrap(),
        selection
    );
    let mut wrong_scope = selection.clone();
    wrong_scope["active"] = scope("tenant-b")["scope"].clone();
    assert!(verified(SELECT, &req, wrong_scope, &s).is_err());
    for (key, value) in [
        ("generation", json!(5)),
        ("scope_digest", s["scopes"][1]["scope_digest"].clone()),
    ] {
        let mut wrong = req.clone();
        wrong[key] = value;
        assert!(verified(SELECT, &wrong, selection.clone(), &s).is_err());
    }
    for (field, bad) in [
        ("subject", json!("human:other")),
        ("generation", json!(6)),
        ("session_expires_at_ms", json!(119)),
        ("active", scope("tenant-b")["scope"].clone()),
        ("scopes", json!([])),
    ] {
        let mut changed = s.clone();
        changed[field] = bad;
        assert!(verified(SELECT, &req, selection.clone(), &changed).is_err());
    }
    let mut changed = s.clone();
    changed["scopes"][0]["scope_digest"] = json!("d".repeat(64));
    assert!(verified(SELECT, &req, selection, &changed).is_err());
}

#[test]
fn page_must_match_the_request_and_the_session_read_after_it() {
    let s = session();
    let mut req = json!({"generation":5,"query":"providers","limit":1,"cursor":null});
    let first = page();
    assert_eq!(verified(QUERY, &req, first.clone(), &s).unwrap(), first);
    for (path, value) in [
        ("/mode", json!("production")),
        ("/authority", json!("other")),
        ("/resource_lease", json!(true)),
        ("/ok", json!(false)),
        ("/execution_allowed", json!(true)),
        ("/generation", json!(6)),
        ("/session_expires_at_ms", json!(91)),
        ("/page/scope", scope("tenant-b")["scope"].clone()),
        ("/page/rows/0/scope", scope("tenant-b")["scope"].clone()),
        ("/page/generation", json!(4)),
        ("/page/query", json!("audit")),
        ("/page/total", json!(0)),
        ("/page/observed_at_ms", json!(92)),
        ("/page/next_cursor", Value::Null),
        ("/page/rows", json!([])),
        (
            "/page/rows",
            json!([first["page"]["rows"][0], first["page"]["rows"][0]]),
        ),
    ] {
        let mut bad = first.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(verified(QUERY, &req, bad, &s).is_err(), "{path}");
    }
    let mut bad = first.clone();
    bad["error"] = json!("must not print me");
    assert!(
        !verified(QUERY, &req, bad, &s)
            .unwrap_err()
            .contains("print me")
    );
    for key in ["generation", "active", "session_expires_at_ms"] {
        let mut changed = s.clone();
        changed[key] = Value::Null;
        assert!(verified(QUERY, &req, first.clone(), &changed).is_err());
    }
    req["cursor"] = first["page"]["next_cursor"].clone();
    assert!(verified(QUERY, &req, first.clone(), &s).is_err());
    let mut second = page();
    second["page"]["next_cursor"] = Value::Null;
    assert_eq!(verified(QUERY, &req, second.clone(), &s).unwrap(), second);
}

#[test]
fn quality_windows_counts_and_late_usage_are_bound() {
    let req = json!({"generation":5});
    let s = session();
    let original = quality();
    assert_eq!(
        verified(QUALITY, &req, original.clone(), &s).unwrap(),
        original
    );
    for (path, bad) in [
        ("/rows/1/scope", scope("tenant-b")["scope"].clone()),
        ("/rows/1/generation", json!(3)),
        ("/rows/0/factory", json!("agent")),
        ("/rows/0/quality_revision", json!(0)),
        ("/rows/1/qualified_tasks", json!(1)),
        ("/rows/0/rejected", json!(2)),
        ("/rows/0/failed", json!(u64::MAX)),
        ("/rows/1/quality_revision", json!(1)),
        ("/rows/0/late_attempts", json!(1)),
        ("/rows/1/resource_usage_partial", json!(true)),
        ("/rows/0/late_attempts", json!("1")),
        ("/rows/0/valid_until_ms", json!(91)),
        ("/rows/0/valid_until_ms", json!(121)),
        ("/rows/0/observed_at_ms", json!(89)),
        ("/rows/1/observed_at_ms", json!(92)),
        ("/rows/0/resource_usage/cpu_millis", json!(-1)),
        ("/rows/1/execution_allowed", json!(true)),
    ] {
        let mut changed = original.clone();
        *changed.pointer_mut(path).unwrap() = bad;
        assert!(verified(QUALITY, &req, changed, &s).is_err(), "{path}");
    }
    let mut partial = original;
    partial["rows"][0]["attempts"] = json!(3);
    partial["rows"][0]["late_attempts"] = json!(1);
    partial["rows"][0]["resource_usage_partial"] = json!(true);
    let shown = verified(QUALITY, &req, partial, &s).unwrap();
    let usage = &shown["rows"][0]["resource_usage"];
    assert_eq!(usage["gpu_millis"], 15);
    assert_eq!(usage["cpu_millis"], Value::Null);
    assert_eq!(shown["rows"][1]["resource_usage"]["cpu_millis"], 32);
}

#[test]
fn preview_response_cannot_mix_plans_across_scopes() {
    let s = session();
    let req = json!({"generation":5,"draft":{"tenant_id":"tenant-a","policy_revision":"policy-17","author":"human:operator","expires_at_ms":110}});
    let mut p = response();
    p["plan"] = json!({"scope":s["active"],"scope_digest":s["scopes"][0]["scope_digest"],
        "plan_revision":"a".repeat(64),"authorization_digest":"b".repeat(64),"intent_digest":"c".repeat(64),
        "plan_id":format!("preview:v1:{}","c".repeat(64)),"expires_at_ms":110,
        "inference_plan_ref":null,"backend_variant_ref":null});
    assert_eq!(verified(PREVIEW, &req, p.clone(), &s).unwrap(), p);
    for (key, value) in [
        ("scope", scope("tenant-b")["scope"].clone()),
        ("scope_digest", scope("tenant-b")["scope_digest"].clone()),
        ("plan_id", json!("preview:v1:stale")),
        ("expires_at_ms", json!(111)),
    ] {
        let mut changed = p.clone();
        changed["plan"][key] = value;
        assert!(verified(PREVIEW, &req, changed, &s).is_err(), "{key}");
    }
}

#[test]
fn one_readback_no_post_retry_or_output_on_session_change() {
    let req = json!({"generation":5,"query":"providers","limit":1,"cursor":null});
    for changed in [false, true] {
        let mut calls = Vec::new();
        let v = exchange(
            QUERY,
            Some(&req),
            |path, body| {
                calls.push(path.to_owned());
                if path == QUERY {
                    assert_eq!(serde_json::from_slice::<Value>(body.unwrap()).unwrap(), req);
                    Ok(page())
                } else {
                    assert!(body.is_none());
                    let mut s = session();
                    if changed {
                        s["generation"] = json!(6);
                    }
                    Ok(s)
                }
            },
            || Ok(91),
        );
        assert_eq!(v.is_ok(), !changed);
        assert_eq!(calls, [QUERY, SESSION]);
    }
    let mut n = 0;
    let mut empty = session();
    empty["active"] = Value::Null;
    empty["generation"] = json!(0);
    assert_eq!(
        exchange(
            SESSION,
            None,
            |_, _| {
                n += 1;
                Ok(empty.clone())
            },
            || Ok(91)
        )
        .unwrap(),
        empty
    );
    assert_eq!(n, 1);
    let mut expired = session();
    expired["session_expires_at_ms"] = json!(91);
    assert!(exchange(SESSION, None, |_, _| Ok(expired.clone()), || Ok(91)).is_err());
    assert!(
        exchange(
            QUERY,
            Some(&req),
            |path, _| if path == QUERY {
                Ok(page())
            } else {
                Err("unavailable".into())
            },
            || Ok(91)
        )
        .is_err()
    );
}
