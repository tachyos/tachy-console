//! Read-only allocation and billing statements. Accept only a complete report
//! for the exact simulation requested on stdin (or the frozen demo).
use super::super::Unique;
use super::{INVALID_INPUT, Value, delivery, fields, json};
use std::io::Read;
use tachy_console_contracts::billing::{
    MAX_REQUEST_BYTES, REPORT_SCHEMA, REQUEST_SCHEMA, decode_request,
};

fn sample(bill: bool) -> Value {
    if bill {
        json!({
            "schema":REQUEST_SCHEMA,
            "usage":{"input":10000000,"read":8000000,"write":1000000,"output":1000000},
            "rates":{"normal":200,"hit":4,"write":400,"output":800},
            "write_mode":"exclusive","context":32768,"batch":false,
            "boundary":30,"commitment":0,"revision":1,"repeat":false
        })
    } else {
        json!({"token_allocation":"hour-v1","hourly_cents":1200,"alpha_weight":2,
               "beta_weight":1,"repeat":false,"supply":"ready"})
    }
}

pub(super) fn input(bill: bool, name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    let raw = match name {
        "demo" => sample(bill).to_string().into_bytes(),
        "-" => {
            let mut raw = Vec::new();
            stdin
                .take(MAX_REQUEST_BYTES as u64 + 1)
                .read_to_end(&mut raw)
                .map_err(|_| INVALID_INPUT)?;
            if raw.len() > MAX_REQUEST_BYTES {
                return Err(INVALID_INPUT);
            }
            raw
        }
        _ => return Err(INVALID_INPUT),
    };
    if bill {
        let request = decode_request(&raw).map_err(|_| INVALID_INPUT)?;
        return serde_json::to_value(request).map_err(|_| INVALID_INPUT);
    }
    let value = serde_json::from_slice::<Unique>(&raw)
        .map_err(|_| INVALID_INPUT)?
        .0;
    if !fields(
        &value,
        &["token_allocation hourly_cents alpha_weight beta_weight repeat supply"],
    ) || value["token_allocation"] != "hour-v1"
        || !value["repeat"].is_boolean()
        || !matches!(
            value["supply"].as_str(),
            Some("ready" | "unused" | "cancelled" | "hole" | "stale")
        )
        || !value["hourly_cents"]
            .as_u64()
            .is_some_and(|v| v <= 100_000_000)
        || !["alpha_weight", "beta_weight"]
            .into_iter()
            .all(|k| value[k].is_null() || value[k].as_u64().is_some_and(|v| v <= 10000))
    {
        return Err(INVALID_INPUT);
    }
    Ok(value)
}

pub(super) fn allocation(input: &Value, r: &Value) -> bool {
    if !fields(
        r,
        &["schema synthetic inputs totals segments supply cash_savings capacity_gain"],
    ) || r["schema"] != "tachy.token.allocation.v1"
        || r["synthetic"] != true
        || r["inputs"] != *input
        || !r["cash_savings"].is_null()
        || !r["capacity_gain"].is_null()
        || !delivery::supply(&r["supply"], input["supply"].as_str().unwrap_or(""))
    {
        return false;
    }
    let Some(total) = input["hourly_cents"].as_u64() else {
        return false;
    };
    // One hour split into 30/15/15 minutes, then the shared portion split
    // between two projects. Stable ties use time order and then alpha.
    let (shared, retry, idle) = match total % 4 {
        0 => (total / 2, total / 4, total / 4),
        1 => (total / 2 + 1, total / 4, total / 4),
        2 => (total / 2, total / 4 + 1, total / 4),
        _ => (total / 2, total / 4 + 1, total / 4 + 1),
    };
    let (alpha, beta, pending) = match (
        input["alpha_weight"].as_u64(),
        input["beta_weight"].as_u64(),
    ) {
        (Some(a), Some(b)) if a + b > 0 => {
            let first = (shared * a + (a + b) / 2) / (a + b);
            (first, shared - first, 0)
        }
        _ => (0, 0, shared),
    };
    r["totals"]
        == json!({
            "total":total,"direct":retry,"shared":alpha+beta,"idle":idle,"unallocated":pending,
            "alpha":alpha+retry,"beta":beta,"unique_events":3,"duplicates":u8::from(input["repeat"]==true),
            "busy_minutes":45,"idle_minutes":15
        })
        && r["segments"]
            == json!([
                {"id":"shared","start":0,"end":30,"cost":shared,"alpha":alpha,"beta":beta,"idle":0,"unallocated":pending},
                {"id":"retry","start":30,"end":45,"cost":retry,"alpha":retry,"beta":0,"idle":0,"unallocated":0},
                {"id":"idle","start":45,"end":60,"cost":idle,"alpha":0,"beta":0,"idle":idle,"unallocated":0}
            ])
}

pub(super) fn billing(input: &Value, r: &Value) -> bool {
    // Only known, bounded inputs can reach this method. Check the quoted
    // request independently of the fixed two sales in the hourly statement.
    let Ok(req) = decode_request(input.to_string().as_bytes()) else {
        return false;
    };
    let normal = req.normal_tokens();
    let i = req.input();
    let factor: u64 = if i.batch {
        50
    } else if i.context > 32768 {
        200
    } else {
        100
    };
    let charge = normal * i.rates.normal
        + i.usage.read * i.rates.hit
        + i.usage.write * i.rates.write
        + i.usage.output * i.rates.output;
    let total = (charge * factor + 50_000_000) / 100_000_000;
    let mut quoted = 0_i64;
    let sales = [29, 30].map(|t| {
        let (plan, amount) = if t < i.boundary {
            ("A", 1232)
        } else {
            ("B", 616)
        };
        quoted += amount;
        json!({"accepted":t,"delivered":t+2,"plan":plan,"amount":amount})
    });
    let accrued = quoted.max(i.commitment as i64);
    let history:Vec<_>=(1..=i.revision).map(|rev|{
        let supplier:i64=if rev==1 {2500}else{2000};
        let cost=40000+supplier;
        let refund=if rev>=4{200}else{0};
        let settled=(rev>=3).then_some(accrued-refund);
        json!({"revision":rev,"rental":38400,"other":1600,"supplier":supplier,"estimated":rev==1,
               "cost":cost,"quoted":quoted,"accrued":accrued,"refund":refund,"settled":settled,
               "margin":settled.map(|v|v-cost),"cash":if rev==5{settled}else{None}})
    }).collect();
    *r == json!({"schema":REPORT_SCHEMA,"synthetic":true,"inputs":input,
               "quote":{"normal":normal,"factor":factor,"total":total},"sales":sales,"history":history,
               "duplicates":u8::from(i.repeat),"supplier_device_hours":null})
}

pub(super) fn display(r: &Value) {
    println!("本机合成演练 · 人民币分 · 不写账");
    if r["schema"] == REPORT_SCHEMA {
        let row = &r["history"][r["inputs"]["revision"].as_u64().unwrap() as usize - 1];
        println!(
            "单笔试算 {}  账单修订 {}  混合成本 {}  应计 {}  已结算 {}  回款 {}  经营差额 {}",
            r["quote"]["total"],
            row["revision"],
            row["cost"],
            row["accrued"],
            row["settled"],
            row["cash"],
            row["margin"]
        );
    } else {
        let t = &r["totals"];
        println!(
            "整窗 {}  甲 {}  乙 {}  空闲 {}  待分摊 {}  另核实际消费位置 {}",
            t["total"],
            t["alpha"],
            t["beta"],
            t["idle"],
            t["unallocated"],
            r["supply"]["consumed_tokens"]
        );
    }
}
