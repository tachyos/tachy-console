//! Five fixed, matched synthetic cohorts. Aggregate SLO counts are separate
//! inputs from latency percentiles. The model never bills the replayed task.
use super::*;
const RATES: [u64; 5] = [2, 6, 10, 14, 18];
const METHODS: [&str; 5] = ["mixed", "split", "batch", "reuse", "staging"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    method: String,
    extra_yuan: u64,
    // short passes / 75, long passes / 25, four independent P95s in ms.
    observations: [[u64; 6]; 5],
}

fn unit(hourly: u64, tokens: u64) -> Option<u64> {
    if hourly == 0 || tokens == 0 {
        return None;
    }
    let denominator = tokens.checked_mul(60)?;
    let numerator = hourly.checked_mul(100_000_000)?;
    numerator
        .checked_add(denominator / 2)?
        .checked_div(denominator)
}

fn project(rows: [Series; 5], base: u64) -> Checked<Value> {
    ensure(base <= 10_000)?;
    let mut methods = vec![];
    let mut best: [Option<(u64, u64, &str)>; 5] = [None; 5];
    for (name, series) in METHODS.into_iter().zip(rows) {
        ensure(series.method == name && series.extra_yuan <= 10000)?;
        let total = if base == 0 {
            0
        } else {
            base + series.extra_yuan
        };
        let mut peak = None;
        let mut crossing = None;
        let mut previous = 0;
        let mut continuous = true;
        let mut cohorts = vec![];
        for (i, obs) in series.observations.iter().enumerate() {
            let [short, long, first, tpot, gap, wait] = *obs;
            ensure(short <= 75 && long <= 25 && ![first, tpot, gap].contains(&0) && wait <= first)?;
            let passed = short + long;
            let rate = RATES[i];
            let count = rate * 50;
            let qualified = passed * (count / 100);
            let tokens = qualified * 128;
            if continuous && passed >= 90 {
                peak = Some(rate);
            } else if continuous {
                if let Some(last) = peak {
                    // Exact rational interpolation in milli-requests/s, never
                    // a measured sample and never used to select a winner.
                    let span = previous - passed;
                    crossing = Some(
                        1000 * last + ((rate - last) * 1000 * (previous - 90) + span / 2) / span,
                    );
                }
                continuous = false;
            }
            previous = passed;
            if passed >= 90
                && total > 0
                && tokens > 0
                && best[i].is_none_or(|(h, t, _)| total * t < h * tokens)
            {
                best[i] = Some((total, tokens, name));
            }
            cohorts.push(json!({"qps":rate,"requests":count,"qualified":qualified,
                "short":short*(count/100),"long":long*(count/100),"tokens":tokens,
                "percent":passed,"ttft_ms":first,"tpot_ms":tpot,"gap_ms":gap,"wait_ms":wait,
                "fen_per_million":unit(total,tokens)}));
        }
        methods.push(json!({"method":name,"extra_yuan":series.extra_yuan,
            "peak_qps":peak,"crossing_milli_qps":crossing,"samples":cohorts}));
    }
    Ok(
        json!({"source":"synthetic-60s-v1","seconds":60,"arrival_seconds":50,
        "threshold":90,"tokens_per_request":128,"methods":methods,
        "cheapest":best.map(|entry|entry.map(|x|x.2))}),
    )
}

pub(super) fn windows(base: u64) -> Checked<Value> {
    let rows = serde_json::from_str(include_str!("../../windows.json")).map_err(|_| "cohorts")?;
    project(rows, base)
}

#[test]
fn missing_denominator_or_observation_never_becomes_a_price() {
    assert_eq!(unit(360, 0), None);
    assert_eq!(unit(0, 1), None);
    assert_eq!(unit(u64::MAX, 1), None);
    let mut rows: [Series; 5] = serde_json::from_str(include_str!("../../windows.json")).unwrap();
    rows[2].observations[1][2] = 0;
    assert!(project(rows, 360).is_err());
}
