//! One host reference, an observed local attempt and two independent, read-only
//! comparisons. The latter have no path back to the attempt or the lab journal.
mod choice;
mod cost;
mod receive;
mod supply;
mod topology;

use crate::Checked;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tachy_infer_contracts::preparation::{
    Consumer, Reject,
    odd_sum::{self, Fault},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    token_prepare: Inputs,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Inputs {
    case: Case,
    storage: Storage,
    proof: Proof,
    decode_ms: u64,
    hourly_yuan: u64,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Case {
    Normal,
    Future,
    OmittedRequired,
    FallbackMissing,
    DuplicateMember,
    NoSlot,
    Gap,
    Private,
    Missing,
    OldGeneration,
    Unsynced,
    Revoked,
    Cancelled,
    Reader,
    SlotChanged,
    LateGrant,
    Misbound,
    Corrupt,
    WrongDomain,
    Materialize,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Storage {
    Staging,
    Shared,
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Proof {
    Fixed,
    Estimated,
    Filtered,
    NoCandidate,
    NoSupply,
    Prefill,
}

fn ensure(ok: bool) -> Checked<()> {
    if ok {
        Ok(())
    } else {
        Err("preparation_invariant")
    }
}

impl Request {
    pub fn run(self, raw: &Value) -> Checked<Value> {
        let p = self.token_prepare;
        // Also rejects positional structs and map-encoded unit variants.
        if *raw != json!(self) || p.decode_ms > 300 || p.hourly_yuan > 10_000 {
            return Err("input");
        }
        let plan = odd_sum::prepare(Fault::None).map_err(|_| "reference")?;
        let a = plan.analysis();
        ensure(
            a.ranks == 4 && a.bytes_per_rank == 120 && a.block_items == 10 && a.private_from == 30,
        )?;
        let attempt = if p.case == Case::Future {
            ensure(matches!(
                odd_sum::prepare(Fault::DropNext),
                Err(Reject::Required(60, Consumer::Next))
            ))?;
            stopped("dependency")
        } else {
            supply::attempt(p, &plan)?
        };
        let target_bytes = attempt["plan"]["bytes"]
            .as_u64()
            .map_or(a.bytes_per_rank as u64, |n| n / 4);
        let decision = choice::compare(p, a, target_bytes)?;
        Ok(json!({
            "schema":"tachy.token.prepare.v1", "source":"host-prepare",
            "synthetic":true, "execution_allowed":false, "resource_lease":false,
            "inputs":p, "stage":{"cell":"C1","group":"G1","run":"T001","epoch":1,
                "phase":1,"attempt":1,"registration":1,"tenant":"alpha","project":"alpha-one"},
            "analysis":a,"layouts":topology::compare()?,"attempt":attempt,
            "decision":decision,"windows":cost::windows(p.hourly_yuan)?
        }))
    }
}

fn stopped(reason: &str) -> Value {
    json!({"difference":reason,"plan":null,"receipt":null,"verified":null,"unique":0})
}
