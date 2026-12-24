//! C46 pure, deterministic projections. The editable quote and the two
//! historical sales are separate exercises with independent price inputs.
mod history;

use tachy_console_contracts::billing::{
    BillingError, LONG_THRESHOLD, Quote, REPORT_SCHEMA, Report, Request, Sale, decode_request,
    encode_report,
};

pub fn project_json(bytes: &[u8]) -> Result<Vec<u8>, BillingError> {
    encode_report(&project(decode_request(bytes)?)?)
}

fn quote(request: &Request) -> Quote {
    let input = request.input();
    let normal = request.normal_tokens();
    let u = &input.usage;
    let r = &input.rates;
    let factor = if input.batch {
        50
    } else if input.context > LONG_THRESHOLD {
        200
    } else {
        100
    };
    // Each product is bounded by 10^9 * 10^6. Even four products times
    // 200 fit in u64. Round once, after the whole-request multiplier.
    const DENOMINATOR: u64 = 1_000_000 * 100;
    let amount = normal * r.normal + u.read * r.hit + u.write * r.write + u.output * r.output;
    Quote {
        normal,
        factor,
        total: (amount * factor + DENOMINATOR / 2) / DENOMINATOR,
    }
}

fn sale(accepted: u8, boundary: u8) -> Sale {
    let (plan, normal, hit, output) = if accepted < boundary {
        ("A", 200, 4, 800)
    } else {
        ("B", 100, 2, 400)
    };
    // Fixed quantities in millions, with no write fee.
    Sale {
        accepted,
        delivered: accepted + 2,
        plan,
        amount: 2 * normal + 8 * hit + output,
    }
}

pub fn project(request: Request) -> Result<Report, BillingError> {
    let input = request.input();
    let sales = [29, 30].map(|minute| sale(minute, input.boundary));
    let (history, duplicates) = history::replay(
        sales[0].amount + sales[1].amount,
        input.commitment,
        input.revision,
        input.repeat,
    )?;
    Ok(Report {
        schema: REPORT_SCHEMA,
        synthetic: true,
        quote: quote(&request),
        inputs: request,
        sales,
        history,
        duplicates,
        supplier_device_hours: (),
    })
}
