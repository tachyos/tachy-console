use super::*;

mod read;

fn parse(cmd: &str, stdin: &str) -> Result<Query, &'static str> {
    let args: Vec<_> = cmd.split_ascii_whitespace().map(str::to_owned).collect();
    Query::parse(&args, stdin.as_bytes())
}

fn envelope(q: &Query, result: Value) -> Value {
    json!({"ok":true,"source":"tachy.factory.lab.v1","scope":"platform","synthetic":true,
           "execution_allowed":false,"resource_lease":false,"input":q.parts().1,"result":result})
}

fn verify_then_mutate(q: &Query, packet: Value, changes: &[(&str, Value)]) {
    assert!(q.check(&packet));
    for (key, value) in changes {
        let mut edited = packet.clone();
        let old = edited.pointer_mut(key).unwrap();
        assert_ne!(*old, *value);
        *old = value.clone();
        assert!(!q.check(&edited), "{key}");
    }
    let mut extra = packet;
    extra["result"]["unknown"] = json!(null);
    assert!(!q.check(&extra));
}

#[test]
fn only_fixed_platform_queries_and_unique_bounded_stdin() {
    for case in [
        "ready",
        "prefix",
        "full",
        "duplicate",
        "stale",
        "cancelled",
        "unused",
        "late_reader",
        "recovered",
        "lost_member",
        "unmetered",
        "corrupt",
        "rebound",
    ] {
        let q = parse(&format!("cell {case}"), "").unwrap();
        assert_eq!(q.parts(), ("cell", &json!({"token_cell":case})));
        let wire = q.request(7316);
        assert!(wire.starts_with("POST /api/lab/token/cell HTTP/1.1\r\n"));
        let body: Value = serde_json::from_str(wire.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(
            body,
            json!({"scope":"platform","input":{"token_cell":case}})
        );
    }
    for bad in [
        "cell",
        "cell demo",
        "cell production",
        "cell -",
        "cell ready other",
        "cell corrupt extra",
        "cell rebounded",
        "cell payload_mismatch",
        "cell registration_changed",
        "gravity",
        "gravity ready",
        "gravity demo extra",
        "gravity - -",
    ] {
        assert!(parse(bad, "").is_err());
    }
    let q = parse("gravity demo", "").unwrap();
    let default = json!({"token_gravity":{"slot_ms":80,"local_ms":110,"busy_kib":0,
                "rate_kib_ms":1,"resident_ranks":2,"fresh":true}});
    assert_eq!(q.parts(), ("gravity", &default));
    assert!(
        q.request(7316)
            .starts_with("POST /api/lab/token/gravity HTTP/1.1\r\n")
    );
    let raw = default.to_string();
    let from_stdin = |s: &str| parse("gravity -", s);
    assert!(from_stdin(&format!("{raw:8192}")).is_ok());
    for bad in [
        format!("{raw:8193}"),
        format!("{raw}{{}}"),
        raw.replace("\"slot_ms\":80", "\"slot_ms\":80,\"slot_ms\":80"),
        raw.replace("\"slot_ms\":80", "\"slot_ms\":-0"),
        raw.replace("\"busy_kib\":0", "\"busy_kib\":0.0"),
        raw.replace("\"fresh\":true", "\"fresh\":1"),
        raw.replace("\"fresh\":true", "\"extra\":false,\"fresh\":true"),
    ] {
        assert_ne!(bad, raw);
        assert!(from_stdin(&bad).is_err(), "{bad}");
    }
    for (key, lo, hi) in [
        ("slot_ms", 0, 600),
        ("local_ms", 0, 600),
        ("busy_kib", 0, 32),
        ("rate_kib_ms", 1, 64),
        ("resident_ranks", 0, 4),
    ] {
        for n in [lo - 1, lo, hi, hi + 1] {
            let mut input = default.clone();
            input["token_gravity"][key] = json!(n);
            assert_eq!(
                from_stdin(&input.to_string()).is_ok(),
                (lo..=hi).contains(&n)
            );
        }
    }
}

#[test]
fn reconcile_real_counts_without_filling_missing_metering() {
    let q = parse("cell unmetered", "").unwrap();
    let members: Vec<_> = [30, 40, 60, 100]
        .into_iter()
        .enumerate()
        .map(|(n, ms)| {
            json!({
                "node":n+1,"prepared":true,"active":true,"visible_ms":ms,
                "copied_bytes":12288,"unread_bytes":0,"readers":3,"released":true
            })
        })
        .collect();
    let result = json!({"schema":"tachy.token.cell.v1","source":"host-process","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"case":"unmetered","members":members,
        "scope":["C1","G1",1,"alpha","alpha-one","T001",1,2,"host-window-sum-2-v1","u8-v1"],
        "slot_ms":80,"processes":{"spawned":4,"distinct":4,"reaped":4},
        "reference_output":[87,131,218],
        "checks":{"committed":true,"first_open":true,"ready":true,"held_at_cancel":false,
           "held_at_110":false,"cleanup_ms":110,"free_with_beta":1,"egress_before_bytes":49152,
           "egress_after_bytes":0},
        "totals":{"first_active":4,"active":4,"visible":4,"starts":1,"start_ms":100,"extra_ms":20,
           "copied_bytes":49152,"unread_bytes":0,"readers":12,"logical_input":45,"exact_reuse":null,
           "prefill":null,"output":3,"beta_held":true,"pending_devices":0,"first_difference":"usage_gap"}});
    verify_then_mutate(
        &q,
        envelope(&q, result),
        &[
            ("/scope", json!("alpha")),
            ("/result/scope/3", json!("beta")),
            ("/input/token_cell", json!("ready")),
            ("/result/processes/reaped", json!(3)),
            ("/result/source", json!("projection")),
            ("/result/synthetic", json!(false)),
            ("/result/checks/free_with_beta", json!(2)),
            ("/result/members/1/node", json!(1)),
            ("/result/members/3/visible_ms", json!(null)),
            ("/result/reference_output/0", json!(88)),
            ("/result/totals/logical_input", json!(180)),
            ("/result/totals/output", json!(12)),
            ("/result/totals/exact_reuse", json!(0)),
            ("/result/totals/prefill", json!(45)),
        ],
    );
}

#[test]
fn gravity_matches_order_shared_egress_and_minimum_evaluation() {
    let q = parse("gravity demo", "").unwrap();
    let rows: Vec<_> = [
        (
            "A",
            "G1",
            80,
            [110, 120, 140, 180],
            180,
            100,
            48,
            false,
            "on_demand",
            1,
        ),
        ("B", "G2", 110, [0; 4], 110, 0, 0, false, "local", 2),
        (
            "C",
            "G1",
            80,
            [30, 40, 60, 100],
            100,
            20,
            48,
            true,
            "overlap",
            1,
        ),
        ("D", "G1", 80, [0, 0, 36, 76], 80, 0, 24, true, "overlap", 1),
        ("E", "G1", 80, [0, 0, 36, 76], 80, 0, 24, true, "overlap", 2),
        ("F", "G1", 80, [0, 0, 36, 76], 80, 0, 24, true, "overlap", 1),
    ]
    .into_iter()
    .map(|(p, g, s, v, t, e, c, b, r, n)| {
        json!({"policy":p,"group":g,"slot_ms":s,
        "visible_ms":v,"start_ms":t,"extra_ms":e,"copy_kib":c,"preload":b,"reason":r,"evaluated":n})
    })
    .collect();
    let result = json!({"schema":"tachy.token.gravity.v1","source":"projection","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"inputs":q.parts().1["token_gravity"],"rows":rows});
    verify_then_mutate(
        &q,
        envelope(&q, result),
        &[
            ("/execution_allowed", json!(true)),
            ("/result/resource_lease", json!(true)),
            ("/result/inputs/fresh", json!(false)),
            ("/result/rows/4/policy", json!("D")),
            ("/result/rows/2/preload", json!(false)),
            ("/result/rows/5/evaluated", json!(2)),
            ("/result/rows/3/visible_ms/3", json!(75)),
            ("/result/rows/0/start_ms", json!(100)),
            ("/result/rows/1/group", json!("G1")),
            ("/result/rows/4/copy_kib", json!(48)),
        ],
    );
}

#[test]
fn stale_hint_keeps_unknowns_even_if_all_local() {
    let raw = json!({"token_gravity":{"slot_ms":200,"local_ms":0,"rate_kib_ms":64,
                    "busy_kib":0,"resident_ranks":4,"fresh":false}});
    let q = parse("gravity -", &raw.to_string()).unwrap();
    let rows: Vec<_> = ["A", "B", "C", "D", "E", "F"]
        .map(|p| {
            json!({"policy":p,"group":"G2","slot_ms":0,
        "visible_ms":null,"start_ms":null,"extra_ms":null,"copy_kib":null,"preload":false,
        "reason":"stale","evaluated":1})
        })
        .to_vec();
    let result = json!({"schema":"tachy.token.gravity.v1","source":"projection","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"inputs":raw["token_gravity"],"rows":rows});
    verify_then_mutate(
        &q,
        envelope(&q, result),
        &[
            ("/result/rows/5/start_ms", json!(0)),
            ("/result/rows/1/evaluated", json!(2)),
            ("/result/rows/4/visible_ms", json!([0, 0, 0, 0])),
        ],
    );
}

#[test]
fn stdin_marker_is_specific_to_the_gravity_command_and_does_not_relax_lab_guards() {
    let rejected = |args: &str| {
        crate::run(args.split_ascii_whitespace().map(str::to_owned).collect()).unwrap_err()
    };
    let url = "--url http://127.0.0.1:7314";
    assert_eq!(
        rejected(&format!("{url} lab gravity -")),
        super::super::BAD_URL
    );
    for cmd in [
        "lab gravity - -",
        "lab gravity demo -",
        "lab cell -",
        "lab cell ready -",
        "lab delivery -",
    ] {
        assert_eq!(
            rejected(&format!("{url} {cmd}")),
            "unknown, repeated or empty option"
        );
    }
    for cmd in ["lab gravity -", "lab cell ready"] {
        for flags in [
            "--session-file dummy",
            "--body-file dummy",
            "--generation 1",
            "--limit 1",
        ] {
            assert_eq!(
                rejected(&format!("{flags} {url} {cmd}")),
                "lab queries do not accept credentials, paging or --body-file"
            );
        }
    }
}
