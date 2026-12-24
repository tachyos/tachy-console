//! C42 one-hour demo projections. Prices cannot grant a lease or alter resources.
mod hour;
mod pricing;

use hour::{CARDS, Hour, NODES, SCALE, SECONDS, money};
use tachy_console_contracts::cost::{
    CostError, REPORT_SCHEMA, Report, Request, decode_request, encode_report,
};

/// Sole JSON entry for the offline, bounded calculator.
pub fn project_json(bytes: &[u8]) -> Result<Vec<u8>, CostError> {
    encode_report(&project(decode_request(bytes)?)?)
}

fn production() -> Report {
    Report {
        schema: REPORT_SCHEMA,
        environment: "production",
        synthetic: false,
        execution_allowed: false,
        resource_lease: false,
        settled: (),
        missing: vec!["cost_profile", "qualified_usage", "price", "settlement"],
        inputs: None,
        window_seconds: None,
        nodes: None,
        cards: None,
        currency: None,
        tax: None,
        qualified: None,
        cost: None,
        parts: None,
        unit: None,
        unit_state: "missing",
        selected: None,
        quotes: None,
        capacity_state: "unmeasured",
    }
}

fn project(request: Request) -> Result<Report, CostError> {
    let Some(input) = request.demo() else {
        return Ok(production());
    };
    let hour = Hour::new(&input.costs)?;
    let unit = pricing::unit_price(&hour, input.qualified_tps)?;
    let (selected, quotes) = pricing::compare(input, &hour)?.unzip();
    let missing = if selected.is_some() {
        vec!["settlement"]
    } else {
        vec!["price", "settlement"]
    };
    Ok(Report {
        schema: REPORT_SCHEMA,
        environment: "demo",
        synthetic: true,
        execution_allowed: false,
        resource_lease: false,
        settled: (),
        missing,
        window_seconds: Some(SECONDS),
        nodes: Some(NODES),
        cards: Some(CARDS),
        currency: Some("CNY"),
        tax: Some("pre_tax"),
        qualified: Some(input.qualified_tps * SECONDS),
        cost: Some(money(hour.atoms, SCALE * hour.hours)),
        parts: Some(hour.parts),
        unit_state: if unit.is_some() {
            "available"
        } else {
            "no_output"
        },
        unit,
        selected,
        quotes,
        capacity_state: "unmeasured",
        inputs: Some(request),
    })
}
