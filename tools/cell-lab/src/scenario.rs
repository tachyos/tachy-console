//! All authority and layout inputs are local fixtures. The same Loom
//! planning and admission code runs in the comparison and the process case.
use crate::Checked;
use loom_core::{
    Admission, AuthorizedInference, CandidateAction, Cell, DataDemand, HardConstraint, ProfileRef,
    RootBudget, Run, RunKind, RunState, ScheduleCandidate, Scheduler, WarpFactor,
    deployment::{CellGroups, Stage},
    preparation::{Hint, Readiness, Request, Shard, Target},
};
use tachy_contract_ref::ScopeRef;
use warp_core::member::{Lease, Manifest, Placement};

pub const END: u64 = 60_001;
pub const MODEL: &str = "host-window-sum-2-v1";
pub const TOKENIZER: &str = "u8-v1";
pub const BYTES: u64 = 3 * 4096;
pub const SLOT: u64 = 80;
pub const TIMES: [u64; 4] = [30, 40, 60, 100];
pub const ALPHA: Stage = Stage {
    tenant: 1,
    run: 1,
    epoch: 1,
    attempt: 1,
    phase: 1,
};
pub const BETA: Stage = Stage {
    tenant: 2,
    run: 2,
    ..ALPHA
};
pub const SCOPE: ScopeRef<'static> = ScopeRef {
    tenant_id: "alpha",
    project_id: "alpha-one",
    isolation_domain: "local",
    policy_revision: "token-cell-v1",
};
const AUTH: Admission<'static> = Admission {
    scope: SCOPE,
    principal: "local-operator",
    intent_digest: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    not_before_ms: 0,
    expires_at_ms: END,
    revocation_epoch: 1,
};
const OP: AuthorizedInference<'static> = AuthorizedInference {
    admission: &AUTH,
    run_epoch: 1,
    environment_epoch: 1,
    max_data_queue_wait_ms: None,
    current_revocation_epoch: 1,
    inference_plan_ref: "tachy-infer:infer-plan:host-window-sum-2-v1@v1#sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    backend_variant_ref: "tachy-infer:backend-variant:host@v1#sha256=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    data_demand_ref: "tachy-data:data-demand:T001@v1#sha256=cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
    layout: "host-page-v1",
    expires_at_ms: END,
    require_reservation: false,
    commitment: None,
};

pub fn manifest(group: u64) -> Manifest {
    let offset = 4 * (group as u16 - 1);
    Manifest {
        cell: 1,
        term: 1,
        group,
        generation: 1,
        attempt: 1,
        layout: OP.layout.into(),
        slots: 2,
        expires_ms: END,
        members: (1..=4)
            .map(|i| Placement {
                node: offset + i,
                generation: 1,
                devices: 255,
            })
            .collect(),
    }
}

pub struct Context {
    cell: Cell,
    pub scheduler: Scheduler,
    demand: DataDemand,
}

impl Context {
    pub fn new() -> Checked<Self> {
        let mut cell = Cell::new("C1");
        let budget = RootBudget {
            gpu_seconds: 1.,
            max_children: 1,
            max_inflight_tools: 1,
            max_event_bytes: 512,
            max_state_bytes: 1024,
        };
        let run = Run::new(
            "T001",
            RunKind::Inference,
            "alpha",
            ProfileRef {
                id: "fixture".into(),
                revision: "r1".into(),
            },
            "load-1",
            budget,
        );
        cell.submit_scoped(run, &AUTH, 1, 0)
            .map_err(|_| "admission")?;
        // Restore the initial epoch-zero run to the sample's RunEpoch 1.
        for next in [
            RunState::Queued,
            RunState::Active,
            RunState::Pausing,
            RunState::Suspended,
        ] {
            cell.transition_scoped("T001", 0, next, &AUTH, 1, 0)
                .map_err(|_| "queue")?;
        }
        cell.migrate_scoped("T001", 0, &AUTH, 1, 0)
            .map_err(|_| "epoch")?;
        Ok(Self {
            cell,
            scheduler: Scheduler {
                policy_revision: SCOPE.policy_revision.into(),
                environment_epoch: 1,
            },
            demand: DataDemand {
                demand_id: "prepare-1".into(),
                run_id: "T001".into(),
                run_epoch: 1,
                data_layer_demand_ref: OP.data_demand_ref.into(),
                data_layer_contract_version: "v1".into(),
            },
        })
    }
    pub fn revoke(&self, now: u64) -> Checked<()> {
        let next = Admission {
            revocation_epoch: 2,
            ..AUTH
        };
        self.cell
            .run_scoped(&self.demand.run_id, &next, 2, now)
            .map_err(|_| "revoke")?;
        Ok(())
    }

    // Same authorized request, with a deployment-specific local fixture.
    pub(crate) fn operation<'a>(plan: &'a str, variant: &'a str) -> AuthorizedInference<'a> {
        AuthorizedInference {
            inference_plan_ref: plan,
            backend_variant_ref: variant,
            ..OP
        }
    }

    pub fn request(&self) -> Request<'_> {
        Request {
            cell: &self.cell,
            operation: &OP,
            demand: &self.demand,
            stage: ALPHA,
            revision: 2,
            registration: 2,
            prerequisite_ms: 0,
            root_prefetch_bytes: 4 * BYTES,
        }
    }
}

pub struct Replica {
    pub lease: Lease,
    candidate: ScheduleCandidate,
    parts: Vec<Shard>,
    hints: Vec<Readiness>,
}

impl Replica {
    pub fn new(lease: Lease, resident: usize) -> Self {
        let plan = lease.manifest();
        let candidate = ScheduleCandidate {
            id: format!("G{}", plan.group),
            run_epoch: 1,
            environment_epoch: 1,
            action: CandidateAction::ContinueLocal,
            constraints: vec![HardConstraint::pass("fixture-host")],
            warp_factor: WarpFactor {
                value: 1.,
                baseline_ref: "reference".into(),
                confidence: 1.,
                environment_epoch: 1,
                policy_revision: SCOPE.policy_revision.into(),
                expires_at_ms: END,
            },
            inference_plan_ref: Some(OP.inference_plan_ref.into()),
            backend_variant_ref: Some(OP.backend_variant_ref.into()),
            data_performance_commitment: None,
            data_demand_ref: Some(OP.data_demand_ref.into()),
            required_data_layout: Some(OP.layout.into()),
            max_data_queue_wait_ms: None,
            runtime_performance_window: None,
            require_data_performance_reservation: false,
        };
        let parts = plan
            .members
            .iter()
            .map(|&member| Shard {
                member,
                bytes: BYTES,
            })
            .collect();
        let hints = plan
            .members
            .iter()
            .zip([18, 16, 24, 52])
            .enumerate()
            .map(|(i, (&member, tail_ms))| Readiness {
                member,
                resident: i < resident,
                tail_ms,
            })
            .collect();
        Self {
            lease,
            candidate,
            parts,
            hints,
        }
    }

    pub(crate) fn for_operation(mut self, op: &AuthorizedInference<'_>, bytes: u64) -> Self {
        self.candidate.inference_plan_ref = Some(op.inference_plan_ref.into());
        self.candidate.backend_variant_ref = Some(op.backend_variant_ref.into());
        for shard in &mut self.parts {
            shard.bytes = bytes;
        }
        self
    }

    /// Synthetic per-member tail estimates for the four-member fixture.
    pub fn with_tails(mut self, delays: [u64; 4]) -> Self {
        for (h, tail) in self.hints.iter_mut().zip(delays) {
            h.tail_ms = tail;
        }
        self
    }

    pub fn target<'a>(
        &'a self,
        ctx: &'a Context,
        slot_ms: u64,
        rate: u64,
        headroom: u64,
        fresh: bool,
    ) -> Target<'a> {
        Target {
            candidate: &self.candidate,
            lease: &self.lease,
            slot_ms,
            shards: &self.parts,
            allow_prefetch: true,
            hint: Some(Hint {
                scope: SCOPE,
                demand: &ctx.demand,
                lease: &self.lease,
                environment_epoch: 1,
                revision: 2,
                registration: 2,
                observed_ms: 0,
                expires_ms: if fresh { 500 } else { 0 },
                bytes_per_ms: rate,
                prefetch_headroom: headroom,
                shards: &self.hints,
            }),
        }
    }
}

/// The comparison only simulates two committed groups. The process check
/// separately observes each actual child before calling these transitions.
pub fn simulated(groups: &mut CellGroups, plan: Manifest) -> Checked<Lease> {
    let lease = groups.reserve(plan, 0).map_err(|_| "reserve")?;
    for &p in &lease.manifest().members {
        groups.prepare(&lease, p, 0).map_err(|_| "prepare")?;
    }
    groups.commit(&lease, 0).map_err(|_| "commit")?;
    for &p in &lease.manifest().members {
        groups.activate(&lease, p, 0).map_err(|_| "activate")?;
    }
    Ok(lease)
}
