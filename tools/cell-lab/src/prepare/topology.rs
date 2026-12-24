//! Eight logical, single-device placements. No mapping to a hardware count
//! outside this fixture, and no inference of throughput from compatible pairs.
use super::*;
use crate::scenario::manifest;
use loom_core::deployment::CellGroups;
use warp_core::member::{Lease, Manifest};

pub(super) fn instance(id: u64) -> Manifest {
    let mut m = manifest(id);
    for p in &mut m.members {
        p.devices = 1;
    }
    m
}

pub(super) fn groups(plans: &[Manifest]) -> Checked<CellGroups> {
    let inventory = plans
        .iter()
        .flat_map(|m| m.members.iter().copied())
        .collect::<Vec<_>>();
    CellGroups::new(1, 1, &inventory).map_err(|_| "inventory")
}

pub(super) fn activate(
    g: &mut CellGroups,
    m: Manifest,
    lost: Option<u16>,
    duplicate: bool,
) -> Checked<Lease> {
    let l = g.reserve(m, 0).map_err(|_| "reserve")?;
    let members = &l.manifest().members;
    for &place in members {
        g.prepare(&l, place, 0).map_err(|_| "prepare")?;
    }
    g.commit(&l, 0).map_err(|_| "commit")?;
    for &place in members {
        if Some(place.node) != lost {
            g.activate(&l, place, 0).map_err(|_| "activate")?;
        }
    }
    if duplicate {
        g.activate(&l, members[2], 0).map_err(|_| "duplicate")?;
    }
    Ok(l)
}

fn snapshot(layout: &str, lost: Option<u16>) -> Checked<Value> {
    let mut plans = vec![instance(1)];
    if layout == "internal" {
        plans[0].members.extend(instance(2).members);
    } else {
        plans.push(instance(2));
    }
    let mut g = groups(&plans)?;
    let mut ready = 0;
    let mut rows = Vec::new();
    for plan in plans {
        let l = activate(&mut g, plan, lost, false)?;
        let status = g.status(&l, 0).map_err(|_| "status")?;
        ready += usize::from(status.ready);
        let m = l.manifest();
        let nodes = m.members.iter().map(|n| n.node).collect::<Vec<_>>();
        rows.push(json!({"group":format!("G{}",m.group),"members":nodes,
          "active":status.active_members,"ready":status.ready}));
    }
    let paths = if layout == "split" {
        usize::from(ready == 2)
    } else {
        ready
    };
    Ok(json!({"instances":rows,"ready":ready,"paths":paths}))
}

pub(super) fn compare() -> Checked<Value> {
    let mut layouts = Vec::new();
    for l in ["full", "internal", "split"] {
        layouts.push(json!({"layout":l,"healthy":snapshot(l,None)?,"lost":snapshot(l,Some(8))?}));
    }
    Ok(json!(layouts))
}
