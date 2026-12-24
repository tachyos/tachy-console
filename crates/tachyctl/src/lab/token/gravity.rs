//! Independent checks for the six local queue estimates. No scheduler call
//! or resource admission is exposed by this CLI.
use super::super::Unique;
use super::{INVALID_INPUT, Value, fields, json};
use std::io::Read;

struct Config {
    slot: u64,
    local: u64,
    rate: u64,
    busy: u64,
    resident: u64,
    fresh: bool,
}

impl Config {
    fn parse(input: &Value) -> Option<Self> {
        let g = &input["token_gravity"];
        if !fields(input, &["token_gravity"])
            || !fields(
                g,
                &["slot_ms local_ms rate_kib_ms busy_kib resident_ranks fresh"],
            )
        {
            return None;
        }
        let bounded = |k: &str, lo, hi| g[k].as_u64().filter(|n| (lo..=hi).contains(n));
        Some(Self {
            slot: bounded("slot_ms", 0, 600)?,
            local: bounded("local_ms", 0, 600)?,
            rate: bounded("rate_kib_ms", 1, 64)?,
            busy: bounded("busy_kib", 0, 32)?,
            resident: bounded("resident_ranks", 0, 4)?,
            fresh: g["fresh"].as_bool()?,
        })
    }

    fn row(&self, policy: &str) -> Value {
        let local_first = self.local < self.slot;
        if !self.fresh {
            return json!({"policy":policy,"group":if local_first {"G2"} else {"G1"},
                "slot_ms":self.slot.min(self.local),"visible_ms":null,"start_ms":null,"extra_ms":null,
                "copy_kib":null,"preload":false,"reason":"stale","evaluated":1});
        }
        let resident = if matches!(policy, "D" | "E" | "F") {
            self.resident
        } else {
            0
        };
        let copy = 12 * (4 - resident);
        let reason = if copy == 0 {
            "local"
        } else if matches!(policy, "A" | "B") {
            "on_demand"
        } else if self.slot == 0 {
            "no_overlap"
        } else if self.busy + copy > 80 - 16 {
            "protected"
        } else {
            "overlap"
        };
        let preload = reason == "overlap";
        let mut times = [0; 4];
        for (ix, delay) in [18, 16, 24, 52].into_iter().enumerate() {
            let ordinal = ix as u64 + 1;
            if ordinal > resident {
                let start = if preload { 0 } else { self.slot };
                times[ix] = start + (12 * (ordinal - resident)).div_ceil(self.rate) + delay;
            }
        }
        let start = times.into_iter().fold(self.slot, u64::max);
        // G2 is already local. If its queue is shortest it cannot be beaten.
        // On equal starts prefer the shorter queue, then the lower group ID.
        let compare =
            matches!(policy, "B" | "E") || (policy == "F" && !local_first && start > self.slot);
        let evaluated = if compare { 2 } else { 1 };
        if local_first || (compare && self.local < start) {
            return json!({"policy":policy,"group":"G2","slot_ms":self.local,"visible_ms":[0,0,0,0],
                "start_ms":self.local,"extra_ms":0,"copy_kib":0,"preload":false,
                "reason":"local","evaluated":evaluated});
        }
        json!({"policy":policy,"group":"G1","slot_ms":self.slot,"visible_ms":times,"start_ms":start,
            "extra_ms":start-self.slot,"copy_kib":copy,"preload":preload,
            "reason":reason,"evaluated":evaluated})
    }
}

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    match name {
        "demo" => Ok(
            json!({"token_gravity":{"slot_ms":80,"local_ms":110,"rate_kib_ms":1,
            "busy_kib":0,"resident_ranks":2,"fresh":true}}),
        ),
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
    let Some(g) = Config::parse(input) else {
        return false;
    };
    let rows = ["A", "B", "C", "D", "E", "F"].map(|policy| g.row(policy));
    *report
        == json!({"schema":"tachy.token.gravity.v1","source":"projection","synthetic":true,
        "execution_allowed":false,"resource_lease":false,"inputs":input["token_gravity"],"rows":rows})
}

pub(super) fn display(report: &Value) {
    println!("本机排队推演 · 逻辑毫秒 · 未分配资源，耗时为估算");
    println!(
        "A 最短队列按需取  B 比较开工  C 排队时预取  D 利用驻留  E 利用驻留并比较开工  F 仅有额外等待时比较"
    );
    for row in report["rows"].as_array().into_iter().flatten() {
        let reason = match row["reason"].as_str() {
            Some("local") => "已驻留",
            Some("on_demand") => "按需准备",
            Some("no_overlap") => "无排队时间",
            Some("protected") => "保留前台余量",
            Some("overlap") => "排队时预取",
            _ => "提示过期，等待复验",
        };
        let show = |k: &str| {
            row[k]
                .as_u64()
                .map_or_else(|| "未知".to_owned(), |n| n.to_string())
        };
        println!(
            "{}  {}  排队 {}  开工 {}  额外等待 {}  复制 {} KiB  评估 {} 组  {reason}",
            row["policy"].as_str().unwrap_or_default(),
            row["group"].as_str().unwrap_or_default(),
            row["slot_ms"],
            show("start_ms"),
            show("extra_ms"),
            show("copy_kib"),
            row["evaluated"]
        );
    }
}
