//! C46 independent fixtures. Amounts are integer fen, rates are fen per million.
use serde_json::{Value, json};
use tachy_console_api::billing::project_json;

fn demo() -> Value {
    json!({
        "schema":"tachy.token.billing.v1",
        "usage":{"input":10_000_000,"read":8_000_000,"write":1_000_000,"output":1_000_000},
        "rates":{"normal":200,"hit":4,"write":400,"output":800},
        "write_mode":"exclusive","context":32768,"batch":false,
        "boundary":30,"commitment":0,"revision":1,"repeat":false
    })
}

fn report(input: &Value) -> Value {
    let raw = serde_json::to_vec(input).unwrap();
    let bytes = project_json(&raw).unwrap();
    assert_eq!(project_json(&raw).unwrap(), bytes);
    let view: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(view["inputs"], *input);
    view
}

#[test]
fn initial_report_contains_no_later_adjustments_or_device_hours() {
    let input = demo();
    assert_eq!(
        report(&input),
        json!({
            "schema":"tachy.token.billing.report.v1", "synthetic":true, "inputs":input,
            "quote":{"normal":1_000_000,"factor":100,"total":1432},
            "sales":[
                {"accepted":29,"delivered":31,"plan":"A","amount":1232},
                {"accepted":30,"delivered":32,"plan":"B","amount":616}
            ],
            "history":[{
                "revision":1, "cost":42500,"quoted":1848,"accrued":1848,
                "settled":null, "cash":null, "margin":null,
                "rental":38400,"other":1600,"supplier":2500,"estimated":true,"refund":0
            }],
            "duplicates":0,"supplier_device_hours":null
        })
    );
}

#[test]
fn quote_rates_and_context_cannot_reprice_the_sales_history() {
    let mut input = demo();
    input["revision"] = json!(5);
    let original = report(&input);
    for (field, value, normal, factor, total) in [
        ("write_mode", json!("additive"), 2_000_000, 100, 1632),
        ("context", json!(32769), 1_000_000, 200, 2864),
        ("batch", json!(true), 1_000_000, 50, 716),
        (
            "rates",
            json!({"normal":100,"hit":2,"write":400,"output":400}),
            1_000_000,
            100,
            916,
        ),
    ] {
        let mut changed = input.clone();
        changed[field] = value;
        let view = report(&changed);
        assert_eq!(
            view["quote"],
            json!({"normal":normal,"factor":factor,"total":total})
        );
        assert_eq!(view["sales"], original["sales"]);
        assert_eq!(view["history"], original["history"]);
    }
}

#[test]
fn round_the_whole_request_once_after_aggregation_and_batch_discount() {
    let mut v = demo();
    for (amount, expected) in [(10_002_499, 1432), (10_002_500, 1433), (10_002_501, 1433)] {
        v["usage"]["input"] = json!(amount);
        assert_eq!(report(&v)["quote"]["total"], expected);
    }
    for (input, read, batch, expected) in [
        (0, 0, false, 0),
        (2500, 0, false, 1),
        (2500, 0, true, 0),
        (5000, 0, true, 1),
        // Two half-fen items add up to one fen.
        (127_500, 125_000, false, 1),
    ] {
        v["usage"] = json!({"input":input,"read":read,"write":0,"output":0});
        v["batch"] = json!(batch);
        assert_eq!(report(&v)["quote"]["total"], expected);
    }
}

#[test]
fn all_maximum_quantities_can_exceed_a_32_bit_total() {
    let mut v = demo();
    for n in v["usage"].as_object_mut().unwrap().values_mut() {
        *n = json!(1_000_000_000);
    }
    for n in v["rates"].as_object_mut().unwrap().values_mut() {
        *n = json!(1_000_000);
    }
    v["write_mode"] = json!("additive");
    v["context"] = json!(1_000_000);
    assert_eq!(
        report(&v)["quote"],
        json!({"normal":0,"factor":200,"total":6_000_000_000_u64})
    );
}

#[test]
fn settlement_rows_are_immutable_prefixes_with_one_refund_and_one_receipt() {
    let mut input = demo();
    input["revision"] = json!(5);
    let full = report(&input);
    let history = full["history"].as_array().unwrap();
    let columns = [
        "revision", "cost", "quoted", "accrued", "settled", "cash", "margin",
    ];
    let table: Vec<_> = history.iter().map(|r| columns.map(|col| &r[col])).collect();
    assert_eq!(
        json!(table),
        json!([
            [1, 42500, 1848, 1848, null, null, null],
            [2, 42000, 1848, 1848, null, null, null],
            [3, 42000, 1848, 1848, 1848, null, -40152],
            [4, 42000, 1848, 1848, 1648, null, -40352],
            [5, 42000, 1848, 1848, 1648, 1648, -40352]
        ])
    );
    for revision in 1..=5 {
        input["revision"] = json!(revision);
        input["repeat"] = json!(false);
        let view = report(&input);
        assert_eq!(view["history"], json!(&history[..revision]));
        assert_eq!(view["duplicates"], 0);
        let row = &history[revision - 1];
        assert_eq!(row["estimated"], revision == 1);
        assert_eq!(row["supplier"], if revision == 1 { 2500 } else { 2000 });
        assert_eq!(row["refund"], if revision >= 4 { 200 } else { 0 });
        if revision >= 4 {
            input["repeat"] = json!(true);
            let replay = report(&input);
            assert_eq!(replay["history"], view["history"]);
            assert_eq!(replay["duplicates"], 1);
        }
    }
}

#[test]
fn acceptance_minute_selects_the_plan_then_commitment_precedes_refund() {
    let mut v = demo();
    v["revision"] = json!(5);
    v["commitment"] = json!(2000);
    for (boundary, plans, quoted, accrued, net) in [
        (1, ["B", "B"], 1232, 2000, 1800),
        (29, ["B", "B"], 1232, 2000, 1800),
        (30, ["A", "B"], 1848, 2000, 1800),
        (31, ["A", "A"], 2464, 2464, 2264),
        (59, ["A", "A"], 2464, 2464, 2264),
    ] {
        v["boundary"] = json!(boundary);
        let view = report(&v);
        assert_eq!(view["sales"][0]["plan"], plans[0]);
        assert_eq!(view["sales"][1]["plan"], plans[1]);
        let row = &view["history"][4];
        assert_eq!(row["quoted"], quoted);
        assert_eq!(row["accrued"], accrued);
        assert_eq!(row["settled"], net);
        assert_eq!(row["cash"], net);
        assert_eq!(row["margin"], net - 42000);
    }
}
