//! Independent validation of the five matched 60-second windows. Only the
//! frozen counts and timing inputs come from the fixture. Never recompute
//! qualification from an aggregate percentile or round before selecting.
use super::{Value, json};
use serde::Deserialize;

const LOAD: [u64; 5] = [2, 6, 10, 14, 18];
const METHODS: [&str; 5] = ["mixed", "split", "batch", "reuse", "staging"];
const EXTRA: [u64; 5] = [0, 18, 11, 14, 22];
const SAMPLES: &str = include_str!("../../../../../../tools/cell-lab/windows.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    method: String,
    extra_yuan: u64,
    observations: [[u64; 6]; 5],
}

fn rounded(amount: u64, count: u64) -> u64 {
    amount / count + u64::from(2 * (amount % count) >= count)
}

pub(super) fn projection(base: u64) -> Option<Value> {
    let source: [Series; 5] = serde_json::from_str(SAMPLES).ok()?;
    let mut methods = Vec::new();
    let mut totals = [[0; 5]; 5];
    for (i, series) in source.iter().enumerate() {
        if series.method != METHODS[i] || series.extra_yuan != EXTRA[i] {
            return None;
        }
        let mut samples = Vec::new();
        let mut pass = [0; 5];
        for (j, [short, long, first, tpot, gap, wait]) in
            series.observations.into_iter().enumerate()
        {
            if short > 75 || long > 25 || first == 0 || tpot == 0 || gap == 0 || wait > first {
                return None;
            }
            let requests = LOAD[j] * 50;
            pass[j] = short + long;
            let qualified = requests * pass[j] / 100;
            let tokens = qualified * 128;
            totals[i][j] = tokens;
            let cost = (base > 0 && tokens > 0)
                .then(|| rounded((base + EXTRA[i]) * 100_000_000, 60 * tokens));
            samples.push(json!({
                "qps":LOAD[j],"requests":requests,"qualified":qualified,"tokens":tokens,
                "short":requests*short/100,"long":requests*long/100,"percent":pass[j],
                "ttft_ms":first,"tpot_ms":tpot,"gap_ms":gap,"wait_ms":wait,"fen_per_million":cost
            }));
        }
        // Stop at the first sub-threshold sample. Only interpolate across
        // the two neighboring measurements, never into an unobserved tail.
        let n = pass.iter().take_while(|&&v| v >= 90).count();
        let peak = n.checked_sub(1).map(|k| LOAD[k]);
        let crossing = (1..5).contains(&n).then(|| {
            let a = pass[n - 1] - 90;
            let b = 90 - pass[n];
            rounded(1000 * (LOAD[n - 1] * b + LOAD[n] * a), a + b)
        });
        methods.push(
            json!({"method":METHODS[i],"extra_yuan":EXTRA[i],"peak_qps":peak,
            "crossing_milli_qps":crossing,"samples":samples}),
        );
    }
    // Compare rational cost per delivered token at the same load. Stable
    // order resolves exact ties. No quote or no qualified option gives null.
    let cheapest = std::array::from_fn::<_, 5, _>(|j| {
        (0..5)
            .filter(|&i| base > 0 && totals[i][j] >= 90 * LOAD[j] * 50 * 128 / 100)
            .min_by(|&a, &b| {
                ((base + EXTRA[a]) * totals[b][j]).cmp(&((base + EXTRA[b]) * totals[a][j]))
            })
            .map(|i| METHODS[i])
    });
    Some(
        json!({"source":"synthetic-60s-v1","seconds":60,"arrival_seconds":50,"threshold":90,
        "tokens_per_request":128,"methods":methods,"cheapest":cheapest}),
    )
}

pub(super) fn display(w: &Value, unknown: bool) {
    let labels = ["混部", "分离", "组批", "状态复用", "独立接收"];
    if unknown {
        println!("基础成本未知，暂停成本比较。各档混部基线的交付数如下。");
    }
    for (i, load) in LOAD.into_iter().enumerate() {
        let Some(name) = w["cheapest"][i].as_str() else {
            if unknown {
                let sample = &w["methods"][0]["samples"][i];
                println!(
                    "{load:>2} 请求/秒  混部  达标 {} / {}  合格输出 {}",
                    sample["qualified"], sample["requests"], sample["tokens"]
                );
            } else {
                println!("{load:>2} 请求/秒  无达标方案");
            }
            continue;
        };
        if let Some(k) = METHODS.iter().position(|&v| v == name) {
            let sample = &w["methods"][k]["samples"][i];
            let Some(fen) = sample["fen_per_million"].as_u64() else {
                continue;
            };
            println!(
                "{load:>2} 请求/秒  {}  达标 {} / {}  合格输出 {}  每百万词元 {}.{:02} 元",
                labels[k],
                sample["qualified"],
                sample["requests"],
                sample["tokens"],
                fen / 100,
                fen % 100
            );
        }
    }
}
