//! C42 standalone accounting examples. All expectations are independent of the engine.
use serde_json::{Value, json};
use tachy_console_api::cost::project_json;

fn rental() -> Value {
    json!({
        "schema":"tachy.token.cost.v1", "environment":"demo",
        "purchase":{"kind":"rental","rent":"12","other":"16"},
        "qualified_tps":10000,"input_ratio":"10","hit_percent":"80","price":{"kind":"A"}
    })
}

fn owned() -> Value {
    json!({
        "kind":"owned","purchase":"3200000","residual_percent":"10","years":4,
        "energy":{"kind":"it","kw":"24","pue":"1.25"},"electricity":"0.8","other":"16"
    })
}

fn calculate(input: &Value) -> Value {
    let raw = serde_json::to_vec(input).unwrap();
    let result = project_json(&raw).unwrap();
    assert_eq!(project_json(&raw).unwrap(), result);
    let report: Value = serde_json::from_slice(&result).unwrap();
    assert_eq!(report["schema"], "tachy.token.cost.report.v1");
    assert_eq!(report["environment"], "demo");
    assert_eq!(report["synthetic"], true);
    assert_eq!(report["execution_allowed"], false);
    assert_eq!(report["resource_lease"], false);
    assert_eq!(report["inputs"], *input);
    assert_eq!(report.get("settled"), Some(&Value::Null));
    assert_eq!(report["capacity_state"], "unmeasured");
    report
}

#[test]
fn identical_hour_and_qualified_output_across_price_changes() {
    let mut input = rental();
    let first = calculate(&input);
    assert_eq!(first["window_seconds"], 3600);
    assert_eq!(first["nodes"], 4);
    assert_eq!(first["cards"], 32);
    assert_eq!(first["currency"], "CNY");
    assert_eq!(first["tax"], "pre_tax");
    assert_eq!(first["qualified"], 36_000_000);
    assert_eq!(first["cost"], "400.00");
    assert_eq!(
        first["parts"],
        json!({"rental":"384.00","depreciation":null,"power":null,
        "other":"16.00","inclusive":null,"rounding":"0.00"})
    );
    assert_eq!(first["unit"], "11.11");
    assert_eq!(first["unit_state"], "available");
    assert_eq!(first["selected"], "A");
    assert_eq!(first["missing"], json!(["settlement"]));
    assert_eq!(
        first["quotes"],
        json!({
            "A":{"normal":"2","hit":"0.04","output":"8","blended":"12.32","quote":"443.52",
                 "delta":"43.52","breakeven":9019,"breakeven_state":"finite"},
            "B":{"normal":"1","hit":"0.02","output":"4","blended":"6.16","quote":"221.76",
                 "delta":"-178.24","breakeven":18038,"breakeven_state":"finite"},
            "custom":null
        })
    );
    input["price"]["kind"] = json!("B");
    let second = calculate(&input);
    assert_eq!(second["selected"], "B");
    for field in ["qualified", "cost", "unit", "parts", "quotes"] {
        assert_eq!(first[field], second[field]);
    }
    input["price"] = json!({"kind":"none"});
    let no_price = calculate(&input);
    assert_eq!(no_price["selected"], Value::Null);
    assert_eq!(no_price["quotes"], Value::Null);
    assert_eq!(no_price["missing"], json!(["price", "settlement"]));
    assert_eq!(no_price["unit"], first["unit"]);
    input["hit_percent"] = json!("0.00");
    input["price"] = json!({"kind":"A"});
    assert_eq!(calculate(&input)["quotes"]["A"]["blended"], "28.00");
}

#[test]
fn straight_line_cost_and_exclusive_metering() {
    let mut input = rental();
    input["purchase"] = owned();
    let it = calculate(&input);
    assert_eq!(it["cost"], "122.19");
    assert_eq!(
        it["parts"],
        json!({"rental":null,"depreciation":"82.19","power":"24.00",
        "other":"16.00","inclusive":null,"rounding":"0.00"})
    );
    input["purchase"]["energy"] = json!({"kind":"facility","kwh":"30"});
    let facility = calculate(&input);
    for key in ["cost", "parts", "unit", "quotes"] {
        assert_eq!(it[key], facility[key]);
    }
    input["purchase"] = json!({"kind":"inclusive","hourly":"400"});
    let inclusive = calculate(&input);
    assert_eq!(inclusive["cost"], "400.00");
    assert_eq!(
        inclusive["parts"],
        json!({"rental":null,"depreciation":null,"power":null,
        "other":null,"inclusive":"400.00","rounding":"0.00"})
    );
}

#[test]
fn no_output_still_pays_fixed_costs_and_keeps_hypothetical_rates() {
    let mut input = rental();
    input["qualified_tps"] = json!(0);
    let result = calculate(&input);
    assert_eq!(result["qualified"], 0);
    assert_eq!(result["cost"], "400.00");
    assert_eq!(result.get("unit"), Some(&Value::Null));
    assert_eq!(result["unit_state"], "no_output");
    let price = &result["quotes"]["A"];
    assert_eq!(price["quote"], "0.00");
    assert_eq!(price["delta"], "-400.00");
    assert_eq!(price["breakeven"], 9019);
}

#[test]
fn zero_fixed_cost_and_zero_contribution_have_distinct_explanations() {
    let mut input = rental();
    input["price"] = json!({"kind":"custom","normal":"0","hit":"0","output":"0.00"});
    let report = calculate(&input);
    assert_eq!(report["selected"], "custom");
    let zero = &report["quotes"]["custom"];
    assert_eq!(zero["breakeven_state"], "no_contribution");
    assert_eq!(zero.get("breakeven"), Some(&Value::Null));
    assert_eq!(zero["delta"], "-400.00");
    input["purchase"] = json!({"kind":"inclusive","hourly":"0.00"});
    let free = calculate(&input);
    assert_eq!(free["unit"], "0.00");
    for (key, state) in [("custom", "balanced"), ("A", "no_fixed_cost")] {
        assert_eq!(free["quotes"][key]["breakeven"], 0);
        assert_eq!(free["quotes"][key]["breakeven_state"], state);
    }
}

#[test]
fn subcent_input_preserves_rounding_residual_and_never_prices_from_display_values() {
    let mut input = rental();
    input["purchase"] = json!({"kind":"rental","rent":"0.0002","other":"0.005"});
    input["price"] = json!({"kind":"custom","normal":"0","hit":"0","output":"0.0005"});
    let result = calculate(&input);
    // 32*0.0002+0.005 = 0.0114. At 36 M output quoted 0.018, margin 0.0066.
    assert_eq!(result["parts"]["rental"], "0.01");
    assert_eq!(result["parts"]["other"], "0.01");
    assert_eq!(result["parts"]["rounding"], "-0.01");
    assert_eq!(result["cost"], "0.01");
    let p = &result["quotes"]["custom"];
    assert_eq!(p["blended"], "0.00");
    assert_eq!(p["quote"], "0.02");
    assert_eq!(p["delta"], "0.01");
    assert_eq!(p["breakeven"], 6334);
    input["purchase"] = json!({"kind":"inclusive","hourly":"0.018"});
    assert_eq!(calculate(&input)["quotes"]["custom"]["breakeven"], 10000);
    input["purchase"] = json!({"kind":"inclusive","hourly":"0.023"});
    assert_eq!(calculate(&input)["quotes"]["custom"]["delta"], "-0.01");
    input["purchase"]["hourly"] = json!("0.018001");
    assert_eq!(calculate(&input)["quotes"]["custom"]["delta"], "0.00");
    assert_eq!(calculate(&input)["quotes"]["custom"]["breakeven"], 10001);
}

#[test]
fn maximum_accepted_inputs_fit_the_exact_intermediate_products() {
    let mut input = rental();
    input["purchase"] = json!({
        "kind":"owned","purchase":"1000000000000.000000","residual_percent":"0.00",
        "years":100,"electricity":"100","other":"1000000",
        "energy":{"kind":"it","kw":"100000","pue":"10"}
    });
    input["qualified_tps"] = json!(10_000_000);
    input["input_ratio"] = json!("1000");
    input["hit_percent"] = json!("100.00");
    input["price"] = json!({"kind":"custom","normal":"0","hit":"10000","output":"10000"});
    let result = calculate(&input);
    // 10^12/876000 + 10^8 + 10^6 = 22369000000/219 CNY.
    assert_eq!(result["qualified"], 36_000_000_000_u64);
    assert_eq!(result["cost"], "102141552.51");
    assert_eq!(result["unit"], "2837.27");
    assert_eq!(result["parts"]["depreciation"], "1141552.51");
    assert_eq!(result["parts"]["power"], "100000000.00");
    let price = &result["quotes"]["custom"];
    assert_eq!(price["quote"], "360360000000.00");
    assert_eq!(price["delta"], "360257858447.49");
    assert_eq!(price["breakeven"], 2835);
    input["purchase"]["residual_percent"] = json!("100");
    assert_eq!(calculate(&input)["parts"]["depreciation"], "0.00");
}

#[test]
fn production_has_no_demo_fallback_or_actual_amounts() {
    let raw = br#"{"schema":"tachy.token.cost.v1","environment":"production"}"#;
    let report: Value = serde_json::from_slice(&project_json(raw).unwrap()).unwrap();
    assert_eq!(
        report,
        json!({
          "schema":"tachy.token.cost.report.v1","environment":"production","synthetic":false,
          "execution_allowed":false,"resource_lease":false,"settled":null,
          "missing":["cost_profile","qualified_usage","price","settlement"],
          "inputs":null,"window_seconds":null,"nodes":null,"cards":null,"currency":null,
          "tax":null,"qualified":null,"cost":null,"parts":null,"unit":null,
          "unit_state":"missing","selected":null,"quotes":null,"capacity_state":"unmeasured"
        })
    );
}
