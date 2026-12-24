//! A and B only price hypothetical output and its accompanying inputs.
//! The production path never calls this code. All hourly costs are fixed (v = 0).
use super::hour::{Hour, SCALE, SECONDS, difference, money, product};
use tachy_console_contracts::cost::{
    Assumptions, BASIS_POINTS, CostError, MICRO, PriceInput, Quote, Quotes, Rate,
};

// One Token/s for an hour is 3,600/1,000,000 = 9/2,500 million Token.
const HOUR_NUM: u128 = SECONDS as u128 / 400;
const HOUR_DEN: u128 = 1_000_000 / 400;
const BLEND_SCALE: u128 = MICRO * MICRO * BASIS_POINTS;
const QUOTE_SCALE: u128 = BLEND_SCALE * HOUR_DEN;
const COST_FACTOR: u128 = QUOTE_SCALE / SCALE;
const MAX_SAFE_INTEGER: u128 = 9_007_199_254_740_991;
const _: () = assert!(QUOTE_SCALE.is_multiple_of(SCALE));

pub(super) fn unit_price(hour: &Hour, tps: u64) -> Result<Option<String>, CostError> {
    if tps == 0 {
        return Ok(None);
    }
    let n = product(&[hour.atoms, HOUR_DEN])?;
    let d = product(&[SCALE, hour.hours, HOUR_NUM, tps.into()])?;
    Ok(Some(money(n, d)))
}

fn threshold(cost: u128, contribution: u128) -> Result<(Option<u64>, &'static str), CostError> {
    match (cost, contribution) {
        (0, 0) => Ok((Some(0), "balanced")),
        (0, _) => Ok((Some(0), "no_fixed_cost")),
        (_, 0) => Ok((None, "no_contribution")),
        _ => {
            let tps = cost.div_ceil(contribution);
            if tps > MAX_SAFE_INTEGER {
                return Err(CostError::OutOfRange);
            }
            Ok((Some(tps as u64), "finite"))
        }
    }
}

fn quote(input: &Assumptions, hour: &Hour, rates: &[Rate; 3]) -> Result<Quote, CostError> {
    let [normal, hit, output] = rates;
    let weighted = normal.micros * (BASIS_POINTS - input.hit_bp) + hit.micros * input.hit_bp;
    let blend = weighted * input.ratio_micros + output.micros * MICRO * BASIS_POINTS;
    // Keep both sides on the same denominator (QUOTE_SCALE * lifetime).
    // At the maximum accepted input, the largest numerator stays below 8e36.
    let contribution = product(&[blend, HOUR_NUM, hour.hours])?;
    let billed = product(&[contribution, input.qualified_tps.into()])?;
    let fixed = product(&[hour.atoms, COST_FACTOR])?;
    let denominator = QUOTE_SCALE * hour.hours;
    let (breakeven, breakeven_state) = threshold(fixed, contribution)?;
    Ok(Quote {
        normal: normal.text.clone(),
        hit: hit.text.clone(),
        output: output.text.clone(),
        blended: money(blend, BLEND_SCALE),
        quote: money(billed, denominator),
        delta: difference(billed, fixed, denominator),
        breakeven,
        breakeven_state,
    })
}

pub(super) fn compare(
    input: &Assumptions,
    hour: &Hour,
) -> Result<Option<(&'static str, Quotes)>, CostError> {
    let (selected, custom) = match &input.price {
        PriceInput::NoPrice => return Ok(None),
        PriceInput::A => ("A", None),
        PriceInput::B => ("B", None),
        PriceInput::Custom(rates) => ("custom", Some(quote(input, hour, rates)?)),
    };
    let a = quote(
        input,
        hour,
        &[Rate::parse("2")?, Rate::parse("0.04")?, Rate::parse("8")?],
    )?;
    let b = quote(
        input,
        hour,
        &[Rate::parse("1")?, Rate::parse("0.02")?, Rate::parse("4")?],
    )?;
    Ok(Some((selected, Quotes { a, b, custom })))
}
