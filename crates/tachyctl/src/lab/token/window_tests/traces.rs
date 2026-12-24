//! The sequence of decisions and the group at each step are independent
//! inputs here. Only their bookkeeping is expanded into named evidence.
use super::*;

const YES: &str = "admitted";
const CANCEL: &str = "cancelled";
const SPACE: &str = "space";
const RATE: &str = "rate";
const BUDGET: &str = "budget";

fn verify_trace(
    edits: Value,
    outcomes: [&str; 8],
    groups: [u8; 8],
    lifetime: u64,
    expected: [u64; 9],
    fit: bool,
) {
    let mut cfg = config();
    for (key, value) in edits.as_object().unwrap() {
        cfg[key] = value.clone();
    }
    let gap = cfg["gap_ms"].as_u64().unwrap();
    let rate = cfg["link_kib_ms"].as_u64().unwrap() - cfg["protect_kib_ms"].as_u64().unwrap();
    let mut remaining = cfg["root_kib"].as_u64().unwrap();
    let mut credit = if rate == 0 { 0 } else { 48 };
    let mut rows = Vec::new();
    let mut exits = Vec::new();
    for (i, outcome) in outcomes.into_iter().enumerate() {
        let at = i as u64 * gap;
        let pending = exits.iter().filter(|&&release| release > at).count() as u64;
        let room = 144 - cfg["held_kib"].as_u64().unwrap() - pending * 48;
        let release = matches!(outcome, YES | CANCEL).then_some(at + lifetime);
        rows.push(json!({
            "phase":i+1,"at_ms":at,"group":format!("G{}",groups[i]),"room_kib":room,
            "credit_kib":credit,"budget_kib":remaining,"outcome":outcome,"release_ms":release
        }));
        if let Some(deadline) = release {
            exits.push(deadline);
            credit = 0;
            remaining -= 48;
        }
        credit = (credit + gap * rate).min(48);
    }
    let [
        grants,
        cancelled,
        deferred,
        charged,
        peak,
        held,
        end,
        required,
        available,
    ] = expected;
    let totals = json!({
        "grants":grants,"cancelled":cancelled,"deferred":deferred,"charged_kib":charged,
        "peak_held_kib":peak,"final_held_kib":held,"end_ms":end,"required_kib_s":required,
        "available_kib_s":available,"rate_fit":fit
    });
    let q = query(&cfg);
    let mut packet = packet(&cfg, json!(rows), totals);
    assert!(q.check(&packet), "{edits}");
    for (key, value) in packet["result"]["totals"].clone().as_object().unwrap() {
        packet["result"]["totals"][key] = match value.as_u64() {
            Some(n) => json!(n + 1),
            None => json!(!fit),
        };
        assert!(!q.check(&packet), "{edits} {key}");
        packet["result"]["totals"][key] = value.clone();
    }
}

#[test]
fn frozen_edits_cover_rate_fit_inflight_capacity_and_cancellation() {
    let alternating = [YES, RATE, YES, RATE, YES, RATE, YES, RATE];
    verify_trace(
        json!({}),
        alternating,
        [1, 1, 1, 2, 1, 2, 1, 2],
        100,
        [4, 0, 4, 192, 96, 0, 292, 1500, 1000],
        false,
    );
    verify_trace(
        json!({"gap_ms":48}),
        [YES; 8],
        [1, 1, 2, 1, 1, 2, 1, 1],
        100,
        [8, 0, 0, 384, 144, 0, 436, 1000, 1000],
        true,
    );
    verify_trace(
        json!({"gap_ms":47}),
        alternating,
        [1; 8],
        100,
        [4, 0, 4, 192, 96, 0, 382, 1022, 1000],
        false,
    );
    verify_trace(
        json!({"gap_ms":24,"link_kib_ms":3}),
        [YES, YES, YES, SPACE, YES, YES, YES, SPACE],
        [1, 1, 2, 2, 1, 1, 2, 2],
        76,
        [6, 0, 2, 288, 144, 0, 220, 2000, 2000],
        true,
    );
    // Equal-time exits come before new arrivals, including cancelled transfers.
    verify_trace(
        json!({"gap_ms":100,"held_kib":96,"cancel_first":true}),
        [CANCEL, YES, YES, YES, YES, YES, YES, YES],
        [1; 8],
        100,
        [8, 1, 0, 384, 144, 96, 800, 480, 1000],
        true,
    );
    verify_trace(
        json!({"gap_ms":100,"held_kib":97}),
        [SPACE; 8],
        [1; 8],
        100,
        [0, 0, 8, 0, 97, 97, 700, 480, 1000],
        true,
    );
    verify_trace(
        json!({"gap_ms":100,"root_kib":95,"cancel_first":true}),
        [
            CANCEL, BUDGET, BUDGET, BUDGET, BUDGET, BUDGET, BUDGET, BUDGET,
        ],
        [1; 8],
        100,
        [1, 1, 7, 48, 48, 0, 700, 480, 1000],
        true,
    );
    verify_trace(
        json!({"fresh":false}),
        ["stale"; 8],
        [1; 8],
        0,
        [0, 0, 8, 0, 0, 0, 224, 1500, 1000],
        false,
    );
    verify_trace(
        json!({"link_kib_ms":1}),
        [RATE; 8],
        [1; 8],
        0,
        [0, 0, 8, 0, 0, 0, 224, 1500, 0],
        false,
    );
    verify_trace(
        json!({"cancel_first":true}),
        [CANCEL, RATE, YES, RATE, YES, RATE, YES, RATE],
        [1, 1, 1, 2, 1, 2, 1, 2],
        100,
        [4, 1, 4, 192, 96, 0, 292, 1500, 1000],
        false,
    );
}

#[test]
fn ceiling_and_first_failing_condition_are_part_of_the_contract() {
    verify_trace(
        json!({"gap_ms":7,"link_kib_ms":8}),
        [YES, YES, YES, SPACE, SPACE, SPACE, SPACE, SPACE],
        [1, 1, 2, 2, 2, 2, 2, 2],
        59,
        [3, 0, 5, 144, 144, 0, 73, 6858, 7000],
        true,
    );
    for (fresh, root, held, reason) in [
        (false, 0, 144, "stale"),
        (true, 47, 144, BUDGET),
        (true, 48, 144, SPACE),
        (true, 48, 96, RATE),
    ] {
        verify_trace(
            json!({"fresh":fresh,"root_kib":root,"held_kib":held,
            "cancel_first":true,"protect_kib_ms":2}),
            [reason; 8],
            [1; 8],
            0,
            [0, 0, 8, 0, held, held, 224, 1500, 0],
            false,
        );
    }
}
