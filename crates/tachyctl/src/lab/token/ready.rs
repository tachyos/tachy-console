//! Check the whole observation, including the distinction between an
//! advisory choice and the independent, already admitted G1 execution.
use super::super::Unique;
use super::{INVALID_INPUT, Value, cell, fields, json};
use std::io::Read;

const TIMES: [u64; 4] = [30, 40, 60, 100];

fn valid(input: &Value) -> bool {
    let p = &input["token_ready"];
    fields(input, &["token_ready"])
        && fields(p, &["case groups backup_ms headroom_kib"])
        && matches!(
            p["case"].as_str(),
            Some(
                "ready"
                    | "expired"
                    | "gap"
                    | "relist"
                    | "project"
                    | "revision"
                    | "destination"
                    | "registration"
                    | "revoked"
                    | "budget"
                    | "stale"
                    | "corrupt"
                    | "rebound"
            )
        )
        && matches!(p["groups"].as_u64(), Some(2..=8))
        && matches!(p["backup_ms"].as_u64(), Some(0..=300))
        && matches!(p["headroom_kib"].as_u64(), Some(0..=48))
}

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    let input = if name == "-" {
        let mut bytes = Vec::new();
        stdin
            .take(8193)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID_INPUT)?;
        if bytes.len() > 8192 {
            return Err(INVALID_INPUT);
        }
        serde_json::from_slice::<Unique>(&bytes)
            .map_err(|_| INVALID_INPUT)?
            .0
    } else {
        let case = if name == "demo" { "ready" } else { name };
        json!({"token_ready":{"case":case,"groups":8,"backup_ms":120,"headroom_kib":48}})
    };
    valid(&input).then_some(input).ok_or(INVALID_INPUT)
}

// The missing members form a suffix and the last member has the largest
// synchronization tail. Evaluate the closed-form bound for each group.
fn rank(p: &Value, now: u64, step: u64, live: bool, policy: &str) -> Value {
    let groups = p["groups"].as_u64().unwrap();
    let room = p["headroom_kib"].as_u64().unwrap();
    let backup = p["backup_ms"].as_u64().unwrap();
    let mut order: Vec<_> = (1..=groups)
        .map(|g| ((if g == 1 { 80 } else { backup }).max(now), g))
        .collect();
    order.sort_unstable();
    let mut best = Value::Null;
    let mut earliest = u64::MAX;
    let mut checked = 0;
    for (slot, group) in order {
        if !live {
            return json!({"group":format!("G{group}"),"slot_ms":slot,"reason":"stale",
                "start_ms":null,"copy_kib":null,"extra_ms":null,"evaluated":1,"online_shards":0});
        }
        checked += 1;
        let missing = if group == groups {
            0
        } else if group == 1 && policy != "cold" {
            48 - step * 12
        } else {
            48
        };
        let reason = if missing == 0 {
            "local"
        } else if slot == now {
            "no_overlap"
        } else if room < missing {
            "protected"
        } else {
            "overlap"
        };
        let begin = if reason == "overlap" { now } else { slot };
        let start = if missing == 0 {
            slot
        } else {
            slot.max(begin + missing + 52)
        };
        if start < earliest {
            earliest = start;
            best = json!({"group":format!("G{group}"),"slot_ms":slot,"start_ms":start,
                "extra_ms":start-slot,"copy_kib":missing,"reason":reason});
        }
        if policy != "full" && start == slot {
            break;
        }
    }
    best["evaluated"] = json!(checked);
    best["online_shards"] = json!(if policy == "indexed" { 0 } else { checked * 4 });
    best
}

fn row(p: &Value, case: &str, step: u64, now: u64) -> Value {
    let end = now
        + if step == 3 && case == "expired" {
            40
        } else {
            80
        };
    let case = if step == 4 { case } else { "ready" };
    let host = step - u64::from(case == "corrupt");
    let seen = step - u64::from(matches!(case, "corrupt" | "stale"));
    let frame = |seq, kind: &str, state: &str| {
        json!({"kind":kind,"sequence":seq,"state":state,
        "observed_ms":now,"expires_ms":end})
    };
    let live = frame(step, if step == 1 { "full" } else { "next" }, "live");
    let gap = frame(5, "next", "gap");
    let (sequence, state, events) = match case {
        "stale" | "corrupt" => (3, "blocked", vec![]),
        "revoked" => (4, "revoked", vec![live]),
        "expired" => (3, "expired", vec![]),
        "gap" => (5, "gap", vec![gap]),
        "relist" => (6, "relisted", vec![gap, frame(6, "full", "relisted")]),
        "project" | "revision" | "destination" | "registration" => {
            (4, "mismatch", vec![frame(4, "next", "mismatch")])
        }
        _ => (step, "live", vec![live]),
    };
    let prepared = if matches!(state, "live" | "relisted" | "revoked") {
        4 * p["groups"].as_u64().unwrap()
    } else {
        0
    };
    let mut row = json!({"at_ms":now,"sequence":sequence,"state":state,"events":events,
        "prepared_shards":prepared,"host":([0,1,2,3].map(|i| i<host)),"visible":([0,1,2,3].map(|i| i<seen)),
        "barrier":{"remaining":4-seen,"ready_ms":(seen==4).then_some(100)}});
    for policy in ["cold", "full", "adaptive", "indexed"] {
        row[policy] = if matches!(state, "revoked" | "blocked") {
            Value::Null
        } else {
            rank(p, now, step, matches!(state, "live" | "relisted"), policy)
        };
    }
    row
}

pub(super) fn check(input: &Value, report: &Value) -> bool {
    if !valid(input) {
        return false;
    }
    let p = &input["token_ready"];
    let case = p["case"].as_str().unwrap();
    let actual = &report["actual"];
    let physical = match case {
        "revoked" | "budget" => cell::check_inhibited(case, actual),
        "stale" | "corrupt" | "rebound" => cell::check(&json!({"token_cell":case}), actual),
        _ => cell::check(&json!({"token_cell":"ready"}), actual),
    };
    if !physical {
        return false;
    }
    let first = match case {
        "ready" => None,
        "relist" => Some("gap"),
        "stale" => Some("stale_registration"),
        "corrupt" => Some("payload_mismatch"),
        "rebound" => Some("registration_changed"),
        "budget" => Some("root_limit"),
        _ => Some(case),
    };
    let rows: Vec<_> = TIMES
        .iter()
        .enumerate()
        .map(|(i, &now)| row(p, case, i as u64 + 1, now))
        .collect();
    let mut expected = json!({"schema":"tachy.token.ready.v1","source":"host-shadow","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"inputs":p,"actual":actual,
        "initial":{"visible_ms":TIMES,"start_ms":100,"extra_ms":20,"copy_bytes":49152},
        "first_difference":first,"rows":rows});
    if case == "budget" {
        expected["limit"] = json!({"at_ms":100,"admitted_bytes":49152,"current_bytes":49151,
            "debited_bytes":49152,"guard_calls":0});
    }
    *report == expected
}

pub(super) fn display(r: &Value) {
    println!(
        "就绪选组 · 旁路核对 {} 组 · 逻辑毫秒 · 主机合成页",
        r["inputs"]["groups"]
    );
    for row in r["rows"].as_array().into_iter().flatten() {
        let choice = &row["indexed"];
        let label = choice["group"].as_str().unwrap_or("已拦截");
        let show = |v: &Value| {
            v.as_u64()
                .map_or_else(|| "待核".to_owned(), |x| x.to_string())
        };
        println!(
            "{} ms  还差 {} 片  观察 {}  建议 {label}  预计开工 {}  在线估时片数 {} → {}",
            row["at_ms"],
            row["barrier"]["remaining"],
            row["state"].as_str().unwrap_or(""),
            show(&choice["start_ms"]),
            show(&row["adaptive"]["online_shards"]),
            show(&choice["online_shards"])
        );
    }
    let t = &r["actual"]["totals"];
    println!(
        "原任务 G1 启动 {} 次  读者 {}  未读 {} 字节  参考输出 {} 个词元",
        t["starts"], t["readers"], t["unread_bytes"], t["output"]
    );
    if let Some(cap) = r.get("limit") {
        println!(
            "预取总上限 {} → {} B  已预扣 {} B  读前检查 {} 次",
            cap["admitted_bytes"], cap["current_bytes"], cap["debited_bytes"], cap["guard_calls"]
        );
    }
    if let Some(issue) = r["first_difference"].as_str() {
        println!("首次差异 {issue}");
    }
    println!("预计算成本单列。建议不会变更已获准的目标，生产吞吐未测。");
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLES: &str = include_str!("../../../../../tools/cell-lab/ready-cases.json");

    #[test]
    fn named_cases_and_unambiguous_bounded_stdin_only() {
        let samples: Value = serde_json::from_str(SAMPLES).unwrap();
        let demo = input("demo", std::io::empty()).unwrap();
        assert_eq!(demo, samples["input"]);
        for key in samples["expect"].as_object().unwrap().keys() {
            let named = input(key, std::io::empty()).unwrap();
            assert_eq!(named["token_ready"]["case"], key.as_str());
            assert_eq!(input("-", named.to_string().as_bytes()).unwrap(), named);
        }
        let budget = input("budget", std::io::empty()).unwrap();
        assert_eq!(budget["token_ready"]["case"], "budget");
        assert_eq!(input("-", budget.to_string().as_bytes()).unwrap(), budget);
        for bad in ["other", "--", "./local"] {
            assert!(input(bad, std::io::empty()).is_err());
        }
        let text = demo.to_string();
        for bad in [
            text.replace(r#""groups":8"#, r#""groups":8,"groups":8"#),
            text.replace(r#""groups":8"#, r#""groups":true"#),
            text.replace(r#""groups":8"#, r#""groups":9"#),
            text.replace("120", "301"),
            text.replace("48", "49"),
            text.replace(r#""case":"ready""#, r#""path":"test""#),
            " ".repeat(8192) + &text,
        ] {
            assert!(input("-", bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn hand_computed_edges_and_checkpoint_expectations() {
        let samples: Value = serde_json::from_str(SAMPLES).unwrap();
        for c in samples["controls"].as_array().unwrap() {
            let now = c[1].as_u64().unwrap();
            let i = TIMES.iter().position(|t| *t == now).unwrap();
            let p = rank(&c[0], now, i as u64 + 1, true, "indexed");
            assert_eq!(
                (&p["group"], &p["start_ms"], &p["evaluated"]),
                (&c[2], &c[3], &c[4])
            );
        }
    }
}
