//! Host-only adapter. Derive Exec intervals from Infer consumers and Connector
//! proofs. Warp pins the actual bytes while Connector and Infer check them.
use super::*;
use crate::scenario::SCOPE;
use tachy_connector_core::{
    key::{ExactContext, InputBlock},
    prefix::reuse::{self, Demand, Received, Source},
};
use tachy_contract_ref::{ScopeRef, canonical_digest};
use tachy_exec::binding::{host_load::Target, remaining as exec};
use tachy_infer_contracts::preparation::Storage as Kind;

pub(super) fn attempt(p: Inputs, plan: &odd_sum::Plan) -> Checked<Value> {
    let a = plan.analysis();
    let contexts = ["rank-0", "rank-1", "rank-2", "rank-3"].map(|layer_shard| ExactContext {
        tenant_id: SCOPE.tenant_id,
        project_id: SCOPE.project_id,
        isolation_domain: SCOPE.isolation_domain,
        reuse_partition: "local-cell",
        salt_revision: "r1",
        model_revision: a.model,
        adapter_revision: "none",
        template_revision: "none",
        tokenizer_revision: "u32-le-v1",
        rope_revision: "r1",
        state_semantics_revision: "odd-suffix-v1",
        numerical_environment_revision: "r1",
        engine_family: "host",
        layout_fingerprint: a.layout,
        layer_shard,
        quantization: "none",
        parallelism: "tp4",
        kv_schema: 1,
        block_size: a.block_items as u32,
    });
    let ids = (0..a.private_from as u32).collect::<Vec<_>>();
    let pos = (0..a.private_from as u64).collect::<Vec<_>>();
    let none = canonical_digest("lab-input/v1", &[b"none"]).map_err(|_| "input_digest")?;
    let inputs = ids
        .chunks(a.block_items)
        .zip(pos.chunks(a.block_items))
        .map(|(ids, pos)| InputBlock {
            token_ids: ids,
            positions: pos,
            mask_digest: &none,
            modality_digest: &none,
        })
        .collect::<Vec<_>>();
    let demand = Demand {
        scope: SCOPE,
        contexts: &contexts,
        inputs: &inputs,
        eligible: Some(a.private_from as u32),
    };
    let mut catalog = contexts
        .iter()
        .map(|ctx| {
            reuse::keys(ctx, &inputs).map(|keys| keys.into_iter().map(Some).collect::<Vec<_>>())
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "catalog")?;
    if p.case == Case::Gap {
        catalog[3][1] = None;
    }
    let mut sources = catalog
        .iter()
        .enumerate()
        .map(|(i, keys)| Source {
            rank: i as u32,
            scope: SCOPE,
            available: keys,
            private_from: Some(a.private_from as u32),
        })
        .collect::<Vec<_>>();
    if p.case == Case::Private {
        sources[3].private_from = Some(15);
    }
    if p.case == Case::WrongDomain {
        sources[3].scope = ScopeRef {
            isolation_domain: "other",
            ..SCOPE
        };
        ensure(matches!(
            reuse::prepare(demand, &sources),
            Err(reuse::Reject::Scope)
        ))?;
        return Ok(stopped("domain"));
    }
    let prefix = reuse::prepare(demand, &sources).map_err(|_| "prefix")?;
    let count = prefix.tokens();
    ensure(count > 0 && count as usize <= a.private_from)?;
    let bounds = prefix
        .bounds()
        .iter()
        .map(|b| json!({"matched":b.matched,"private_from":b.private_from,"safe":b.safe}))
        .collect::<Vec<_>>();
    let targets = (0..a.ranks)
        .map(|i| Target {
            buffer_handle: format!("host-{i}"),
            buffer_generation: 1,
            registration_generation: 1,
            offset: 0,
            len: 4 * u64::from(count),
            capacity: a.bytes_per_rank as u64,
        })
        .collect::<Vec<_>>();
    let deliveries = targets
        .iter()
        .enumerate()
        .map(|(i, t)| exec::Delivery {
            rank: i as u32,
            items: 0..count,
            target: t,
        })
        .collect::<Vec<_>>();
    let (mut required, mut omitted) = (vec![], vec![]);
    for segment in &a.segments {
        let items = segment.start as u32..segment.end as u32;
        if segment.storage == Kind::Omit {
            omitted.push(items);
        } else {
            required.push(items);
        }
    }
    let end = required.last().ok_or("required")?.end;
    if p.case == Case::OmittedRequired {
        required.push(end..end + 1);
    }
    let fallback_end = end - u32::from(p.case == Case::FallbackMissing);
    let supply = exec::check(
        exec::Requirements {
            extent: a.segments.last().ok_or("shape")?.end as u32,
            bytes_per_item: 4,
            required: &required,
            omitted: &omitted,
            targets: &targets,
        },
        exec::Path {
            local: std::slice::from_ref(&(count..end)),
            transfers: &deliveries,
        },
        exec::Path {
            local: std::slice::from_ref(&(0..fallback_end)),
            transfers: &[],
        },
    );
    let supply = match (supply, p.case) {
        (Err(exec::Reject::OmittedRequired), Case::OmittedRequired)
        | (Err(exec::Reject::Fallback), Case::FallbackMissing) => return Ok(stopped("plan")),
        (Ok(s), case) if !matches!(case, Case::OmittedRequired | Case::FallbackMissing) => s,
        _ => return Err("plan_review"),
    };
    ensure(supply.fallback.writes.is_empty() && supply.fallback.bytes == 0)?;
    let mut attempt = receive::handoff(p, &supply.primary, |ports| {
        let receipts = ports
            .iter()
            .enumerate()
            .map(|(i, port)| Received {
                rank: i as u32,
                scope: SCOPE,
                keys: &catalog[i][..count as usize / a.block_items],
                bytes: receive::bytes(port),
            })
            .collect::<Vec<_>>();
        let expected: Vec<u32> = (1..).step_by(2).take(count as usize).collect();
        let values = match prefix.read_replicated_u32(demand, &sources, &receipts, &expected) {
            Ok(v) => v,
            Err(reuse::Reject::Content) if p.case == Case::Corrupt => return Ok(None),
            Err(_) => return Err("replicas"),
        };
        ensure(p.case != Case::Corrupt)?;
        let verified = plan.verify(&values).map_err(|_| "equivalence")?;
        ensure(
            verified.work.executed == supply.primary.local_items as usize
                && verified.reference == verified.actual,
        )?;
        Ok(Some(verified))
    })?;
    attempt["plan"] = json!({"bounds":bounds,"prefix":count,"local":supply.primary.local_items,
        "bytes":supply.primary.bytes,"fallback_local":supply.fallback.local_items,"fallback_bytes":supply.fallback.bytes});
    Ok(attempt)
}
