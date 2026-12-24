//! All products use the decoded bounds in console-contracts::cost::values.
//! Three millionth-precision factors (kW, PUE, CNY/kWh) need 18 decimal
//! places. Carry the additional lifetime denominator through every calculation.
use tachy_console_contracts::cost::{BASIS_POINTS, CostError, CostParts, Costs, MICRO, PowerInput};

pub(super) const SCALE: u128 = MICRO * MICRO * MICRO;
pub(super) const NODES: u8 = 4;
pub(super) const CARDS: u8 = NODES * 8;
pub(super) const SECONDS: u64 = 3_600;
const YEAR_HOURS: u128 = 8_760;

pub(super) fn product(factors: &[u128]) -> Result<u128, CostError> {
    factors
        .iter()
        .copied()
        .try_fold(1u128, u128::checked_mul)
        .ok_or(CostError::OutOfRange)
}

/// Round half away from zero only at display time. The largest denominator
/// (a unit cost at max throughput) is below 10^32, so the remainder fits.
fn cents(n: u128, d: u128) -> u128 {
    (n / d) * 100 + ((n % d) * 100 + d / 2) / d
}

fn decimal(cents: u128, negative: bool) -> String {
    let sign = if negative && cents != 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", cents / 100, cents % 100)
}

pub(super) fn money(n: u128, d: u128) -> String {
    decimal(cents(n, d), false)
}

pub(super) fn difference(left: u128, right: u128, d: u128) -> String {
    decimal(cents(left.abs_diff(right), d), left < right)
}

/// Cost = atoms / (SCALE * hours). The 1 h window divides straight-line
/// depreciation by lifetime hours, with no rounding of the hourly charge.
pub(super) struct Hour {
    pub atoms: u128,
    pub hours: u128,
    pub parts: CostParts,
}

impl Hour {
    pub fn new(costs: &Costs) -> Result<Self, CostError> {
        let hours = match costs {
            Costs::Owned { years, .. } => u128::from(*years) * YEAR_HOURS,
            _ => 1,
        };
        let per_micro = (SCALE / MICRO) * hours;
        let mut rental = None;
        let mut depreciation = None;
        let mut power = None;
        let mut other = None;
        let mut inclusive = None;
        match costs {
            Costs::Rental { rent, other: extra } => {
                rental = Some(product(&[*rent, u128::from(CARDS), per_micro])?);
                other = Some(extra * per_micro);
            }
            Costs::Inclusive { hourly } => inclusive = Some(hourly * per_micro),
            Costs::Owned {
                purchase,
                residual_bp,
                energy,
                electricity,
                other: extra,
                ..
            } => {
                depreciation = Some(product(&[
                    *purchase,
                    BASIS_POINTS - residual_bp,
                    SCALE / (MICRO * BASIS_POINTS),
                ])?);
                let (kwh, multiplier) = match energy {
                    PowerInput::It { kw, pue } => (*kw, *pue),
                    PowerInput::Facility { kwh } => (*kwh, MICRO),
                };
                power = Some(product(&[kwh, multiplier, *electricity, hours])?);
                other = Some(extra * per_micro);
            }
        }
        let denom = SCALE * hours;
        let mut atoms = 0u128;
        let mut components = 0u128;
        for amount in [rental, depreciation, power, other, inclusive]
            .into_iter()
            .flatten()
        {
            atoms = atoms.checked_add(amount).ok_or(CostError::OutOfRange)?;
            components += cents(amount, denom);
        }
        let total = cents(atoms, denom);
        let show = |n| money(n, denom);
        let parts = CostParts {
            rental: rental.map(show),
            depreciation: depreciation.map(show),
            power: power.map(show),
            other: other.map(show),
            inclusive: inclusive.map(show),
            rounding: decimal(total.abs_diff(components), total < components),
        };
        Ok(Self {
            atoms,
            hours,
            parts,
        })
    }
}
