//! Numeric wire limits shared with the local CLI. No floating-point conversion.
use super::{CostError, Demo, Energy, Price, Purchase};
use CostError::{InvalidRequest, OutOfRange};

pub const MICRO: u128 = 1_000_000;
pub const BASIS_POINTS: u128 = 10_000;

fn decimal(text: &str, limit: u128, digits: u32) -> Result<u128, CostError> {
    let (whole, tail) = match text.split_once('.') {
        Some((_, "")) => return Err(InvalidRequest),
        Some(pair) => pair,
        None => (text, ""),
    };
    if whole.is_empty()
        || (whole.len() > 1 && whole.starts_with('0'))
        || !whole
            .bytes()
            .chain(tail.bytes())
            .all(|b| b.is_ascii_digit())
        || tail.len() > digits as usize
    {
        return Err(InvalidRequest);
    }
    let head = whole.parse::<u128>().map_err(|_| OutOfRange)?;
    let rest = tail
        .bytes()
        .fold(0u128, |n, b| n * 10 + u128::from(b - b'0'));
    if head > limit || (head == limit && rest != 0) {
        return Err(OutOfRange);
    }
    Ok(head * 10u128.pow(digits) + rest * 10u128.pow(digits - tail.len() as u32))
}

fn micro(text: &str, limit: u128) -> Result<u128, CostError> {
    decimal(text, limit, 6)
}

fn percent(text: &str) -> Result<u128, CostError> {
    decimal(text, 100, 2)
}

/// The exact input text and its value in millionths, retained for price comparisons.
#[derive(Debug)]
pub struct Rate {
    pub text: String,
    pub micros: u128,
}
impl Rate {
    pub fn parse(text: &str) -> Result<Self, CostError> {
        Ok(Self {
            micros: micro(text, 10_000)?,
            text: text.to_owned(),
        })
    }
}

#[derive(Debug)]
pub enum PriceInput {
    A,
    B,
    Custom([Rate; 3]),
    NoPrice,
}

/// Amounts in millionths except basis points and years. An existing facility
/// meter is already inclusive, so only the IT case has a PUE multiplier.
#[derive(Debug)]
pub enum PowerInput {
    It { kw: u128, pue: u128 },
    Facility { kwh: u128 },
}

#[derive(Debug)]
pub enum Costs {
    Rental {
        rent: u128,
        other: u128,
    },
    Owned {
        purchase: u128,
        residual_bp: u128,
        years: u64,
        energy: PowerInput,
        electricity: u128,
        other: u128,
    },
    Inclusive {
        hourly: u128,
    },
}

#[derive(Debug)]
pub struct Assumptions {
    pub costs: Costs,
    pub qualified_tps: u64,
    pub ratio_micros: u128,
    pub hit_bp: u128,
    pub price: PriceInput,
}

impl TryFrom<&Demo> for Assumptions {
    type Error = CostError;
    fn try_from(input: &Demo) -> Result<Self, Self::Error> {
        let qualified_tps = input.qualified_tps;
        if qualified_tps > 10_000_000 {
            return Err(OutOfRange);
        }
        let ratio_micros = micro(&input.input_ratio, 1_000)?;
        let hit_bp = percent(&input.hit_percent)?;
        let costs = match &input.purchase {
            Purchase::Rental { rent, other } => Costs::Rental {
                rent: micro(rent, 1_000_000)?,
                other: micro(other, 1_000_000)?,
            },
            Purchase::Inclusive { hourly } => Costs::Inclusive {
                hourly: micro(hourly, 1_000_000)?,
            },
            Purchase::Owned {
                purchase,
                residual_percent,
                years,
                energy,
                electricity,
                other,
            } => {
                if !(1..=100).contains(years) {
                    return Err(OutOfRange);
                }
                let energy = match energy {
                    Energy::It { kw, pue } => {
                        let pue = micro(pue, 10)?;
                        if pue < MICRO {
                            return Err(OutOfRange);
                        }
                        PowerInput::It {
                            kw: micro(kw, 100_000)?,
                            pue,
                        }
                    }
                    Energy::Facility { kwh } => PowerInput::Facility {
                        kwh: micro(kwh, 100_000)?,
                    },
                };
                Costs::Owned {
                    purchase: micro(purchase, 1_000_000_000_000)?,
                    residual_bp: percent(residual_percent)?,
                    years: *years,
                    energy,
                    electricity: micro(electricity, 100)?,
                    other: micro(other, 1_000_000)?,
                }
            }
        };
        let price = match &input.price {
            Price::A {} => PriceInput::A,
            Price::B {} => PriceInput::B,
            Price::None {} => PriceInput::NoPrice,
            Price::Custom {
                normal,
                hit,
                output,
            } => PriceInput::Custom([
                Rate::parse(normal)?,
                Rate::parse(hit)?,
                Rate::parse(output)?,
            ]),
        };
        Ok(Self {
            costs,
            qualified_tps,
            ratio_micros,
            hit_bp,
            price,
        })
    }
}
