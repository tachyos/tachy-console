//! Independent evidence for two failures with identical byte counts. The
//! first difference must remain distinguishable from stale and unused.
use super::*;

fn stopped(case: &str, last: Option<u64>, difference: &str) -> Value {
    let members: Vec<_> = [Some(30), Some(40), Some(60), last]
        .into_iter()
        .enumerate()
        .map(|(i, time)| {
            json!({
                "node":i+1,"prepared":true,"active":true,"released":true,
                "visible_ms":time,"copied_bytes":12288,"unread_bytes":12288,"readers":0
            })
        })
        .collect();
    json!({
        "schema":"tachy.token.cell.v1","source":"host-process","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"case":case,"slot_ms":80,
        "scope":["C1","G1",1,"alpha","alpha-one","T001",1,2,"host-window-sum-2-v1","u8-v1"],
        "processes":{"spawned":4,"distinct":4,"reaped":4},"members":members,"reference_output":[],
        "checks":{"committed":true,"first_open":true,"ready":true,
          "held_at_cancel":false,"held_at_110":false,"cleanup_ms":110,
          "free_with_beta":1,"egress_before_bytes":49152,"egress_after_bytes":0},
        "totals":{"first_active":4,"active":4,"visible":if last.is_some(){4}else{3},
          "starts":0,"start_ms":null,"extra_ms":null,"copied_bytes":49152,
          "unread_bytes":49152,"readers":0,"logical_input":0,"exact_reuse":0,
          "prefill":0,"output":0,"beta_held":true,"pending_devices":0,
          "first_difference":difference}
    })
}

#[test]
fn failures_never_share_a_reason_even_when_every_counter_matches() {
    for (case, last, reason, other) in [
        ("corrupt", None, "payload_mismatch", "stale_registration"),
        ("stale", None, "stale_registration", "payload_mismatch"),
        ("rebound", Some(100), "registration_changed", "no_consumer"),
        ("unused", Some(100), "no_consumer", "registration_changed"),
    ] {
        let q = parse(&format!("cell {case}"), "").unwrap();
        let packet = envelope(&q, stopped(case, last, reason));
        verify_then_mutate(
            &q,
            packet,
            &[
                ("/result/totals/first_difference", json!(other)),
                ("/result/totals/first_difference", Value::Null),
                (
                    "/result/members/3/visible_ms",
                    if last.is_some() {
                        Value::Null
                    } else {
                        json!(100)
                    },
                ),
                ("/result/totals/starts", json!(1)),
                ("/result/totals/start_ms", json!(100)),
                ("/result/totals/readers", json!(1)),
                ("/result/members/3/readers", json!(1)),
                ("/result/reference_output", json!([87, 131, 218])),
                ("/result/totals/exact_reuse", Value::Null),
                ("/result/totals/prefill", json!(45)),
                ("/result/checks/free_with_beta", json!(2)),
                ("/result/checks/egress_after_bytes", json!(4096)),
                ("/result/checks/cleanup_ms", json!(100)),
                ("/result/processes/reaped", json!(3)),
            ],
        );
    }
}

#[test]
fn copied_but_rejected_page_is_not_a_refund() {
    for report in [
        stopped("corrupt", None, "payload_mismatch"),
        stopped("rebound", Some(100), "registration_changed"),
    ] {
        let q = parse(&format!("cell {}", report["case"].as_str().unwrap()), "").unwrap();
        let mut packet = envelope(&q, report);
        assert!(q.check(&packet));
        for key in ["copied_bytes", "unread_bytes"] {
            // Even a mutually consistent member and total must account for the
            // final 4096 bytes that reached the buffer before rejection.
            packet["result"]["members"][3][key] = json!(8192);
            packet["result"]["totals"][key] = json!(45056);
        }
        assert!(!q.check(&packet));
    }
}

#[test]
fn all_four_visible_does_not_authorize_reading_after_rebinding() {
    let q = parse("cell rebound", "").unwrap();
    let mut result = stopped("rebound", Some(100), "registration_changed");
    let fault = envelope(&q, result.clone());
    for member in result["members"].as_array_mut().unwrap() {
        member["readers"] = json!(3);
        member["unread_bytes"] = json!(0);
    }
    for (field, value) in [
        ("starts", 1),
        ("start_ms", 100),
        ("extra_ms", 20),
        ("readers", 12),
        ("unread_bytes", 0),
        ("logical_input", 45),
        ("prefill", 45),
        ("output", 3),
    ] {
        result["totals"][field] = json!(value);
    }
    result["reference_output"] = json!([87, 131, 218]);
    assert!(!q.check(&envelope(&q, result.clone())));
    result["case"] = json!("ready");
    result["totals"]["first_difference"] = Value::Null;
    let healthy = parse("cell ready", "").unwrap();
    let ready = envelope(&healthy, result);
    assert!(healthy.check(&ready));
    assert!(q.check(&fault));
    assert!(!q.check(&ready));
    assert!(!healthy.check(&fault));
    assert!(healthy.check(&ready));
}

#[test]
fn both_read_reports_check_every_field_before_display() {
    fn check_fields(q: &Query, packet: &Value, path: &str) {
        let mut changed = packet.clone();
        let current = changed.pointer_mut(path).unwrap();
        match packet.pointer(path).unwrap() {
            Value::Object(obj) => {
                current["unexpected"] = Value::Null;
                for key in obj.keys() {
                    check_fields(q, packet, &format!("{path}/{key}"));
                }
            }
            Value::Array(items) => {
                current.as_array_mut().unwrap().push(Value::Null);
                for index in 0..items.len() {
                    check_fields(q, packet, &format!("{path}/{index}"));
                }
            }
            Value::Null => *current = json!(0),
            _ => *current = Value::Null,
        }
        assert!(!q.check(&changed), "unchecked evidence at {path}");
    }

    for (case, last, reason) in [
        ("corrupt", None, "payload_mismatch"),
        ("rebound", Some(100), "registration_changed"),
    ] {
        let q = parse(&format!("cell {case}"), "").unwrap();
        let packet = envelope(&q, stopped(case, last, reason));
        assert!(q.check(&packet));
        check_fields(&q, &packet, "");
        cell::display(&packet["result"]);
    }
}
