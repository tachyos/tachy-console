//! Closed C43/C44 local observation schema. Check the selected dataset,
//! request roots, timings and consumption before displaying any of the rows.
use super::{INVALID_INPUT, Value, fields, json, trace};

pub(super) fn input(dataset: &str, case: &str, quality: &str) -> Result<Value, &'static str> {
    if !matches!(dataset, "four" | "retry2" | "retry3" | "single8")
        || !matches!(
            quality,
            "pending" | "passed" | "failed" | "late" | "timeout"
        )
        || !(case == "ready"
            || (dataset == "four"
                && matches!(
                    case,
                    "missing"
                        | "duplicate"
                        | "stale"
                        | "hole"
                        | "cancelled"
                        | "unauthorized"
                        | "unused"
                )))
    {
        return Err(INVALID_INPUT);
    }
    Ok(json!({"token_delivery":dataset,"case":case,"quality":quality}))
}

pub(super) fn supply(row: &Value, case: &str) -> bool {
    // The four ranks cover the same logical positions. Pages count separately.
    let (visible, shards, pages) = match case {
        "ready" | "unused" => (45, 4, 12),
        "missing" | "duplicate" | "cancelled" => (0, 3, 9),
        "stale" => (0, 3, 12),
        "hole" => (16, 3, 11),
        "unauthorized" => (0, 0, 0),
        _ => return false,
    };
    let read = case == "ready";
    let allowed = shards == 4;
    row == &json!({
        "allowed":allowed,"reason":if allowed{"ready"}else{case},
        "logical_tokens":45,"visible_tokens":visible,"consumed_tokens":if read{45}else{0},
        "unused_tokens":if read{0}else{visible},"complete_shards":shards,"transferred_bytes":pages*4096,
        "unused_bytes":if read{0}else{pages*4096},"completed_readers":if read{12}else{0},
        "released":case!="unauthorized","data_ready_ms":allowed.then_some(100),
        "start_ms":allowed.then_some(100),"blocked_ms":allowed.then_some(20)
    })
}

fn timeline(
    a: &Value,
    quality: &str,
    offset: u64,
    compute: u64,
    split: bool,
    published: bool,
) -> bool {
    let at = offset + 100;
    let confirm = published.then_some(at + compute + 1);
    let review = match quality {
        "pending" => None,
        "late" => confirm.map(|_| 10_000),
        _ => confirm.map(|t| t + 1),
    };
    let expected = [
        ("queue", Some(offset)),
        ("supply", (a["supply"]["allowed"] == true).then_some(at)),
        ("prefill", split.then_some(at)),
        ("decode", split.then_some(at + 45)),
        ("commit", published.then_some(at + compute)),
        ("confirm", confirm),
        ("review", review),
    ];
    a["stages"].as_array().is_some_and(|rows| {
        rows.len() == expected.len()
            && rows
                .iter()
                .zip(expected)
                .all(|(item, (name, time))| item == &json!({"name":name,"at_ms":time}))
    })
}

fn attempts(report: &Value, root: &Value) -> bool {
    let (Some(rows), Some(trace)) = (root["attempts"].as_array(), report["trace"].as_array())
    else {
        return false;
    };
    let case = report["case"].as_str().unwrap_or_default();
    let quality = report["quality"].as_str().unwrap_or_default();
    let four = report["dataset"] == "four";
    let single = report["dataset"] == "single8";
    let ran = case == "ready";
    let split = four && ran;
    let count = match report["dataset"].as_str() {
        Some("four" | "single8") => 1,
        Some("retry2") => 2,
        Some("retry3") => 3,
        _ => return false,
    };
    if rows.len() != count {
        return false;
    }
    // Bind each attempt to its own observation in the replay, independently
    // of that group's current generation after repair or reset.
    let entries: Vec<_> = trace
        .iter()
        .filter(|point| {
            point["target"] == root["id"]
                && if four {
                    point["action"] != "finish"
                } else {
                    matches!(point["action"].as_str(), Some("initial" | "retry"))
                }
        })
        .collect();
    if entries.len() != count {
        return false;
    }
    let (mut device, mut lost, mut offset) = (0u64, 0u64, 0u64);
    for (i, (a, entry)) in rows.iter().zip(entries).enumerate() {
        let last = i + 1 == rows.len();
        let published = ran && last && !single;
        let group_index = usize::from(report["dataset"] == "retry2" && i == 1);
        let Some(g) = entry["groups"].get(group_index) else {
            return false;
        };
        let compute = match (ran, four, i, published) {
            (false, _, _, _) => 0,
            (_, true, _, _) => 48,
            (_, _, 0, _) => 220,
            (_, _, _, true) => 233,
            _ => 120,
        };
        let outcome = match case {
            "ready" if published => "completed",
            "ready" => "interrupted",
            "unused" | "cancelled" => case,
            _ => "blocked",
        };
        if four && entry["action"] != if ran { "start" } else { outcome } {
            return false;
        }
        let cards = if single { 64 } else { 32 };
        let charge = compute * cards;
        let shape = "attempt revision group generation members cards offset_ms queue_ms supply
            dispatch_ms compute_ms device_ms outcome published prefill_ms decode_ms stages";
        if !fields(a, &[shape])
            || a["attempt"] != i + 1
            || a["revision"] != entry["revision"]
            || g["ready"] != true
            || a["group"] != g["id"]
            || a["generation"] != g["generation"]
            || a["members"] != g["members"]
            || a["cards"] != cards
            || a["queue_ms"] != 80
            || a["offset_ms"] != offset
            || a["compute_ms"] != compute
            || a["device_ms"] != charge
            || a["outcome"] != outcome
            || a["published"] != published
            || a["dispatch_ms"] != json!(ran.then_some(100))
            || a["prefill_ms"] != json!(split.then_some(45))
            || a["decode_ms"] != json!(split.then_some(3))
            || !supply(&a["supply"], case)
            || !timeline(a, quality, offset, compute, split, published)
        {
            return false;
        }
        offset += 100 + compute + 1;
        device += charge;
        if !published {
            lost += charge;
        }
    }
    root["device_ms"] == device && root["lost_device_ms"] == lost
}

fn root(report: &Value, r: &Value, index: usize) -> bool {
    let dataset = report["dataset"].as_str().unwrap_or_default();
    let four = dataset == "four";
    let id = if four {
        ["T001", "T002", "T003"][index]
    } else {
        "R001"
    };
    let (tenant, project, mode) = if index == 0 {
        ("alpha", "alpha-one", "online")
    } else {
        ("beta", "beta-one", "batch")
    };
    let delivered = report["case"] == "ready" && dataset != "single8";
    let tokens = if !delivered {
        0
    } else if four {
        3
    } else {
        89
    };
    let quality = if delivered {
        report["quality"].as_str().unwrap_or_default()
    } else {
        "unrated"
    };
    let reviewed = delivered && quality != "pending";
    let shape = "id tenant project mode result_key attempts model tokenizer deliveries
        delivered_tokens pending_tokens qualified_tokens qualified_at_close next_window_tokens
        delivery_window review_window quality device_ms lost_device_ms";
    fields(r, &[shape])
        && r["id"] == id
        && r["tenant"] == tenant
        && r["project"] == project
        && r["mode"] == mode
        && r["model"] == json!(four.then_some("host-window-sum-2-v1"))
        && r["tokenizer"] == json!(four.then_some("u8-v1"))
        && r["result_key"] == format!("host-v1/{dataset}/{tenant}/{project}/token/{id}/whole")
        && r["deliveries"] == u64::from(delivered)
        && r["delivered_tokens"] == tokens
        && r["quality"] == quality
        && r["pending_tokens"] == if quality == "pending" { tokens } else { 0 }
        && r["qualified_tokens"]
            == if matches!(quality, "late" | "passed") {
                tokens
            } else {
                0
            }
        && r["qualified_at_close"] == if quality == "passed" { tokens } else { 0 }
        && r["next_window_tokens"] == 0
        && r["delivery_window"] == json!(delivered.then_some(1))
        && r["review_window"] == json!(reviewed.then_some(if quality == "late" { 2 } else { 1 }))
        && attempts(report, r)
}

pub(super) fn check(input: &Value, r: &Value) -> bool {
    let Some(rows) = r["requests"].as_array() else {
        return false;
    };
    let four = input["token_delivery"] == "four";
    let layout = if four {
        "four"
    } else if input["token_delivery"] == "single8" {
        "single8"
    } else {
        "dual4"
    };
    fields(
        r,
        &[
            "schema synthetic dataset case quality revision layout source_requests groups requests trace",
        ],
    ) && r["schema"] == "tachy.token.delivery.v1"
        && r["synthetic"] == true
        && r["dataset"] == input["token_delivery"]
        && r["case"] == input["case"]
        && r["quality"] == input["quality"]
        && r["layout"] == layout
        && r["source_requests"] == if four { 3 } else { 100 }
        && rows.len() == if four { 3 } else { 1 }
        && trace::check(r)
        && rows.iter().enumerate().all(|(i, row)| root(r, row, i))
}

pub(super) fn display(r: &Value) {
    println!(
        "本机合成交付回放（平台只读）  {}  修订 {}  源请求 {}",
        r["dataset"].as_str().unwrap_or_default(),
        r["revision"],
        r["source_requests"]
    );
    println!(
        "供数场景 {}  评价情景 {}",
        r["case"].as_str().unwrap_or_default(),
        r["quality"].as_str().unwrap_or_default()
    );
    if let Some(last) = r["trace"].as_array().and_then(|t| t.last()) {
        println!(
            "末次观测  可接单组 {}  待核销逻辑设备 {}",
            last["ready_groups"], last["pending_gpus"]
        );
    }
    for row in r["requests"].as_array().into_iter().flatten() {
        println!(
            "{} / {}  尝试 {} 次  交付 {} 次  输出 {}  合格 {}  待评 {}",
            row["project"].as_str().unwrap_or_default(),
            row["id"].as_str().unwrap_or_default(),
            row["attempts"].as_array().map_or(0, Vec::len),
            row["deliveries"],
            row["delivered_tokens"],
            row["qualified_tokens"],
            row["pending_tokens"]
        );
        println!(
            "  逻辑设备毫秒 {}  其中受损尝试占 {}",
            row["device_ms"], row["lost_device_ms"]
        );
        match row["quality"].as_str() {
            Some("late") => println!("  跨窗补评，合格产量归回交付窗。下一窗新增 0。"),
            Some("failed") => println!("  评价未通过，保留交付记录。"),
            Some("timeout") => println!("  未满足交付时限，保留交付记录。"),
            Some("unrated") if r["dataset"] == "single8" => {
                println!("  单组故障后没有可接手的副本，未交付。")
            }
            Some("unrated") if r["case"] == "unused" => println!("  仅预取，未交付。"),
            Some("unrated") => println!("  供数中止，未交付。"),
            _ => {}
        }
        for a in row["attempts"].as_array().into_iter().flatten() {
            let s = &a["supply"];
            println!(
                "  {} 第 {} 代  连续可见 {}  已消费 {}  未用搬运 {} 字节  数据阻塞 {}",
                a["group"].as_str().unwrap_or_default(),
                a["generation"],
                s["visible_tokens"],
                s["consumed_tokens"],
                s["unused_bytes"],
                s["blocked_ms"]
                    .as_u64()
                    .map_or_else(|| "未就绪".to_string(), |ms| format!("{ms} 毫秒"))
            );
        }
    }
    println!("供数在本机按尝试独立复查，历史实际 I/O 未采集。");
    println!("本机演练不分配资源。逻辑设备时间不代表实测速度或实际支出。");
}
