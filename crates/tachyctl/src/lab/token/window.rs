//! Read-only verification of the continuous prefetch window. The comparison
//! below cannot issue an intent, open a transfer, or allocate a compute slot.
use super::super::Unique;
use super::{INVALID_INPUT, Value, fields, json};
use std::io::Read;

const PHASES: u64 = 8;
const REQUEST_KIB: u64 = 4 * 12;
const USABLE_KIB: u64 = 160 - 16;
const TAIL_MS: u64 = 52;

struct Config {
    gap: u64,
    rate: u64,
    held: u64,
    root: u64,
    fresh: bool,
    cancel_first: bool,
}

impl Config {
    fn parse(input: &Value) -> Option<Self> {
        let v = &input["token_window"];
        if !fields(input, &["token_window"])
            || !fields(
                v,
                &["gap_ms link_kib_ms protect_kib_ms held_kib root_kib cancel_first fresh"],
            )
        {
            return None;
        }
        let read = |key: &str, min, max| v[key].as_u64().filter(|n| (min..=max).contains(n));
        let link = read("link_kib_ms", 1, 8)?;
        let protected = read("protect_kib_ms", 0, link)?;
        Some(Self {
            gap: read("gap_ms", 1, 200)?,
            rate: link - protected,
            held: read("held_kib", 0, USABLE_KIB)?,
            root: read("root_kib", 0, REQUEST_KIB * PHASES)?,
            fresh: v["fresh"].as_bool()?,
            cancel_first: v["cancel_first"].as_bool()?,
        })
    }

    // Derive every pre-decision value from accepted intervals. Releases restore
    // space only. A full grant spends the entire one-request burst, so rate
    // credit depends solely on elapsed time since the last grant.
    fn matches(&self, report: &Value, inputs: &Value) -> bool {
        if !fields(
            report,
            &["schema synthetic source resource_lease execution_allowed inputs rows totals"],
        ) || report["schema"] != "tachy.token.window.v1"
            || report["source"] != "admission-replay"
            || report["synthetic"] != true
            || report["execution_allowed"] != false
            || report["resource_lease"] != false
            || report["inputs"] != *inputs
        {
            return false;
        }
        let Some(rows) = report["rows"]
            .as_array()
            .filter(|rows| rows.len() == PHASES as usize)
        else {
            return false;
        };
        let mut grants = 0;
        let mut cancelled = 0;
        let mut last = None;
        let mut peak = self.held;
        let mut end = (PHASES - 1) * self.gap;
        let mut active: Vec<(&str, u64)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let phase = i as u64 + 1;
            let at = (phase - 1) * self.gap;
            active.retain(|&(_, release)| release > at);
            // The shared limit holds at most three grants, so G2 always has
            // room when both preparation positions of G1 are occupied.
            let group = if active.iter().filter(|(g, _)| *g == "G1").count() < 2 {
                "G1"
            } else {
                "G2"
            };
            let room = USABLE_KIB - self.held - active.len() as u64 * REQUEST_KIB;
            let budget = self.root - grants * REQUEST_KIB;
            let credit = match last {
                Some(previous) => REQUEST_KIB.min((at - previous) * self.rate),
                None if self.rate == 0 => 0,
                None => REQUEST_KIB,
            };
            let mut release = None;
            let outcome = if !self.fresh {
                "stale"
            } else if budget < REQUEST_KIB {
                "budget"
            } else if room < REQUEST_KIB {
                "space"
            } else if credit < REQUEST_KIB {
                "rate"
            } else {
                // Nonzero credit proves the effective rate is positive.
                let until = at + REQUEST_KIB.div_ceil(self.rate) + TAIL_MS;
                active.push((group, until));
                grants += 1;
                last = Some(at);
                peak = peak.max(self.held + active.len() as u64 * REQUEST_KIB);
                end = end.max(until);
                release = Some(until);
                if self.cancel_first && phase == 1 {
                    cancelled += 1;
                    "cancelled"
                } else {
                    "admitted"
                }
            };
            if *row
                != json!({
                    "phase":phase, "at_ms":at, "group":group, "room_kib":room,
                    "credit_kib":credit, "budget_kib":budget, "outcome":outcome, "release_ms":release
                })
            {
                return false;
            }
        }
        report["totals"]
            == json!({
                "grants":grants, "cancelled":cancelled, "deferred":PHASES-grants,
                "charged_kib":REQUEST_KIB*grants, "peak_held_kib":peak, "final_held_kib":self.held,
                "end_ms":end, "required_kib_s":(REQUEST_KIB*1000).div_ceil(self.gap),
                "available_kib_s":self.rate*1000, "rate_fit":REQUEST_KIB<=self.rate*self.gap
            })
    }
}

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    match name {
        "demo" => Ok(json!({"token_window":{
            "gap_ms":32,"link_kib_ms":2,"protect_kib_ms":1,"held_kib":0,
            "root_kib":384,"cancel_first":false,"fresh":true
        }})),
        "-" => {
            let mut bytes = Vec::new();
            stdin
                .take(8193)
                .read_to_end(&mut bytes)
                .map_err(|_| INVALID_INPUT)?;
            if bytes.len() > 8192 {
                return Err(INVALID_INPUT);
            }
            let value = serde_json::from_slice::<Unique>(&bytes)
                .map_err(|_| INVALID_INPUT)?
                .0;
            Config::parse(&value).ok_or(INVALID_INPUT)?;
            Ok(value)
        }
        _ => Err(INVALID_INPUT),
    }
}

pub(super) fn check(input: &Value, report: &Value) -> bool {
    Config::parse(input).is_some_and(|cfg| cfg.matches(report, &input["token_window"]))
}

pub(super) fn display(report: &Value) {
    let totals = &report["totals"];
    println!(
        "连续供数演练 · 每 {} 毫秒申请 48 KiB · 仅回放预取准入",
        report["inputs"]["gap_ms"]
    );
    println!(
        "批准 {} 笔（含取消 {} 笔）  推迟 {} 笔  根作业累计扣减 {} KiB",
        totals["grants"], totals["cancelled"], totals["deferred"], totals["charged_kib"]
    );
    let fit = if totals["rate_fit"] == true {
        "满足速率条件，仍受在途空间和根预算限制"
    } else {
        "净速率不足以持续预取"
    };
    println!(
        "持续预取需要 {} KiB/s  可用 {} KiB/s  {fit}",
        totals["required_kib_s"], totals["available_kib_s"]
    );
    println!("以下为决策前的余额，时间用逻辑毫秒，额度用 KiB。");
    for row in report["rows"].as_array().into_iter().flatten() {
        let outcome = match row["outcome"].as_str() {
            Some("admitted") => "批准",
            Some("cancelled") => "批准后取消，仍占用至核销",
            Some("stale") => "推迟，提示过期",
            Some("budget") => "推迟，根预算不足",
            Some("space") => "推迟，在途空间不足",
            Some("rate") => "推迟，速率额度不足",
            _ => return,
        };
        let release = row["release_ms"]
            .as_u64()
            .map_or_else(String::new, |at| format!("  核销 {at}"));
        println!(
            "第 {} 笔  到达 {}  {}  空间 {}  速率额度 {}  根余额 {}  {outcome}{release}",
            row["phase"],
            row["at_ms"],
            row["group"].as_str().unwrap_or_default(),
            row["room_kib"],
            row["credit_kib"],
            row["budget_kib"]
        );
    }
    println!(
        "出口占用峰值 {} KiB  最终占用 {} KiB  结束时刻 {} 毫秒",
        totals["peak_held_kib"], totals["final_held_kib"], totals["end_ms"]
    );
    println!("本机离线推演未执行实际搬运或分配计算槽，未测量生产吞吐。");
}
