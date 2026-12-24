//! Frozen C43/C44 observations. The historical trace skips revisions occupied
//! solely by package bookkeeping. Never accept an arbitrary action or target.
use super::{Value, fields, json};

fn event(dataset: &str, action: &str, target: &str, first: bool) -> bool {
    if first {
        return action == "initial" && target == if dataset == "four" { "G1" } else { "R001" };
    }
    if dataset == "four" {
        return matches!(target, "T001" | "T002" | "T003")
            && matches!(
                action,
                "start" | "finish" | "blocked" | "cancelled" | "unused"
            );
    }
    match action {
        "fail" => target == "N1" || (dataset == "retry3" && target == "N3"),
        "recover" => {
            dataset != "single8" && (target == "N1" || (dataset == "retry3" && target == "N3"))
        }
        "drain" => dataset == "retry3" && target == "N1",
        "retry" | "start" | "finish" => dataset != "single8" && target == "R001",
        "reprobe" | "stage" | "publish" | "canary" | "activate" | "revert" => {
            dataset == "retry3" && target == "G1"
        }
        "reset" => dataset == "retry3" && target == "dual4",
        _ => false,
    }
}

pub(super) fn check(report: &Value) -> bool {
    let Some(trace) = report["trace"].as_array() else {
        return false;
    };
    let dataset = report["dataset"].as_str().unwrap_or_default();
    let (length, revision) = match dataset {
        "four" if report["case"] == "ready" => (7, 7),
        "four" => (4, 4),
        "retry2" => (6, 6),
        "retry3" => (17, 28),
        "single8" => (2, 2),
        _ => return false,
    };
    if trace.len() != length
        || report["revision"] != revision
        || trace.last().is_none_or(|last| {
            last["revision"] != report["revision"] || last["groups"] != report["groups"]
        })
    {
        return false;
    }
    let four = dataset == "four";
    let single = dataset == "single8";
    let retry2 = dataset == "retry2";
    let members = if single {
        json!([1, 2, 3, 4, 5, 6, 7, 8])
    } else {
        json!([1, 2, 3, 4])
    };
    let dual = !four && !single;
    let mut deliveries = 0;
    let mut device = if four {
        0
    } else if single {
        14_080
    } else {
        7040
    };
    let mut free1 = if four {
        2
    } else if single {
        0
    } else {
        1
    };
    let mut free2 = 1;
    let (mut gen1, mut gen2, mut offline, mut drained) = (1, 1, 0, false);
    let mut previous = 0;
    for (index, item) in trace.iter().enumerate() {
        let (Some(rev), Some(action), Some(target)) = (
            item["revision"].as_u64(),
            item["action"].as_str(),
            item["target"].as_str(),
        ) else {
            return false;
        };
        if rev <= previous
            || rev > revision
            || (index == 0 && rev != 1)
            || !event(dataset, action, target, index == 0)
        {
            return false;
        }
        previous = rev;
        match action {
            "fail" | "drain" | "recover" => {
                gen1 += 1;
                if action == "fail" {
                    offline += 1;
                }
                if action == "recover" {
                    offline -= 1;
                }
                drained = action == "drain" || (action == "recover" && offline == 0 && !retry2);
                free1 = if !drained && offline == 0 { 2 } else { 0 };
            }
            "activate" | "revert" => {
                gen1 = rev;
                drained = false;
                free1 = 2;
            }
            "reset" => {
                gen1 += 1;
                gen2 = gen1;
                free1 = 2;
                free2 = 2;
            }
            "start" => {
                if retry2 {
                    free2 -= 1;
                } else {
                    free1 -= 1;
                }
                if !four {
                    device += 120 * 32;
                }
            }
            "finish" => {
                deliveries += 1;
                if four {
                    device += 48 * 32;
                    free1 += 1;
                } else {
                    if retry2 {
                        free2 += 1;
                    }
                    // The two-attempt sample has already booked 120 ms of
                    // the winner. The three-attempt sample retained a loss.
                    device += if retry2 { (233 - 120) * 32 } else { 233 * 32 };
                }
            }
            _ => {}
        }
        if !(0..=2).contains(&free1) || !(0..=2).contains(&free2) || !(0..=2).contains(&offline) {
            return false;
        }
        let ready = !drained && offline == 0;
        let width = if single { 8 } else { 4 };
        let pending = if offline > 0 { 8 * width } else { 0 };
        let mut groups = vec![json!({
            "id":"G1","cell":"C1","members":members,"generation":gen1,
            "state":if ready{"ready"}else if drained{"drained"}else{"fenced"},
            "ready":ready,"ready_members":width-offline-i32::from(drained),
            "pending_gpus":pending,"slot_limit":2,"free_slots":free1
        })];
        if dual {
            groups.push(json!({
                "id":"G2","cell":"C1","members":[5,6,7,8],"generation":gen2,
                "state":"ready","ready":true,"ready_members":4,"pending_gpus":0,
                "slot_limit":2,"free_slots":free2
            }));
        }
        if !fields(
            item,
            &[
                "revision action target online_gpus ready_groups pending_gpus groups device_ms deliveries",
            ],
        ) || item["online_gpus"] != (if four { 4 } else { 8 } - offline) * 8
            || item["ready_groups"] != u64::from(ready) + u64::from(dual)
            || item["pending_gpus"] != pending
            || item["deliveries"] != deliveries
            || item["device_ms"] != device
            || item["groups"] != Value::Array(groups)
        {
            return false;
        }
    }
    report["requests"].as_array().is_some_and(|requests| {
        let sum = |field: &str| {
            requests
                .iter()
                .try_fold(0u64, |n, r| n.checked_add(r[field].as_u64()?))
        };
        sum("device_ms") == Some(device) && sum("deliveries") == Some(deliveries)
    })
}
