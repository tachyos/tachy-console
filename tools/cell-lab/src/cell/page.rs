//! Synthetic data source for the local Cell. The host-load shape mirrors
//! the four-rank fixture, with no backend adapter, catalog or external stream.
//! The object name binds scope, request and revision; the producer encodes
//! independent per-rank bytes. These bytes are never model output.
use super::{BLOCKS, PAGE, TOKENS};
use crate::scenario::{ALPHA, BYTES, END, MODEL, SCOPE, TOKENIZER, manifest};
use tachy_connector_core::{
    buffer::{
        BufferDesc, MemoryDomain, Owner, ReleaseRule,
        host::{HostError, HostGrant, targets::HostSlot},
    },
    facts::{CompletionEvidence, TransferBinding},
    key::{CacheObjectKey, ExactContext, ExactPrefix, InputBlock},
    request as c,
};
use tachy_contract_ref::canonical_digest;
use tachy_exec::{
    binding::{
        CompletionReceipt, DataLease, DataObjectRef, PlanTransferBinding,
        host_load::{AttemptKey, Authority, LoadEvidence, Target, Window},
    },
    compiler::compile_exact_host_load,
    schema as x,
};

const RANKS: u32 = 4;
const LAYOUT: &str = "host-page-v1";
const BACKEND: &str = "host-synthetic";

pub(super) fn pages(
    intent: &loom_core::deployment::PreparationIntent<'_>,
) -> Result<Vec<Page>, &'static str> {
    stage_pages(intent, 1, 1)
}

/// The shadow window reuses the exact Host plan shape for eight independent
/// phases. It stops after admission and never sends the synthetic payloads.
pub(super) fn stage_pages(
    intent: &loom_core::deployment::PreparationIntent<'_>,
    phase: u64,
    group: u64,
) -> Result<Vec<Page>, &'static str> {
    let scope = SCOPE.digest().map_err(|_| "scope")?;
    if intent.scope_digest != scope
        || !(1..=8).contains(&phase)
        || !(1..=2).contains(&group)
        || intent.stage != (loom_core::deployment::Stage { phase, ..ALPHA })
        || intent.demand.run_id != "T001"
        || intent.demand.run_epoch != 1
        || intent.target != &manifest(group)
        || intent.required_bytes != [BYTES; 4]
        || intent.registration != 2
        || intent.environment_epoch != 1
        || intent.revision != 2
        || intent.expires_ms != END
    {
        return Err("demand_mismatch");
    }
    let group = intent.target;
    let fence = canonical_digest(
        "lab-cell/attempt/v1",
        &[
            scope.as_bytes(),
            intent.demand.run_id.as_bytes(),
            intent.demand.demand_id.as_bytes(),
            intent.demand.data_layer_demand_ref.as_bytes(),
            intent.demand.data_layer_contract_version.as_bytes(),
            &intent.stage.epoch.to_be_bytes(),
            &intent.stage.attempt.to_be_bytes(),
            &intent.stage.phase.to_be_bytes(),
            &intent.environment_epoch.to_be_bytes(),
            &intent.revision.to_be_bytes(),
            &intent.registration.to_be_bytes(),
            &group.cell.to_be_bytes(),
            &group.term.to_be_bytes(),
            &group.group.to_be_bytes(),
            &group.generation.to_be_bytes(),
            &group.attempt.to_be_bytes(),
            group.layout.as_bytes(),
            MODEL.as_bytes(),
            TOKENIZER.as_bytes(),
        ],
    )
    .map_err(|_| "scope")?;
    let tokens: Vec<u32> = (0..TOKENS).collect();
    let positions: Vec<u64> = (0..u64::from(TOKENS)).collect();
    let empty = canonical_digest("lab-input/v1", &[b"none"]).map_err(|_| "input")?;
    let mut pages = Vec::new();
    for rank in 0..RANKS {
        let mut prefix = ExactPrefix::new(&ExactContext {
            tenant_id: SCOPE.tenant_id,
            project_id: SCOPE.project_id,
            isolation_domain: SCOPE.isolation_domain,
            reuse_partition: "local-cell",
            salt_revision: "r1",
            model_revision: MODEL,
            adapter_revision: "none",
            template_revision: "r1",
            tokenizer_revision: TOKENIZER,
            rope_revision: "r1",
            state_semantics_revision: "r1",
            numerical_environment_revision: "r1",
            engine_family: "host",
            layout_fingerprint: LAYOUT,
            layer_shard: &format!("rank-{rank}"),
            quantization: "none",
            parallelism: "tp4",
            kv_schema: 1,
            block_size: 16,
        })
        .map_err(|_| "context")?;
        let mut chain = Vec::new();
        for (block, (ids, pos)) in BLOCKS
            .iter()
            .zip(tokens.chunks(16).zip(positions.chunks(16)))
        {
            let digest = prefix
                .append(&InputBlock {
                    token_ids: ids,
                    positions: pos,
                    mask_digest: &empty,
                    modality_digest: &empty,
                })
                .map_err(|_| "prefix")?;
            chain.push(digest.to_string());
            pages.push(Page::new(&fence, rank, block.block_no, &chain)?);
        }
    }
    Ok(pages)
}

fn compile(key: &CacheObjectKey, end: u64) -> Result<x::PlanBundle, &'static str> {
    let op = x::OperatorNode {
        op: x::Op::Load,
        data_ref: x::DataRef {
            cache_key: x::CacheObjectKey {
                tenant: key.tenant.clone(),
                model_revision: key.model_revision.clone(),
                prefix_chain: key.prefix_chain.clone(),
                block_no: key.block_no,
                engine_family: key.engine_family.clone(),
                layout_fingerprint: key.layout_fingerprint.clone(),
                kv_schema: key.kv_schema,
            },
            blocks: vec![x::BlockRange {
                start: key.block_no,
                end: key.block_no + 1,
            }],
        },
        budget: x::Budget {
            io_class: x::IoClass::Latency,
            tenant_quota: key.tenant.clone(),
            concurrency: Some(1),
            deadline_ms: Some(end),
            mem_mib: Some(1),
            net_gbps: None,
            interference: Default::default(),
        },
        policy: x::FailurePolicy {
            fallback: x::FallbackKind::Recompute,
            retry: x::RetryPolicy::NoRetry,
            visibility: x::Visibility::AllOrNothing,
        },
    };
    compile_exact_host_load(
        &x::LogicalPlan {
            contract_version: 1,
            profile: x::WorkloadProfile::InferLlm,
            model_revision: key.model_revision.clone(),
            operators: vec![op],
        },
        &x::EnvironmentSnapshot {
            environment_epoch: 1,
            topology_version: "host-v1".into(),
            capabilities: vec!["host_mem".into()],
            backends: vec![x::BackendHealth {
                backend_id: BACKEND.into(),
                healthy: true,
            }],
        },
    )
    .map_err(|_| "plan")
}

pub(super) struct Page {
    id: String,
    pub(super) rank: u32,
    pub(super) block: u32,
    plan: x::PlanBundle,
    pub(super) attempt: AttemptKey,
    pub(super) request: TransferBinding,
    pub(super) reference: String,
    pub(super) expected: Vec<u8>,
}

impl Page {
    fn new(fence: &str, rank: u32, block: u32, chain: &[String]) -> Result<Self, &'static str> {
        let id = canonical_digest(
            "lab-cell/page/v1",
            &[
                fence.as_bytes(),
                &rank.to_be_bytes(),
                &block.to_be_bytes(),
                chain[block as usize].as_bytes(),
            ],
        )
        .map_err(|_| "name")?;
        let end = END;
        let tenant = SCOPE.tenant_id;
        let key = CacheObjectKey {
            tenant: tenant.into(),
            isolation_domain: SCOPE.isolation_domain.into(),
            model_revision: MODEL.into(),
            prefix_chain: chain.to_vec(),
            block_no: block,
            engine_family: "host".into(),
            layout_fingerprint: LAYOUT.into(),
            kv_schema: 1,
        };
        let plan = compile(&key, end)?;
        let task = &plan.primary_plan.tasks[0];
        let labels = &plan.observability_points[0].labels;
        let transfer = x::TransferRequest {
            transfer_id: format!("pull-{id}"),
            task_id: task.task_id.clone(),
            direction: x::Direction::Pull,
            blocks: vec![task.block_range],
            deadline_ms: Some(end),
            labels: labels.clone(),
        };
        let lease = DataLease {
            tenant_id: tenant.into(),
            model_revision: MODEL.into(),
            layout_fingerprint: LAYOUT.into(),
            lease_epoch: 1,
            run_epoch: 1,
            environment_epoch: 1,
            fencing_token_digest: fence.to_owned(),
        };
        let binding = PlanTransferBinding::bind(
            &plan,
            &task.task_id,
            DataObjectRef {
                opaque_ref: id.clone(),
            },
            lease,
            transfer,
            // A job may have several outstanding stages. All pages of
            // exactly one phase and group share this admission key.
            &format!("stage-{fence}"),
            1,
        )
        .map_err(|_| "binding")?;
        let target = Target {
            buffer_handle: format!("slot-{id}"),
            offset: 0,
            len: PAGE,
            capacity: PAGE,
            buffer_generation: 2,
            registration_generation: 2,
        };
        let request = TransferBinding {
            tenant_id: tenant.into(),
            model_revision: MODEL.into(),
            layout_fingerprint: LAYOUT.into(),
            run_epoch: 1,
            environment_epoch: "1".into(),
            fencing_token_digest: fence.to_owned(),
            transfer: c::TransferRequest {
                keys: vec![key],
                direction: c::Direction::Load,
                deadline_ms: Some(end),
                labels: c::Labels {
                    tenant: tenant.into(),
                    ..Default::default()
                },
                buffers: vec![BufferDesc {
                    domain: MemoryDomain::Host,
                    handle: target.buffer_handle.clone(),
                    offset: 0,
                    len: PAGE,
                    alignment: 1,
                    owner: Owner::Framework,
                    release_rule: ReleaseRule::Explicit,
                }],
            },
        };
        let attempt = AttemptKey {
            scope_digest: SCOPE.digest().map_err(|_| "scope")?,
            binding,
            backend_id: BACKEND.into(),
            attempt: 0,
            target,
        };
        let mut expected: Vec<u8> = (0..PAGE as u32 / 4)
            .flat_map(|word| ((rank << 24) | (block << 16) | word).to_le_bytes())
            .collect();
        // The independent reference maps each logical position to a rank
        // and a byte in the first word. The last block has three padding lanes.
        for (lane, value) in expected[..4].iter_mut().enumerate() {
            let i = block * 16 + lane as u32 * RANKS + rank;
            *value = if i < TOKENS { i as u8 } else { u8::MAX };
        }
        Ok(Self {
            id,
            rank,
            block,
            plan,
            attempt,
            request,
            reference: format!("done-{rank}-{block}"),
            expected,
        })
    }

    pub(super) fn grant(&self) -> HostGrant<'_> {
        HostGrant {
            binding: &self.request,
            scope: SCOPE,
            object_ref: &self.id,
            transfer_id: &self.attempt.binding.transfer.transfer_id,
            backend_id: BACKEND,
            completion_ref: &self.reference,
            attempt: 0,
            lease_epoch: 1,
            revocation_epoch: 1,
            buffer_generation: self.attempt.target.buffer_generation,
            registration_generation: self.attempt.target.registration_generation,
            capacity: PAGE,
            block_bytes: PAGE,
            not_before_ms: 0,
            expires_at_ms: END,
        }
    }

    pub(super) fn authority(&self) -> Authority<'_> {
        let window = Window {
            not_before_ms: 0,
            expires_at_ms: END,
        };
        Authority {
            approved_plan: &self.plan,
            key: &self.attempt,
            block_bytes: PAGE,
            grant: window,
            lease: window,
            request: window,
        }
    }

    // An independent little-endian producer. HostBuffer checks every byte.
    fn payload(&self) -> Vec<u8> {
        let mut data = vec![0; PAGE as usize];
        for (word, bytes) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            bytes.copy_from_slice(&[
                word as u8,
                (word >> 8) as u8,
                self.block as u8,
                self.rank as u8,
            ]);
        }
        // Produce the interleaved token bytes from the input in order.
        // Fill unused lanes independently of the expected-page builder.
        let mut tokens = (0..TOKENS as u8)
            .skip(self.block as usize * 16)
            .take(16)
            .skip(self.rank as usize)
            .step_by(RANKS as usize);
        for byte in &mut data[..4] {
            *byte = tokens.next().unwrap_or(u8::MAX);
        }
        data
    }

    pub(super) fn evidence(
        &self,
        now: u64,
        slot: &mut HostSlot<'_>,
        damage: bool,
    ) -> Result<LoadEvidence, HostError> {
        let mut actual = self.payload();
        if damage {
            actual[0] ^= 1;
        }
        let done = c::Completion {
            status: c::CompletionStatus::Hit,
            bytes: actual.len() as u64,
            hit_prefix_blocks: Some(1),
            backend_id: BACKEND.into(),
            fallback_reason: None,
            labels: self.request.transfer.labels.clone(),
        };
        let facts = CompletionEvidence {
            tenant_id: SCOPE.tenant_id.into(),
            model_revision: MODEL.into(),
            layout_fingerprint: LAYOUT.into(),
            run_epoch: 1,
            environment_epoch: "1".into(),
            fencing_token_digest: self.request.fencing_token_digest.clone(),
            completion_ref: self.reference.clone(),
            status: done.status,
            integrity_verified: true,
            consumer_visible: true,
        };
        slot.slot
            .complete(slot.ticket, &slot.current, &done, &facts, &actual, now)?;
        Ok(LoadEvidence {
            key: self.attempt.clone(),
            completion_ref: facts.completion_ref.clone(),
            transfer_complete: done.status == c::CompletionStatus::Hit,
            integrity_verified: facts.integrity_verified,
            consumer_visible: facts.consumer_visible,
            receipt: CompletionReceipt {
                completion_ref: facts.completion_ref,
                idempotency_key: self.attempt.binding.idempotency_key.clone(),
                model_revision: facts.model_revision,
                layout_fingerprint: facts.layout_fingerprint,
                run_epoch: facts.run_epoch,
                environment_epoch: 1,
                fencing_token_digest: facts.fencing_token_digest,
                completion: x::Completion {
                    transfer_id: self.attempt.binding.transfer.transfer_id.clone(),
                    ok: true,
                    bytes: done.bytes,
                    hit_prefix_len: done.hit_prefix_blocks,
                    backend_id: done.backend_id,
                    fallback_reason: done.fallback_reason,
                    labels: self.attempt.binding.transfer.labels.clone(),
                },
            },
        })
    }
}
