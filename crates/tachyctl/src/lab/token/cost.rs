//! C42 reads one bounded contract object. The Console owns the calculation.
//! Validate amounts as decimal strings and reconcile displayed line items.
use super::{INVALID_INPUT, Value, fields, json};
use std::io::Read;
use tachy_console_contracts::cost::{
    MAX_REQUEST_BYTES, REPORT_SCHEMA, REQUEST_SCHEMA, decode_request,
};

const KEYS: &str = "schema environment synthetic execution_allowed resource_lease settled missing
    inputs window_seconds nodes cards currency tax qualified cost parts unit unit_state
    selected quotes capacity_state";

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    let request = match name {
        "-" => {
            let mut raw=Vec::new();
            stdin.take(MAX_REQUEST_BYTES as u64 + 1).read_to_end(&mut raw).map_err(|_| INVALID_INPUT)?;
            decode_request(&raw)
        }
        "production" => {
            let raw = json!({"schema": REQUEST_SCHEMA, "environment":"production"});
            decode_request(raw.to_string().as_bytes())
        },
        "A" | "B" | "zero" | "owned" | "inclusive" => {
            let purchase=match name {
                "owned" => json!({
                    "kind":"owned","purchase":"3200000","residual_percent":"10","years":4,
                    "energy":{"kind":"it","kw":"24","pue":"1.25"},"electricity":"0.8","other":"16"
                }),
                "inclusive" => json!({"kind":"inclusive","hourly":"400"}),
                _ => json!({"kind":"rental","rent":"12","other":"16"})
            };
            let raw=json!({"schema":REQUEST_SCHEMA, "environment":"demo", "purchase":purchase,
                "qualified_tps":if name=="zero"{0}else{10_000}, "input_ratio":"10","hit_percent":"80",
                "price":{"kind":if name=="B"{"B"}else{"A"}}
            });
            decode_request(raw.to_string().as_bytes())
        }
        _ => return Err(INVALID_INPUT),
    }.map_err(|_| INVALID_INPUT)?;
    serde_json::to_value(request).map_err(|_| INVALID_INPUT)
}

fn cents(value: &Value, signed: bool) -> Option<i64> {
    let text = value.as_str()?;
    let negative = text.starts_with('-');
    let (head, tail) = text.strip_prefix('-').unwrap_or(text).split_once('.')?;
    if (negative && !signed)
        || !(1..=12).contains(&head.len())
        || tail.len() != 2
        || (head.len() > 1 && head.starts_with('0'))
        || !head.bytes().chain(tail.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let amount = head.parse::<i64>().ok()? * 100 + tail.parse::<i64>().ok()?;
    if negative && amount == 0 {
        return None;
    }
    Some(if negative { -amount } else { amount })
}

fn parts(kind: &Value, p: &Value, total: i64) -> bool {
    let columns = ["rental", "depreciation", "power", "other", "inclusive"];
    let active: &[&str] = match kind.as_str() {
        Some("rental") => &["rental", "other"],
        Some("owned") => &["depreciation", "power", "other"],
        Some("inclusive") => &["inclusive"],
        _ => return false,
    };
    let Some(rounding) = cents(&p["rounding"], true) else {
        return false;
    };
    if !fields(p, &["rental depreciation power other inclusive rounding"]) || rounding.abs() > 1 {
        return false;
    }
    let mut sum = rounding;
    for k in columns {
        if active.contains(&k) {
            let Some(n) = cents(&p[k], false) else {
                return false;
            };
            sum += n;
        } else if !p[k].is_null() {
            return false;
        }
    }
    total == sum
}

// Both amounts are displayed to the cent. The intervals implied by rounding
// must overlap after converting a per-million figure back to the same hour.
fn reconciles(total: i64, per_million: i64, tokens: u64) -> bool {
    let qty = i128::from(tokens);
    let difference = i128::from(total) * 1_000_000 - i128::from(per_million) * qty;
    2 * difference.abs() <= 1_000_000 + qty
}

fn quote(row: &Value, rates: [&str; 3], cost: i64, tokens: u64) -> bool {
    let (Some(blend), Some(price), Some(delta)) = (
        cents(&row["blended"], false),
        cents(&row["quote"], false),
        cents(&row["delta"], true),
    ) else {
        return false;
    };
    let point = &row["breakeven"];
    let shape = "normal hit output blended quote delta breakeven breakeven_state";
    fields(row, &[shape])
        && row["normal"]==rates[0] && row["hit"]==rates[1] && row["output"]==rates[2]
        && reconciles(price, blend, tokens)
        // Delta is rounded on the unrounded values. Two displayed operands
        // can differ from that result by a cent.
        && (price-cost-delta).abs()<=1
        && match row["breakeven_state"].as_str() {
            Some("finite") => point.as_u64().is_some_and(|v|(1..=9_007_199_254_740_991).contains(&v)),
            Some("no_contribution") => point.is_null() && blend==0 && price==0,
            Some("no_fixed_cost") => point==0 && cost==0,
            Some("balanced") => point==0 && cost==0 && blend==0 && price==0,
            _ => false,
        }
}

fn prices(input: &Value, report: &Value, total: i64) -> bool {
    let rates = &input["price"];
    let quotes = &report["quotes"];
    if rates["kind"] == "none" {
        return quotes.is_null()
            && report["selected"].is_null()
            && report["missing"] == json!(["price", "settlement"]);
    }
    let Some(tokens) = report["qualified"].as_u64() else {
        return false;
    };
    let custom = &quotes["custom"];
    report["selected"] == rates["kind"]
        && report["missing"] == json!(["settlement"])
        && fields(quotes, &["A B custom"])
        && quote(&quotes["A"], ["2", "0.04", "8"], total, tokens)
        && quote(&quotes["B"], ["1", "0.02", "4"], total, tokens)
        && if rates["kind"] == "custom" {
            let values =
                ["normal", "hit", "output"].map(|key| rates[key].as_str().unwrap_or_default());
            quote(custom, values, total, tokens)
        } else {
            custom.is_null()
        }
}

pub(super) fn check(input: &Value, r: &Value) -> bool {
    if !fields(r, &[KEYS])
        || r["schema"] != REPORT_SCHEMA
        || r["environment"] != input["environment"]
        || r["execution_allowed"] != false
        || r["resource_lease"] != false
        || !r["settled"].is_null()
        || r["capacity_state"] != "unmeasured"
    {
        return false;
    }
    if input["environment"] == "production" {
        let absent = "inputs window_seconds nodes cards currency tax qualified
            cost parts unit selected quotes";
        return r["synthetic"] == false
            && r["unit_state"] == "missing"
            && r["missing"] == json!(["cost_profile", "qualified_usage", "price", "settlement"])
            && absent.split_ascii_whitespace().all(|k| r[k].is_null());
    }
    let Some(total) = cents(&r["cost"], false) else {
        return false;
    };
    let Some(q) = input["qualified_tps"]
        .as_u64()
        .and_then(|t| t.checked_mul(3600))
    else {
        return false;
    };
    r["inputs"] == *input
        && r["synthetic"] == true
        && r["currency"] == "CNY"
        && r["tax"] == "pre_tax"
        && r["nodes"] == 4
        && r["cards"] == 32
        && r["window_seconds"] == 3600
        && r["qualified"] == q
        && if q == 0 {
            r["unit"].is_null() && r["unit_state"] == "no_output"
        } else {
            cents(&r["unit"], false).is_some_and(|price| reconciles(total, price, q))
                && r["unit_state"] == "available"
        }
        && parts(&input["purchase"]["kind"], &r["parts"], total)
        && prices(input, r, total)
}

pub(super) fn display(r: &Value) {
    if r["environment"] == "production" {
        println!("生产核算尚未配置。缺少成本档案、合格用量、报价和结算证据。未使用演示值。");
        return;
    }
    println!("本机合成试算（平台只读，税前人民币）  4 台 / 32 卡  1 小时");
    println!(
        "合格输出 {} 个 Token  成本 {} 元",
        r["qualified"],
        r["cost"].as_str().unwrap_or_default()
    );
    if let Some(unit) = r["unit"].as_str() {
        println!("每百万合格输出成本 {unit} 元");
    } else {
        println!("无合格输出，单位成本不适用。");
    }
    if let Some(name) = r["selected"].as_str() {
        let price = &r["quotes"][name];
        println!(
            "价格档 {name}  假设报价 {} 元  假设差额 {} 元",
            price["quote"].as_str().unwrap_or_default(),
            price["delta"].as_str().unwrap_or_default()
        );
        match price["breakeven"].as_u64() {
            Some(n) => println!("保本吞吐 {n} Token/s"),
            None => println!("单位贡献为零，无法达到有限保本点。"),
        }
    } else {
        println!("缺少价格档，仅核算成本。");
    }
    println!("未测实机产能，无实际结算。仅查看，不分配资源。");
}
