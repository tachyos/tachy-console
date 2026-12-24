//! Replay the fixed T001 case from the input only. Every field of the
//! response, including the projections that produced no result, must match.
mod attempt;
mod windows;

use super::{INVALID_INPUT, Value, fields, json};
use std::io::Read;

const CASES: [(&str, &str); 20] = [
    ("normal", "none"),
    ("future", "dependency"),
    ("omitted_required", "plan"),
    ("fallback_missing", "plan"),
    ("duplicate_member", "activation"),
    ("no_slot", "receiver"),
    ("gap", "prefix"),
    ("private", "prefix"),
    ("missing", "transfer"),
    ("old_generation", "registration"),
    ("unsynced", "visibility"),
    ("revoked", "authorization"),
    ("cancelled", "cancel"),
    ("reader", "release"),
    ("slot_changed", "slot"),
    ("late_grant", "window"),
    ("misbound", "target"),
    ("corrupt", "content"),
    ("wrong_domain", "domain"),
    ("materialize", "none"),
];

struct Scenario<'a> {
    case: &'a str,
    difference: &'a str,
    shared: bool,
    proof: &'a str,
    decode_ms: u64,
    hourly_yuan: u64,
}

fn parse(v: &Value) -> Option<Scenario<'_>> {
    let p = &v["token_prepare"];
    if !fields(v, &["token_prepare"]) || !fields(p, &["case storage proof decode_ms hourly_yuan"]) {
        return None;
    }
    let case = p["case"].as_str()?;
    let (_, difference) = CASES.iter().find(|&&(name, _)| name == case)?;
    let shared = match p["storage"].as_str()? {
        "staging" => false,
        "shared" => true,
        _ => return None,
    };
    let proof = p["proof"].as_str()?;
    if !matches!(
        proof,
        "fixed" | "estimated" | "filtered" | "no_candidate" | "no_supply" | "prefill"
    ) {
        return None;
    }
    Some(Scenario {
        case,
        difference,
        shared,
        proof,
        decode_ms: p["decode_ms"].as_u64().filter(|&ms| ms <= 300)?,
        hourly_yuan: p["hourly_yuan"].as_u64().filter(|&price| price <= 10_000)?,
    })
}

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    let v = if name == "-" {
        super::read_input(stdin)?
    } else {
        let case = if name == "demo" { "normal" } else { name };
        json!({"token_prepare":{"case":case,"storage":"staging","proof":"fixed",
            "decode_ms":150,"hourly_yuan":360}})
    };
    parse(&v).ok_or(INVALID_INPUT)?;
    Ok(v)
}

fn analysis() -> Value {
    // Pin the two local v1 references. Accepting a syntactically plausible
    // reference would allow a different graph or backend into the replay.
    const PLAN: &str = "tachy-infer:infer-plan:host-odd-sum-v1@v1#sha256=a75aa0bf8671ce5adf7fd76bf83789f9b3616f4fbaae0a2aeb053f12e1ec3779";
    const BACKEND: &str = "tachy-infer:backend-variant:host@v1#sha256=59dc202dc0cce595d30158b8b901a750ddcb84ced26ea05ea0387ff41954886c";
    let segments = [
        (0, 30, "handoff", Some("output")),
        (30, 60, "local", Some("output")),
        (60, 68, "retain", Some("next")),
        (68, 72, "retain", Some("audit")),
        (72, 76, "retain", Some("effect")),
        (76, 80, "retain", Some("recovery")),
        (80, 100, "omit", None),
    ]
    .map(|(start, end, storage, sink)| {
        json!({
            "start":start,"end":end,"storage":storage,"shareable":end<=30,
            "consumers":sink.as_slice()
        })
    });
    json!({"model":"host-odd-sum-v1","layout":"host-page-v1",
        "inference_plan_ref":PLAN,"backend_variant_ref":BACKEND,
        "ranks":4,"bytes_per_rank":120,"private_from":30,"block_items":10,
        "segments":segments})
}

fn layouts() -> Value {
    let modes = ["full", "internal", "split"].map(|layout| {
        let snapshot = |lost: bool| {
            let width = if layout == "internal" { 8 } else { 4 };
            let count = 8 / width;
            let instances = (0..count)
                .map(|i| {
                    let members = (1 + i * width..=(i + 1) * width).collect::<Vec<_>>();
                    let ready = !(lost && members.contains(&8));
                    json!({"group":format!("G{}",i+1),"members":members,
                    "active":width-usize::from(!ready),"ready":ready})
                })
                .collect::<Vec<_>>();
            let ready = count - usize::from(lost);
            let paths = if layout == "split" {
                usize::from(!lost)
            } else {
                ready
            };
            json!({"instances":instances,"ready":ready,"paths":paths})
        };
        json!({"layout":layout,"healthy":snapshot(false),"lost":snapshot(true)})
    });
    json!(modes)
}

// In this fixture all inputs are resident and W/R are 40/10 ms. Thus the
// lower bounds are exact and the guided scan must expand every tied winner.
fn ranking(s: &Scenario<'_>, full: bool) -> Value {
    let estimated = s.proof == "estimated";
    let filtered = s.proof == "filtered";
    let bounded = !full && !estimated;
    let gate = [20, 40];
    let decode = [s.decode_ms, 0];
    let first = [60.max(s.decode_ms) + 10, 90];
    let ids = ["G1", "G2"];
    let f = usize::from(filtered);
    let shadow = usize::from(filtered || first[1] < first[0]);
    let expanded = |i: usize| !bounded || first[i] == first[shadow];
    let rows = (f..2)
        .map(|i| {
            json!({
                "target":ids[i],"gate_ms":gate[i],"visible_ms":0,"start_ms":gate[i],
                "work_ms":40,"decode_ms":decode[i],"tail_ms":10,"reason":"local",
                "mode":if estimated {"estimated"} else {"fixed"},
                "expanded":expanded(i),"lower_ms":bounded.then_some(first[i]),
                "first_ms":expanded(i).then_some(first[i])
            })
        })
        .collect::<Vec<_>>();
    let excluded = filtered.then(|| json!({"index":0,"reason":"capacity"}));
    json!({"sequence":1,"limit":8,"nominated":2,"eligible":2-f,
        "filtered":excluded.as_slice(),"f":ids[f],"f_evaluated":1,
        "f_start_ms":gate[f],"f_first_ms":expanded(f).then_some(first[f]),
        "shadow":ids[shadow],"shadow_first_ms":first[shadow],"bounded":bounded,
        "expanded":(f..2).filter(|&i| expanded(i)).count(),"rows":rows})
}

fn decision(s: &Scenario<'_>) -> Value {
    let reason = match s.proof {
        _ if s.case == "revoked" => Some("revoked"),
        _ if s.shared => Some("shared"),
        "prefill" | "no_candidate" | "no_supply" => Some(s.proof),
        _ => None,
    };
    json!({"reason":reason,"new_prefetch_bytes":0,"new_slots":0,"prepared_shards":8,
        "selected":reason.is_none().then(||ranking(s,false)),
        "full":reason.is_none().then(||ranking(s,true))})
}

fn expected(v: &Value) -> Option<Value> {
    let s = parse(v)?;
    let windows = windows::projection(s.hourly_yuan)?;
    Some(
        json!({"schema":"tachy.token.prepare.v1","source":"host-prepare",
        "synthetic":true,"execution_allowed":false,"resource_lease":false,
        "inputs":v["token_prepare"],"stage":{"tenant":"alpha","project":"alpha-one",
            "cell":"C1","group":"G1","run":"T001","epoch":1,"phase":1,"attempt":1,"registration":1},
        "analysis":analysis(),"layouts":layouts(),"attempt":attempt::replay(&s),
        "decision":decision(&s),"windows":windows}),
    )
}

pub(super) fn check(input: &Value, result: &Value) -> bool {
    expected(input).as_ref() == Some(result)
}

fn explain(label: &str) -> &str {
    match label {
        "none" => "无差异",
        "dependency" => "后继仍需读取预定省去的状态",
        "plan" => "主备供数计划未覆盖必要依赖",
        "activation" => "第 4 个成员未激活",
        "target" => "目标缓冲区绑定不符",
        "receiver" => "没有可用接收位",
        "domain" => "隔离域不符",
        "prefix" => "安全前缀缩至 10 项，余下 70 项本地计算",
        "transfer" => "缺少末片",
        "registration" => "注册代次不符",
        "visibility" => "写入后缺少设备同步",
        "authorization" | "revoked" => "授权已撤销",
        "cancel" => "请求已取消，晚到数据仅供核销",
        "release" => "等待最后一名读者退出",
        "slot" => "计算槽已换代",
        "window" => "接收时窗未覆盖写入",
        "content" => "读入内容不符",
        "shared" => "接收与解码共槽，独立暂存假设失效",
        "prefill" => "首词元已由预填充端产出",
        "no_candidate" => "没有可用推理实例",
        "no_supply" => "缺少当前供给证明",
        _ => label,
    }
}

pub(super) fn display(r: &Value) {
    let p = &r["inputs"];
    let attempt = &r["attempt"];
    let outcome = explain(attempt["difference"].as_str().unwrap_or_default());
    println!(
        "本机合成演练 · T001 / C1 / 推理实例 G1 · {} · {}",
        p["case"].as_str().unwrap_or_default(),
        p["storage"].as_str().unwrap_or_default()
    );
    println!(
        "本次尝试  {outcome}  唯一交付 {}  生产吞吐未测",
        attempt["unique"]
    );
    if let Some(prefix) = attempt["plan"]["prefix"].as_u64() {
        let plan = &attempt["plan"];
        println!(
            "计划复用 {prefix} 项  本地计算 {} 项  省去 20 项  四个目标合计 {} 字节",
            plan["local"], plan["bytes"]
        );
    }
    let receipt = &attempt["receipt"];
    if let Some(bytes) = receipt["received_bytes"].as_u64() {
        println!(
            "已接收 {bytes} 字节  未使用 {} 字节  最后释放 {} ms",
            receipt["unused_bytes"], receipt["released_ms"]
        );
        if let Some(ms) = receipt["start_ms"].as_u64() {
            println!(
                "开工 {ms} ms  额外等待 {} ms  输出与后继状态均通过复核",
                receipt["extra_ms"]
            );
        } else {
            println!("未开工，产出为零");
        }
    }
    let decision = &r["decision"];
    println!(
        "独立排队推演 · {} · 不改变上述尝试",
        p["proof"].as_str().unwrap_or_default()
    );
    if let Some(reason) = decision["reason"].as_str() {
        println!("首词元对照已停用  {}", explain(reason));
    } else {
        let f = &decision["full"];
        let v = &decision["selected"];
        println!(
            "按开工选择 {}  预测开工 {} ms  预测首词元 {} ms",
            f["f"].as_str().unwrap_or_default(),
            f["f_start_ms"],
            f["f_first_ms"]
        );
        println!(
            "首词元旁路 {}  预测 {} ms  展开 {} / {}  全量复核一致",
            v["shadow"].as_str().unwrap_or_default(),
            v["shadow_first_ms"],
            v["expanded"],
            v["eligible"]
        );
        if v["eligible"] == 1 {
            println!("过滤 1 个无可用容量的候选");
        } else if v["bounded"] == false {
            println!("仅有估算值，已比较所有合法候选");
        }
    }
    println!("旁路新增槽位与预取均为零。以下为独立合成负载窗，达标门槛 90%。");
    windows::display(&r["windows"], p["hourly_yuan"] == 0);
}

#[cfg(test)]
mod tests;
