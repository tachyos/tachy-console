//! Strict, local-only C42 input and output. Production carries no editable assumptions.
//! Decimal quantities stay as strings all the way to the calculator.
use serde::{Deserialize, Serialize};

mod values;
pub use values::{Assumptions, BASIS_POINTS, Costs, MICRO, PowerInput, PriceInput, Rate};

pub const MAX_REQUEST_BYTES: usize = 8192;
pub const REQUEST_SCHEMA: &str = "tachy.token.cost.v1";
pub const REPORT_SCHEMA: &str = "tachy.token.cost.report.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostError {
    InvalidRequest,
    OutOfRange,
    TooLarge,
    IoError,
}

impl CostError {
    /// Stable diagnostics, with no request data or filesystem details.
    pub fn diagnostic(self) -> &'static str {
        match self {
            Self::InvalidRequest => r#"{"error":"invalid_request"}"#,
            Self::OutOfRange => r#"{"error":"out_of_range"}"#,
            Self::TooLarge => r#"{"error":"too_large"}"#,
            Self::IoError => r#"{"error":"io_error"}"#,
        }
    }
}

/// Only a checked request can be echoed. Normalized values stay out of the wire format.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Request {
    raw: WireRequest,
    #[serde(skip)]
    assumptions: Option<Assumptions>,
}

impl Request {
    pub fn demo(&self) -> Option<&Assumptions> {
        self.assumptions.as_ref()
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "environment", rename_all = "snake_case", deny_unknown_fields)]
enum WireRequest {
    Demo(Box<Demo>),
    Production { schema: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Demo {
    pub schema: String,
    #[serde(deserialize_with = "super::named_fields")]
    pub purchase: Purchase,
    pub qualified_tps: u64,
    pub input_ratio: String,
    pub hit_percent: String,
    #[serde(deserialize_with = "super::named_fields")]
    pub price: Price,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Purchase {
    Rental {
        rent: String,
        other: String,
    },
    Owned {
        purchase: String,
        residual_percent: String,
        years: u64,
        #[serde(deserialize_with = "super::named_fields")]
        energy: Energy,
        electricity: String,
        other: String,
    },
    Inclusive {
        hourly: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Energy {
    It { kw: String, pue: String },
    Facility { kwh: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Price {
    // Empty struct variants ensure an unexpected field is never silently ignored.
    A {},
    B {},
    #[serde(rename = "none")]
    None {},
    #[serde(rename = "custom")]
    Custom {
        normal: String,
        hit: String,
        output: String,
    },
}

pub fn decode_request(bytes: &[u8]) -> Result<Request, CostError> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(CostError::TooLarge);
    }
    // Decode the typed object first so duplicate keys fail before any JSON
    // map can coalesce them. Serde's buffered nested enum decoder accepts
    // numeric variant indices. Confirm the exact echoed JSON types as well.
    let raw: WireRequest = super::json_object(bytes).map_err(|_| CostError::InvalidRequest)?;
    let original: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| CostError::InvalidRequest)?;
    if serde_json::to_value(&raw).map_err(|_| CostError::InvalidRequest)? != original {
        return Err(CostError::InvalidRequest);
    }
    let assumptions = match &raw {
        WireRequest::Demo(input) if input.schema == REQUEST_SCHEMA => {
            Some(Assumptions::try_from(input.as_ref())?)
        }
        WireRequest::Production { schema } if schema == REQUEST_SCHEMA => None,
        _ => return Err(CostError::InvalidRequest),
    };
    Ok(Request { raw, assumptions })
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub environment: &'static str,
    pub synthetic: bool,
    pub execution_allowed: bool,
    pub resource_lease: bool,
    /// No actual settlement is observed in either C42 mode.
    pub settled: (),
    pub missing: Vec<&'static str>,
    pub inputs: Option<Request>,
    pub window_seconds: Option<u64>,
    pub nodes: Option<u8>,
    pub cards: Option<u8>,
    pub currency: Option<&'static str>,
    pub tax: Option<&'static str>,
    pub qualified: Option<u64>,
    pub cost: Option<String>,
    pub parts: Option<CostParts>,
    pub unit: Option<String>,
    pub unit_state: &'static str,
    pub selected: Option<&'static str>,
    pub quotes: Option<Quotes>,
    pub capacity_state: &'static str,
}

#[derive(Debug, Serialize)]
pub struct CostParts {
    pub rental: Option<String>,
    pub depreciation: Option<String>,
    pub power: Option<String>,
    pub other: Option<String>,
    pub inclusive: Option<String>,
    /// Rounded total minus the sum of displayed components.
    pub rounding: String,
}

#[derive(Debug, Serialize)]
pub struct Quotes {
    #[serde(rename = "A")]
    pub a: Quote,
    #[serde(rename = "B")]
    pub b: Quote,
    pub custom: Option<Quote>,
}

#[derive(Debug, Serialize)]
pub struct Quote {
    pub normal: String,
    pub hit: String,
    pub output: String,
    pub blended: String,
    pub quote: String,
    pub delta: String,
    pub breakeven: Option<u64>,
    pub breakeven_state: &'static str,
}

pub fn encode_report(report: &Report) -> Result<Vec<u8>, CostError> {
    serde_json::to_vec(report).map_err(|_| CostError::IoError)
}
