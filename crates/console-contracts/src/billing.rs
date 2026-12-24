//! C46 local billing exercise. Money is pre-tax CNY in integer fen.
//! Price inputs apply to one example request. No settlement records are accepted.
use serde::{Deserialize, Serialize};

pub const REQUEST_SCHEMA: &str = "tachy.token.billing.v1";
pub const REPORT_SCHEMA: &str = "tachy.token.billing.report.v1";
pub const MAX_REQUEST_BYTES: usize = 8192;
pub const LONG_THRESHOLD: u32 = 32_768;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingError {
    InvalidRequest,
    OutOfRange,
    TooLarge,
    ConflictingAdjustment,
    IoError,
}

impl BillingError {
    pub fn diagnostic(self) -> &'static str {
        match self {
            Self::InvalidRequest => r#"{"error":"invalid_request"}"#,
            Self::OutOfRange => r#"{"error":"out_of_range"}"#,
            Self::TooLarge => r#"{"error":"too_large"}"#,
            Self::ConflictingAdjustment => r#"{"error":"conflicting_adjustment"}"#,
            Self::IoError => r#"{"error":"io_error"}"#,
        }
    }
}

/// Only decode_request can construct a validated input with a normalized token count.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Request {
    input: Input,
    #[serde(skip)]
    normal: u64,
}

impl Request {
    pub fn input(&self) -> &Input {
        &self.input
    }

    pub fn normal_tokens(&self) -> u64 {
        self.normal
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema: String,
    #[serde(deserialize_with = "super::named_fields")]
    pub usage: Usage,
    #[serde(deserialize_with = "super::named_fields")]
    pub rates: Rates,
    pub write_mode: String,
    pub context: u32,
    pub batch: bool,
    pub boundary: u8,
    pub commitment: u64,
    pub revision: u8,
    pub repeat: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub input: u64,
    pub read: u64,
    pub write: u64,
    pub output: u64,
}

/// Price in fen per million tokens for each billing category.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rates {
    pub normal: u64,
    pub hit: u64,
    pub write: u64,
    pub output: u64,
}

pub fn decode_request(bytes: &[u8]) -> Result<Request, BillingError> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(BillingError::TooLarge);
    }
    let input: Input = super::json_object(bytes).map_err(|_| BillingError::InvalidRequest)?;
    if input.schema != REQUEST_SCHEMA {
        return Err(BillingError::InvalidRequest);
    }
    let u = &input.usage;
    let r = &input.rates;
    if u.input > 1_000_000_000
        || u.output > 1_000_000_000
        || u.read > u.input
        || u.write > u.input
        || [r.normal, r.hit, r.write, r.output]
            .iter()
            .any(|&x| x > 1_000_000)
        || !(1..=1_000_000).contains(&input.context)
        || !(1..=59).contains(&input.boundary)
        || input.commitment > 1_000_000
        || !(1..=5).contains(&input.revision)
    {
        return Err(BillingError::OutOfRange);
    }
    if (input.batch && input.context > LONG_THRESHOLD) || (input.repeat && input.revision < 4) {
        return Err(BillingError::InvalidRequest);
    }
    let remaining = u.input - u.read;
    let normal = match input.write_mode.as_str() {
        "exclusive" => remaining
            .checked_sub(u.write)
            .ok_or(BillingError::OutOfRange)?,
        "additive" => remaining,
        _ => return Err(BillingError::InvalidRequest),
    };
    Ok(Request { input, normal })
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub synthetic: bool,
    pub inputs: Request,
    pub quote: Quote,
    pub sales: [Sale; 2],
    pub history: Vec<HistoryRow>,
    pub duplicates: u8,
    /// External supplier device time is unknown throughout this exercise.
    pub supplier_device_hours: (),
}

#[derive(Debug, Serialize)]
pub struct Quote {
    pub normal: u64,
    pub factor: u64,
    pub total: u64,
}

#[derive(Debug, Serialize)]
pub struct Sale {
    pub accepted: u8,
    pub delivered: u8,
    pub plan: &'static str,
    pub amount: u64,
}

#[derive(Debug, Serialize)]
pub struct HistoryRow {
    pub revision: u8,
    pub cost: u64,
    pub quoted: u64,
    pub accrued: u64,
    pub settled: Option<u64>,
    pub cash: Option<u64>,
    pub margin: Option<i64>,
    pub rental: u64,
    pub other: u64,
    pub supplier: u64,
    pub estimated: bool,
    pub refund: u64,
}

pub fn encode_report(report: &Report) -> Result<Vec<u8>, BillingError> {
    serde_json::to_vec(report).map_err(|_| BillingError::IoError)
}
