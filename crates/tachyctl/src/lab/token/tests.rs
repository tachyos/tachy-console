use super::*;

fn args(s: &str) -> Vec<String> {
    s.split_ascii_whitespace().map(str::to_owned).collect()
}

fn query(s: &str) -> Query {
    Query::parse(&args(s), io::empty()).unwrap()
}

fn envelope(q: &Query, result: Value) -> Value {
    json!({"ok":true,"source":"tachy.factory.lab.v1","scope":"platform","synthetic":true,
           "execution_allowed":false,"resource_lease":false,"input":q.parts().1,"result":result})
}

#[test]
fn token_requests_are_fixed_local_platform_posts() {
    for cmd in [
        "cost A",
        "cost B",
        "cost zero",
        "cost owned",
        "cost production",
        "cost inclusive",
        "prepare demo",
        "delivery four unused passed",
        "delivery retry2 ready late",
        "delivery retry3 ready failed",
        "delivery single8 ready pending",
    ] {
        let q = query(cmd);
        let wire = q.request(17625);
        let (head, body) = wire.split_once("\r\n\r\n").unwrap();
        assert_eq!(
            head,
            format!(
                "POST /api/lab/token/{} HTTP/1.1\r\nHost: 127.0.0.1:17625\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close",
                cmd.split(' ').next().unwrap(),
                body.len()
            )
        );
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            json!({"scope":"platform","input":q.parts().1})
        );
    }
    assert_eq!(query("cost zero").parts().1["qualified_tps"], 0);
    assert_eq!(query("cost B").parts().1["price"]["kind"], "B");
    assert_eq!(
        query("cost inclusive").parts().1["purchase"],
        json!({"kind":"inclusive","hourly":"400"})
    );
    assert_eq!(
        query("cost owned").parts().1["purchase"]["energy"],
        json!({"kind":"it","kw":"24","pue":"1.25"})
    );
    let body = json!({"schema":"tachy.token.cost.v1","environment":"production"});
    assert_eq!(query("cost production").parts().1, &body);
}

#[test]
fn unrecognized_sources_commands_and_options_fail_before_connecting() {
    for line in [
        "cost",
        "cost file",
        "cost - extra",
        "cost A B",
        "prepare",
        "prepare demo extra",
        "prepare ./request.json",
        "delivery retry2 cancelled pending",
        "delivery four unknown passed",
        "delivery four ready unknown",
        "delivery dual4 ready passed",
        "delivery single8 ready",
        "delivery four ready passed extra",
    ] {
        assert!(Query::parse(&args(line), io::empty()).is_err(), "{line}");
    }
    for line in [
        "lab cost - --session-file never",
        "lab prepare - --session-file never",
        "lab prepare demo --body-file never",
        "lab cost - --body-file never",
        "lab delivery four ready passed --cursor cursor",
        "lab cost A --limit 1",
        "--generation 1 lab delivery four ready passed",
    ] {
        assert!(
            crate::run(args(line))
                .unwrap_err()
                .starts_with("lab queries do not accept"),
            "{line}"
        );
    }
    for line in [
        "lab receipt -",
        "lab delivery four - pending",
        "--url http://localhost:12345 lab cost -",
    ] {
        assert!(crate::run(args(line)).is_err(), "{line}");
    }
}

#[test]
fn stdin_consumes_only_one_strict_request_at_most_8192_bytes() {
    let q = query("cost A");
    let input = q.parts().1;
    let raw = input.to_string();
    let padded = format!("{raw:<8192}");
    let parse = |body: &str| Query::parse(&args("cost -"), body.as_bytes());
    assert_eq!(parse(&padded).unwrap().parts().1, input);
    for invalid in [
        String::new(),
        padded + " ",
        raw.clone() + "{}",
        format!("[{raw}]"),
        raw.replace(
            "\"environment\":",
            "\"environment\":\"demo\",\"environment\":",
        ),
        raw.replace("\"kind\":\"A\"", "\"kind\":\"A\",\"extra\":true"),
        raw.replace("\"rent\":\"12\"", "\"rent\":12"),
        raw.replace("\"80\"", "\"101\""),
        raw.replace("10000", "true"),
        raw.replace("demo", "production"),
    ] {
        assert!(parse(&invalid).is_err());
    }
}

#[test]
fn production_does_not_accept_demo_results_or_unbound_fields() {
    let q = query("cost production");
    let sample = envelope(
        &q,
        json!({
            "schema":"tachy.token.cost.report.v1","environment":"production","synthetic":false,
            "execution_allowed":false,"resource_lease":false,"settled":null,
            "missing":["cost_profile","qualified_usage","price","settlement"],
            "inputs":null,"window_seconds":null,"nodes":null,"cards":null,"currency":null,
            "tax":null,"qualified":null,"cost":null,"parts":null,"unit":null,
            "unit_state":"missing","selected":null,"quotes":null,"capacity_state":"unmeasured"
        }),
    );
    assert!(q.check(&sample));
    for (path, val) in [
        ("/synthetic", json!(false)),
        ("/resource_lease", json!(true)),
        ("/execution_allowed", json!(true)),
        ("/scope", json!("alpha")),
        ("/input/environment", json!("demo")),
        ("/result/cost", json!("0.00")),
        ("/result/inputs", json!({})),
        ("/result/synthetic", json!(true)),
        ("/result/missing", json!([])),
        ("/result/settled", json!(0)),
    ] {
        let mut v = sample.clone();
        *v.pointer_mut(path).unwrap() = val;
        assert!(!q.check(&v), "{path}");
    }
    for path in ["", "/input", "/result"] {
        let mut v = sample.clone();
        v.pointer_mut(path).unwrap()["extra"] = json!("unexpected");
        assert!(!q.check(&v));
    }
}

#[test]
fn display_requires_the_full_demo_and_matching_cost_units() {
    let q = query("cost A");
    let sample = envelope(
        &q,
        json!({
            "schema":"tachy.token.cost.report.v1","environment":"demo","synthetic":true,
            "execution_allowed":false,"resource_lease":false,"settled":null,"missing":["settlement"],
            "inputs":q.parts().1,"window_seconds":3600,"nodes":4,"cards":32,
            "currency":"CNY","tax":"pre_tax","qualified":36000000,"cost":"400.00",
            "parts":{"rental":"384.00","depreciation":null,"power":null,"other":"16.00",
                "inclusive":null,"rounding":"0.00"},"unit":"11.11","unit_state":"available",
            "selected":"A","capacity_state":"unmeasured",
            "quotes":{"A":{"normal":"2","hit":"0.04","output":"8","blended":"12.32","quote":"443.52",
                   "delta":"43.52","breakeven":9019,"breakeven_state":"finite"},
                "B":{"normal":"1","hit":"0.02","output":"4","blended":"6.16","quote":"221.76",
                   "delta":"-178.24","breakeven":18038,"breakeven_state":"finite"},"custom":null}
        }),
    );
    assert!(q.check(&sample));
    for (path, val) in [
        ("/result/inputs/price/kind", json!("B")),
        ("/result/qualified", json!(36)),
        ("/result/cost", json!("-0.00")),
        ("/result/unit", json!(11)),
        ("/result/unit", json!("99.99")),
        ("/result/quotes/A/blended", json!("9.00")),
        ("/result/parts/power", json!("0.00")),
        ("/result/parts/rental", json!("0.00")),
        ("/result/quotes/B/hit", json!("0")),
        ("/result/quotes/A/quote", json!("400.00")),
        ("/result/quotes/B/delta", json!("-0178.24")),
        ("/result/quotes/A/breakeven", json!(false)),
        ("/result/quotes/custom", json!({})),
        ("/result/selected", json!("B")),
    ] {
        let mut v = sample.clone();
        *v.pointer_mut(path).unwrap() = val;
        assert!(!q.check(&v), "{path}");
    }
}

#[test]
fn delivery_requires_complete_and_consistent_evidence_even_without_a_winner() {
    let q = query("delivery single8 ready pending");
    let group = json!({"cell":"C1","free_slots":0,"generation":1,"id":"G1",
        "members":[1,2,3,4,5,6,7,8],"pending_gpus":0,"ready":true,"ready_members":8,"slot_limit":2,"state":"ready"});
    let failed = json!({"cell":"C1","free_slots":0,"generation":2,"id":"G1",
        "members":[1,2,3,4,5,6,7,8],"pending_gpus":64,"ready":false,"ready_members":7,"slot_limit":2,"state":"fenced"});
    let attempt = json!({
        "attempt":1,"revision":1,"group":"G1","members":group["members"],"cards":64,"offset_ms":0,
        "generation":1,"outcome":"interrupted","published":false,"queue_ms":80,"dispatch_ms":100,
        "compute_ms":220,"device_ms":14080,"prefill_ms":null,"decode_ms":null,
        "supply":{"logical_tokens":45,"visible_tokens":45,"unused_tokens":0,"consumed_tokens":45,
             "allowed":true,"reason":"ready","complete_shards":4,"released":true,"completed_readers":12,
             "transferred_bytes":49152,"unused_bytes":0,"data_ready_ms":100,"start_ms":100,"blocked_ms":20},
        "stages":[{"name":"queue","at_ms":0},{"name":"supply","at_ms":100},{"name":"prefill","at_ms":null},
            {"name":"decode","at_ms":null},{"name":"commit","at_ms":null},{"name":"confirm","at_ms":null},
            {"name":"review","at_ms":null}]
    });
    let sample = envelope(
        &q,
        json!({
            "schema":"tachy.token.delivery.v1","synthetic":true,"dataset":"single8","case":"ready",
            "layout":"single8","quality":"pending","revision":2,"source_requests":100,"groups":[failed],
            "trace":[{"revision":1,"action":"initial","target":"R001","online_gpus":64,"pending_gpus":0,
                         "ready_groups":1,"groups":[group],"device_ms":14080,"deliveries":0},
                     {"revision":2,"action":"fail","target":"N1","online_gpus":56,"pending_gpus":64,
                         "ready_groups":0,"groups":[failed],"device_ms":14080,"deliveries":0}],
            "requests":[{"id":"R001","project":"alpha-one","tenant":"alpha","mode":"online","model":null,
                "tokenizer":null,"result_key":"host-v1/single8/alpha/alpha-one/token/R001/whole","attempts":[attempt],
                "device_ms":14080,"lost_device_ms":14080,"deliveries":0,"delivery_window":null,"review_window":null,
                "delivered_tokens":0,"qualified_at_close":0,"qualified_tokens":0,"next_window_tokens":0,
                "pending_tokens":0,"quality":"unrated"}]
        }),
    );
    assert!(q.check(&sample));
    for (path, val) in [
        ("/groups/0/ready", json!(true)),
        ("/trace/1/pending_gpus", json!(0)),
        ("/trace/1/groups/0/ready_members", json!(8)),
        ("/requests/0/project", json!("beta-one")),
        ("/requests/0/qualified_tokens", json!(89)),
        ("/requests/0/attempts/0/published", json!(true)),
        ("/requests/0/attempts/0/supply/completed_readers", json!(11)),
        ("/requests/0/attempts/0/stages/4/at_ms", json!(123)),
    ] {
        let mut v = sample.clone();
        *v["result"].pointer_mut(path).unwrap() = val;
        assert!(!q.check(&v), "{path}");
    }
}
#[test]
fn statements_keep_the_demo_scope_and_reject_incomplete_or_duplicate_inputs() {
    for kind in ["allocation", "billing"] {
        let original = query(&format!("{kind} demo"));
        let text = original.parts().1.to_string();
        let command = args(&format!("{kind} -"));
        let repeated = Query::parse(&command, text.as_bytes()).unwrap();
        assert_eq!(repeated.parts(), original.parts());
        assert!(
            repeated
                .request(7337)
                .starts_with(&format!("POST /api/lab/token/{kind} HTTP/1.1\r\n"))
        );
        assert!(
            Query::parse(
                &command,
                format!("{{\"repeat\":false,{}", &text[1..]).as_bytes()
            )
            .is_err()
        );
        assert!(Query::parse(&command, format!("{text}{}", " ".repeat(8192)).as_bytes()).is_err());
        assert!(Query::parse(&command, &b"{}"[..]).is_err());
        assert!(Query::parse(&args(&format!("{kind} production")), io::empty()).is_err());
        assert!(!repeated.check(&envelope(&repeated, json!({"synthetic":true}))));
    }
    let q = query("allocation demo");
    let mut v = q.parts().1.clone();
    v["beta_weight"] = Value::Null;
    let command = args("allocation -");
    assert!(Query::parse(&command, v.to_string().as_bytes()).is_ok());
    v.as_object_mut().unwrap().remove("beta_weight");
    assert!(Query::parse(&command, v.to_string().as_bytes()).is_err());
}

#[test]
fn signed_margin_does_not_relax_the_other_lab_inputs() {
    use super::super::Unique;
    assert!(serde_json::from_str::<Unique>(r#"{"margin":-40152}"#).is_err());
    assert!(serde_json::from_str::<Unique<true>>(r#"{"margin":-40152}"#).is_ok());
    for invalid in [
        r#"{"margin":-0}"#,
        r#"{"margin":-1.0}"#,
        r#"{"margin":0,"margin":-1}"#,
    ] {
        assert!(serde_json::from_str::<Unique<true>>(invalid).is_err());
    }
    let mut src = query("billing demo").parts().1.clone();
    src["repeat"] = json!(true);
    assert!(Query::parse(&args("billing -"), src.to_string().as_bytes()).is_err());
    src["revision"] = json!(4);
    assert!(Query::parse(&args("billing -"), src.to_string().as_bytes()).is_ok());
}
