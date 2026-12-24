//! Four local process receipts. Logical work is counted once even when all
//! four workers independently read the same number of input pages.
use super::{INVALID_INPUT, Value, json};

const CASES: &[(&str, Option<&str>, &str)] = &[
    ("ready", None, "四成员均就绪"),
    ("prefix", Some("cache32"), "复用前 32 个词元"),
    ("full", Some("cache45"), "复用全部 45 个词元"),
    (
        "duplicate",
        Some("activation_mismatch"),
        "激活回执重复，未开组",
    ),
    ("stale", Some("stale_registration"), "末片注册过期，未启动"),
    (
        "corrupt",
        Some("payload_mismatch"),
        "内容不符。第四成员末页已复制，字节校验失败，末片未报告可见。",
    ),
    (
        "rebound",
        Some("registration_changed"),
        "临读换代。第四成员末页的登记从第 2 代变为第 3 代，复核未通过，未签出读者。",
    ),
    ("cancelled", Some("cancel_90"), "第 90 毫秒撤销，末片未消费"),
    ("unused", Some("no_consumer"), "数据已就绪，无消费者"),
    ("late_reader", Some("reader_held"), "等待读者至第 130 毫秒"),
    (
        "recovered",
        Some("activation_replay"),
        "同一决定重发，未重复扣槽",
    ),
    ("lost_member", Some("missing_exit"), "缺少第四份退出证明"),
    ("unmetered", Some("usage_gap"), "复用和预填充分项缺失"),
];

pub(super) fn input(case: &str) -> Result<Value, &'static str> {
    if !CASES.iter().any(|(name, ..)| *name == case) {
        return Err(INVALID_INPUT);
    }
    Ok(json!({"token_cell":case}))
}

pub(super) fn check(input: &Value, report: &Value) -> bool {
    let Some((case, difference, _)) = CASES
        .iter()
        .copied()
        .find(|(name, ..)| input["token_cell"] == *name)
    else {
        return false;
    };
    check_case(case, difference, report)
}

pub(super) fn check_inhibited(case: &str, report: &Value) -> bool {
    let difference = match case {
        "revoked" => "revoked",
        "budget" => "root_limit",
        _ => return false,
    };
    check_case(case, Some(difference), report)
}

fn check_case(case: &str, difference: Option<&str>, report: &Value) -> bool {
    let open = !matches!(case, "duplicate" | "lost_member");
    let first = open && case != "recovered";
    let cancelled = case == "cancelled";
    let late = case == "late_reader";
    let visible = if !open {
        0
    } else if cancelled || matches!(case, "stale" | "corrupt") {
        3
    } else {
        4
    };
    // A prior visibility receipt does not establish the current registration.
    let started = visible == 4 && !matches!(case, "unused" | "rebound" | "revoked" | "budget");
    let copied = if !open {
        0
    } else if cancelled {
        36_864
    } else {
        49_152
    };
    let logical = if started { 45 } else { 0 };
    let reuse = match case {
        "prefix" => Some(32),
        "full" => Some(45),
        "unmetered" => None,
        _ => Some(0),
    };
    let mut members = Vec::new();
    for (node, at) in (1..=4).zip([30, 40, 60, 100]) {
        let bytes = if open && !(node == 4 && cancelled) {
            12_288
        } else {
            0
        };
        members.push(json!({
            "node":node,"prepared":true,"active":open || node<4,
            "visible_ms":(node<=visible).then_some(at),"copied_bytes":bytes,
            "unread_bytes":if started {0} else {bytes},"readers":if started {3} else {0},
            "released":node<4 || case!="lost_member"
        }));
    }
    let totals = json!({
        "first_active":if first {4} else {3},"active":if open {4} else {3},
        "visible":visible,"starts":u8::from(started),"start_ms":started.then_some(100),
        "extra_ms":started.then_some(20),"copied_bytes":copied,
        "unread_bytes":if started {0} else {copied},"readers":if started {12} else {0},
        "logical_input":logical,"exact_reuse":reuse,"prefill":reuse.map(|n|logical-n),
        "output":if started {3} else {0},"beta_held":open,
        "pending_devices":if case=="lost_member" {8} else {0},"first_difference":difference
    });
    let checks = json!({
        "committed":true,"first_open":first,"ready":open,"held_at_cancel":cancelled,
        "held_at_110":late,"cleanup_ms":if !open {0} else if late {130} else {110},
        "free_with_beta":u8::from(open),"egress_before_bytes":if open {49_152} else {0},
        "egress_after_bytes":0
    });
    *report
        == json!({
            "schema":"tachy.token.cell.v1","source":"host-process","synthetic":true,
            "execution_allowed":false,"resource_lease":false,"case":case,
            "scope":["C1","G1",1,"alpha","alpha-one","T001",1,2,"host-window-sum-2-v1","u8-v1"],
            "processes":{"spawned":4,"distinct":4,"reaped":4},"slot_ms":80,
            "members":members,"totals":totals,"checks":checks,
            "reference_output":if started {vec![87,131,218]} else {vec![]}
        })
}

pub(super) fn display(report: &Value) {
    let totals = &report["totals"];
    let Some((case, _, description)) = CASES
        .iter()
        .copied()
        .find(|(name, ..)| report["case"] == *name)
    else {
        return;
    };
    println!("本机四进程演练 · {case} · {description}");
    let visibility = if case == "rebound" {
        "曾报告可见"
    } else {
        "数据可见"
    };
    println!(
        "激活 {} → {}  {visibility} {}  启动 {} 次  待核销逻辑设备 {}",
        totals["first_active"],
        totals["active"],
        totals["visible"],
        totals["starts"],
        totals["pending_devices"]
    );
    if let Some(start) = totals["start_ms"].as_u64() {
        println!(
            "开工 {start}  额外等待 {}  单位为逻辑毫秒",
            totals["extra_ms"]
        );
    }
    println!(
        "复制 {} 字节  未读 {} 字节  已完成的读者 {}",
        totals["copied_bytes"], totals["unread_bytes"], totals["readers"]
    );
    let count = |key: &str| {
        totals[key]
            .as_u64()
            .map_or_else(|| "未知".to_owned(), |v| v.to_string())
    };
    println!(
        "逻辑输入 {}  精确复用 {}  预填充 {}  参考输出 {}",
        totals["logical_input"],
        count("exact_reuse"),
        count("prefill"),
        totals["output"]
    );
    println!("本机参考执行，无真实设备分配、计费或对外交付。");
}
