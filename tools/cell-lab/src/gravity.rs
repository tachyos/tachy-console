use crate::{
    Checked,
    scenario::{Context, Replica, manifest, simulated},
};
use loom_core::{deployment::CellGroups, preparation::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tachy_exec::binding::host_load::stage::Egress;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    token_gravity: Inputs,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    slot_ms: u64,
    local_ms: u64,
    rate_kib_ms: u64,
    busy_kib: u64,
    resident_ranks: usize,
    fresh: bool,
}

impl Request {
    pub fn run(self) -> Checked<Value> {
        let p = self.token_gravity;
        if p.slot_ms > 600
            || p.local_ms > 600
            || !(1..=64).contains(&p.rate_kib_ms)
            || p.busy_kib > 32
            || p.resident_ranks > 4
        {
            return Err("input");
        }
        let ctx = Context::new()?;
        let a = manifest(1);
        let b = manifest(2);
        let inventory = [&a.members[..], &b.members[..]].concat();
        let mut g = CellGroups::new(1, 1, &inventory).map_err(|_| "inventory")?;
        let lease = simulated(&mut g, a)?;
        let other = Replica::new(simulated(&mut g, b)?, 4);
        let cold = Replica::new(lease.clone(), 0);
        let warm = Replica::new(lease, p.resident_ranks);
        let link = Egress::with_protection("uplink", 80 * 1024, p.busy_kib * 1024, 16 * 1024)
            .map_err(|_| "uplink")?;
        let rate = p.rate_kib_ms * 1024;
        let headroom = link.prefetch_headroom();
        let y = other.target(&ctx, p.local_ms, rate, headroom, p.fresh);
        let mut rows = Vec::new();
        for (id, policy, source) in [
            ("A", Policy::Queue, &cold),
            ("B", Policy::Earliest, &cold),
            ("C", Policy::Overlap, &cold),
            ("D", Policy::Overlap, &warm),
            ("E", Policy::EarliestWithOverlap, &warm),
            ("F", Policy::Adaptive, &warm),
        ] {
            let x = source.target(&ctx, p.slot_ms, rate, headroom, p.fresh);
            let plan = ctx
                .scheduler
                .plan_data(&mut g, ctx.request(), &[x, y], policy, 0)
                .map_err(|_| "planning")?;
            let f = plan.forecast();
            rows.push(json!({
                "policy":id,"group":plan.target(),"slot_ms":f.slot_ms,"visible_ms":f.visible_ms,
                "start_ms":f.start_ms,"extra_ms":f.extra_ms,"copy_kib":f.copy_bytes.map(|v|v/1024),
                "preload":f.preload,"reason":f.reason,"evaluated":f.evaluated
            }));
        }
        Ok(
            json!({"schema":"tachy.token.gravity.v1","synthetic":true,"source":"projection",
            "execution_allowed":false,"resource_lease":false,"inputs":p,"rows":rows}),
        )
    }
}
