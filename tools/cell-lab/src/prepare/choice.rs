//! Project one unbound snapshot with the same scope and model identifiers.
//! These are two alternative G1/G2 forecasts, never outcomes of the bound copy.
use super::*;
use crate::scenario::{ALPHA, Context, Replica, SCOPE, simulated};
use loom_core::{
    deployment::Reject,
    preparation::{DecodeMode, DecodeProbe, Frame, FrameKind, PreparedCandidates, SupplyWindow},
};
use tachy_infer_contracts::preparation::odd_sum::Analysis;

pub(super) fn compare(p: Inputs, a: &Analysis, bytes: u64) -> Checked<Value> {
    let ctx = Context::new()?;
    let op = Context::operation(&a.inference_plan_ref, &a.backend_variant_ref);
    let mut request = ctx.request();
    request.operation = &op;
    request.revision = 1;
    request.registration = 1;
    request.root_prefetch_bytes = 4 * bytes;
    let plans = [topology::instance(1), topology::instance(2)];
    let mut groups = topology::groups(&plans)?;
    let mut replicas = vec![];
    for m in plans {
        let lease = simulated(&mut groups, m)?;
        if p.proof == Proof::NoCandidate || (p.proof == Proof::Filtered && replicas.is_empty()) {
            // Occupied now does not exclude a later slot. A fenced deployment does.
            groups.fence(&lease).map_err(|_| "fence")?;
        }
        replicas.push(Replica::new(lease, 4).for_operation(&op, bytes));
    }
    let mut targets = Vec::new();
    let mut hints = Vec::new();
    let mut probes = Vec::new();
    let mode = match (p.storage, p.proof) {
        (Storage::Shared, _) => DecodeMode::SharedSlot,
        (_, Proof::Prefill) => DecodeMode::PrefillFirst,
        (_, Proof::Estimated) => DecodeMode::Estimated,
        _ => DecodeMode::Fixed,
    };
    let free = |groups: &mut loom_core::deployment::CellGroups| -> Checked<Vec<u32>> {
        replicas
            .iter()
            .map(|r| {
                groups
                    .status(&r.lease, 0)
                    .map(|s| s.free_slots)
                    .map_err(|_| "status")
            })
            .collect()
    };
    let before = free(&mut groups)?;
    for (i, r) in replicas.iter().enumerate() {
        let mut target = r.target(&ctx, 20 + 20 * i as u64, bytes, 4 * bytes, true);
        let hint = target.hint.as_mut().ok_or("hint")?;
        hint.revision = 1;
        hint.registration = 1;
        hints.push(*hint);
        targets.push(target);
    }
    let mut index = PreparedCandidates::new(request, &targets).map_err(|_| "candidates")?;
    index
        .publish(
            Frame {
                stage: ALPHA,
                kind: FrameKind::Full,
                sequence: 1,
                hints: &hints,
            },
            0,
        )
        .map_err(|_| "publish")?;
    let snapshot = index.decode_snapshot().map_err(|_| "snapshot")?;
    for (i, target) in targets.iter().enumerate() {
        probes.push(DecodeProbe {
            snapshot,
            supply: SupplyWindow {
                scope: SCOPE,
                demand: request.demand,
                lease: target.lease,
                environment_epoch: 1,
                revision: 1,
                registration: 1,
                observed_ms: 0,
                expires_ms: if p.proof == Proof::NoSupply && i == 1 {
                    0
                } else {
                    500
                },
                room_bytes: 4 * bytes,
                credit_bytes: Some(4 * bytes),
            },
            target: &target.candidate.id,
            stage: ALPHA,
            sequence: 1,
            work_ms: 40,
            decode_ms: if i == 0 { p.decode_ms } else { 0 },
            tail_ms: 10,
            mode,
        });
    }
    if p.case == Case::Revoked {
        ctx.revoke(0)?;
    }
    let probe = index.compare_first_token(&ctx.scheduler, &mut groups, 0, &probes);
    let control = index.compare_first_token_full(&ctx.scheduler, &mut groups, 0, &probes);
    ensure(free(&mut groups)? == before && groups.prefetched_bytes(ALPHA) == 0)?;
    let (reason, selected, all) = match (probe, control) {
        (Ok(f), Ok(full)) => {
            ensure(
                f.shadow == full.shadow
                    && f.shadow_first_ms == full.shadow_first_ms
                    && f.f == full.f
                    && f.f_start_ms == full.f_start_ms
                    && f.filtered == full.filtered
                    && f.eligible == full.expanded
                    && p.case != Case::Revoked
                    && p.proof != Proof::NoCandidate
                    && f.filtered.len() == usize::from(p.proof == Proof::Filtered),
            )?;
            (None, json!(f), json!(full))
        }
        (Err(x), Err(y)) if x == y => {
            let reason = match x {
                _ if p.case == Case::Revoked => "revoked",
                Reject::Invalid if p.storage == Storage::Shared => "shared",
                Reject::Invalid if p.proof == Proof::Prefill => "prefill",
                Reject::Stale if p.proof == Proof::NoSupply => "no_supply",
                Reject::Incomplete if p.proof == Proof::NoCandidate => "no_candidate",
                _ => return Err("unexpected_filter"),
            };
            (Some(reason), Value::Null, Value::Null)
        }
        _ => return Err("control_mismatch"),
    };
    Ok(json!({"reason":reason,"selected":selected,"full":all,
        "prepared_shards":index.prepared_shards(),"new_slots":0,"new_prefetch_bytes":0}))
}
