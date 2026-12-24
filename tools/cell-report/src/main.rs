//! Private, one-shot projection. No listeners, provider calls or demo imports.
mod access;
mod input;
mod layouts;
mod members;
mod receipts;
mod routing;
mod sessions;
mod trace;

use input::{Input, Inputs};
use serde_json::{Value, json};
use std::io::{self, Read};
use warp_core::provider::budget::channels;

impl Inputs {
    fn report(&self) -> Value {
        let nodes: Vec<_> = self
            .plan
            .nodes
            .iter()
            .enumerate()
            .map(|(index, n)| self.node_report(index, n))
            .collect();
        let (diagnoses, instances): (Vec<_>, Vec<_>) = self
            .plan
            .instances
            .iter()
            .map(|i| self.diagnose(i, &nodes))
            .unzip();
        let trace = self.trace_report(&diagnoses);
        let models: Vec<_> = self
            .plan
            .models
            .iter()
            .map(|m| {
                let model = m.model();
                json!({"model":m.id,"precision":m.precision,"layers":model.map(|v|v.layers()),
                "outline":model.and_then(|v|v.proposal(8,1).ok())})
            })
            .collect();
        let members = self.plan.nodes.len();
        let shape = members == 6
            && self
                .plan
                .nodes
                .iter()
                .filter(|n| n.role == "nodev" && n.gpu_count == 8)
                .count()
                == 4
            && self.plan.nodes.iter().filter(|n| n.role == "kvbox").count() == 2;
        let scenarios = shape.then(|| {
            [(1, 1), (2, 1), (1, 3), (1, 4), (4, 1)].map(|(amount, pp)| {
                let workers = 8 * amount * pp;
                let per_member = workers + amount;
                json!({"instances":amount,"tp":8,"pp":pp,"workers":workers,
                "per_member":per_member,"sessions":per_member*members})
            })
        });
        json!({"schema":"tachy.console.cell.v1","state":"available","now_ms":self.clock.now,
            "expires_ms":self.clock.next.get(),"ring":self.ring,
            "rejected":self.rejected,"nodes":nodes,"instances":instances,"models":models,
            "traces":trace,"scenarios":scenarios,"channels":channels(members as u16,63),
            "execution_allowed":false,"external_reuse":false})
    }
}

fn read() -> Option<Value> {
    const LIMIT: usize = 8 * 1024 * 1024;
    let mut data = Vec::new();
    io::stdin()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > LIMIT {
        return None;
    }
    let input: Input = serde_json::from_slice(&data).ok()?;
    let p = &input.plan;
    if !(1..=64).contains(&p.nodes.len())
        || p.instances.len() > 32
        || p.instances
            .iter()
            .map(|i| i.placements().count())
            .sum::<usize>()
            > 128
        || p.instances
            .iter()
            .any(|i| i.placements().count() > 32 || !p.models.iter().any(|m| m.id == i.model))
    {
        return None;
    }
    Some(Inputs::read(input).report())
}
fn main() {
    if let Some(report) = read() {
        println!("{report}");
    } else {
        std::process::exit(2);
    }
}
