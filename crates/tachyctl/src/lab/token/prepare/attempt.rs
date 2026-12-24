//! In the original plan only complete blocks before the first gap or
//! private write may cross all four targets. Check both paths independently
//! of what the later receiver actually consumed.
use super::{Scenario, Value, json};

fn plan(s: &Scenario<'_>) -> (u64, Value) {
    let mut prefix = 30;
    let bounds = [1, 2, 3, 4].map(|rank| {
        let matched = if rank == 4 && s.case == "gap" {
            10u64
        } else {
            30
        };
        let private = if rank == 4 && s.case == "private" {
            15
        } else {
            30
        };
        let safe = matched.min(private) / 10 * 10;
        prefix = prefix.min(safe);
        json!({"matched":matched,"private_from":private,"safe":safe})
    });
    (
        prefix,
        json!({"bounds":bounds,"prefix":prefix,"local":80-prefix,"bytes":prefix*4*4,
        "fallback_local":80,"fallback_bytes":0}),
    )
}

fn verified(reused: u64) -> Value {
    // The sum of the first n odd numbers is n². Every retained item is
    // also checked, even if it does not affect this step's output.
    let odd = |a: u32, b| (a..b).map(|i| i * 2 + 1).collect::<Vec<_>>();
    let values = json!({"model":"host-odd-sum-v1","output":60*60,
        "next":odd(60,68),"audit":odd(68,72),"effect":odd(72,76),"recovery":odd(76,80)});
    json!({"actual":values,"reference":values,"work":{
        "executed":80-reused,"original":100,"omitted":20,"reused":reused,
        "overlap_executed":100-(20+30-10)}})
}

fn receipt(s: &Scenario<'_>, bytes: u64, delivered: bool) -> Value {
    let offset = if s.shared { 80u64 } else { 0 };
    let end = offset + 100;
    // The corrupt case is detected by the reader. All other failed attempts
    // stop before opening readers. A shared slot is held through cleanup.
    let read = delivered || s.case == "corrupt";
    let claim = if s.shared {
        Some(80)
    } else {
        read.then_some(end)
    };
    let mut received = 0;
    let rows = [(1, 30), (2, 40), (3, 60), (4, 100)].map(|(member, delay)| {
        let last = member == 4;
        let at = offset + delay;
        let written = !last || !matches!(s.case, "missing" | "old_generation");
        let synced = written && !(last && s.case == "unsynced");
        let visible = synced && (s.case != "cancelled" || at <= 90);
        let stop = match s.case {
            "cancelled" => 90,
            "revoked" => end,
            "slot_changed" | "late_grant" if last => end,
            _ if !synced => end + 8,
            _ => end + 10,
        };
        let materialize = s.case == "materialize";
        let extra = bytes * (u64::from(!s.shared) + u64::from(materialize));
        let arrived = bytes * u64::from(written);
        received += arrived;
        json!({"member":member,"bytes":arrived,"extra_bytes":extra,"open_ms":offset,
          "sent_ms":at-8,"written_ms":written.then_some(at-4),
          "materialized_ms":materialize.then_some(at-2),"sync_ms":synced.then_some(at),
          "visible_ms":visible.then_some(at),"read_ms":read.then_some(end),
          "stop_ms":stop,"release_ms":end+if last && s.case=="reader" {40} else {10}})
    });
    json!({"slot_ms":80,"start_ms":delivered.then_some(end),"extra_ms":delivered.then_some(end-80),
        "claim_ms":claim,"other_held":true,"received_bytes":received,
        "unused_bytes":if delivered{0}else{received},
        "released_ms":end+if s.case=="reader"{40}else{10},"rows":rows})
}

pub(super) fn replay(s: &Scenario<'_>) -> Value {
    let has_plan = !matches!(s.difference, "dependency" | "domain" | "plan");
    let has_receipt = has_plan && !matches!(s.difference, "activation" | "target" | "receiver");
    let delivered = matches!(s.difference, "none" | "prefix" | "release");
    let (prefix, plan) = plan(s);
    json!({"difference":s.difference,"plan":has_plan.then_some(plan),
        "receipt":has_receipt.then(||receipt(s,prefix*4,delivered)),
        "verified":delivered.then(||verified(prefix)),"unique":u8::from(delivered)})
}
