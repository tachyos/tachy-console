//! An isolated single Cell with four child processes. Each reply earns
//! exactly one local observation, never a transferable activation token.
mod accounting;
mod consume;
mod handoff;
mod input;
mod page;
pub(crate) mod ready;
#[cfg(test)]
mod stage_tests;
pub(crate) mod stream;
pub(crate) mod window;
use crate::{
    Checked,
    scenario::{ALPHA, BETA, BYTES, Context, MODEL, Replica, SLOT, TIMES, TOKENIZER, manifest},
    worker::{Ack, Effect, Fleet, Op},
};
use loom_core::{
    deployment::{
        CellGroups, Decision, Dispatch, PreparationTicket, Reject, ShardReceipt, StageExit,
    },
    preparation::{Policy, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tachy_connector_core::prefix::TokenBlock;
use warp_core::member::{Cleanup, Placement};

const PAGE: u64 = 4096;
const TOKENS: u32 = 45;
const BLOCKS: [TokenBlock; 3] = [
    TokenBlock {
        block_no: 0,
        start: 0,
        valid_tokens: Some(16),
    },
    TokenBlock {
        block_no: 1,
        start: 16,
        valid_tokens: Some(16),
    },
    TokenBlock {
        block_no: 2,
        start: 32,
        valid_tokens: Some(13),
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Case {
    Ready,
    Prefix,
    Full,
    Duplicate,
    Stale,
    Corrupt,
    Rebound,
    Cancelled,
    Unused,
    LateReader,
    Recovered,
    LostMember,
    Unmetered,
    #[serde(skip_deserializing)]
    Revoked,
    #[serde(skip_deserializing)]
    Budget,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    token_cell: Case,
}

#[derive(Default, Serialize)]
struct Member {
    node: u16,
    prepared: bool,
    active: bool,
    visible_ms: Option<u64>,
    copied_bytes: u64,
    unread_bytes: u64,
    readers: u64,
    released: bool,
}

#[derive(Default, Serialize)]
struct Checks {
    committed: bool,
    first_open: bool,
    ready: bool,
    held_at_cancel: bool,
    held_at_110: bool,
    cleanup_ms: u64,
    free_with_beta: u32,
    egress_before_bytes: u64,
    egress_after_bytes: u64,
}

struct Session {
    case: Case,
    groups: CellGroups,
    replica: Replica,
    workers: Fleet,
    members: [Member; 4],
    checks: Checks,
    starts: u32,
    start_ms: Option<u64>,
    extra_ms: Option<u64>,
    first_active: usize,
    first_difference: Option<&'static str>,
    limit: Option<Value>,
}

fn require(ok: bool, reason: &'static str) -> Checked<()> {
    if ok { Ok(()) } else { Err(reason) }
}

impl Request {
    pub fn run(self) -> Checked<Value> {
        self.observe(&Context::new()?, None)
    }

    fn observe(self, ctx: &Context, mut watch: Option<&mut ready::Watch<'_>>) -> Checked<Value> {
        let plan = manifest(1);
        let mut groups = CellGroups::new(1, 1, &plan.members).map_err(|_| "inventory")?;
        let lease = groups.reserve(plan.clone(), 0).map_err(|_| "reserve")?;
        let workers = Fleet::spawn(&plan)?;
        let spawned = workers.spawned();
        let mut session = Session {
            case: self.token_cell,
            groups,
            replica: Replica::new(lease, 0),
            workers,
            members: std::array::from_fn(|i| Member {
                node: (i + 1) as u16,
                ..Default::default()
            }),
            checks: Checks::default(),
            starts: 0,
            start_ms: None,
            extra_ms: None,
            first_active: 0,
            first_difference: None,
            limit: None,
        };
        session.deploy()?;
        let result = if session.checks.ready {
            session.handoff(ctx, watch.as_deref_mut())?
        } else {
            None
        };
        let pending = session.release()?;
        if let Some(mut limit) = session.limit.take() {
            limit["debited_bytes"] = json!(session.groups.prefetched_bytes(ALPHA));
            watch.ok_or("budget_observer")?.limit = Some(limit);
        }
        let usage = accounting::reconcile(&session, result.as_ref())?;
        let (distinct, reaped) = session.workers.finish()?;
        require(
            spawned == 4 && distinct == spawned && reaped == spawned,
            "process_balance",
        )?;
        let c = &session.checks;
        Ok(json!({
            "schema":"tachy.token.cell.v1","synthetic":true,"source":"host-process",
            "resource_lease":false,"execution_allowed":false,"case":session.case,
            "scope":["C1","G1",1,"alpha","alpha-one","T001",1,2,MODEL,TOKENIZER],
            "processes":{"spawned":spawned,"distinct":distinct,"reaped":reaped},
            "slot_ms":SLOT,"members":session.members,"checks":c,
            "reference_output":result.map(|r|r.tokens).unwrap_or_default(),
            "totals":{
                "first_active":session.first_active,
                "active":session.members.iter().filter(|m|m.active).count(),
                "visible":session.members.iter().filter(|m|m.visible_ms.is_some()).count(),
                "starts":session.starts,"start_ms":session.start_ms,"extra_ms":session.extra_ms,
                "copied_bytes":usage.copied_bytes,"unread_bytes":usage.unread_bytes,
                "readers":session.members.iter().map(|m|m.readers).sum::<u64>(),
                "logical_input":usage.counts.logical_input,"exact_reuse":usage.counts.exact_reuse,
                "prefill":usage.counts.prefill,"output":usage.counts.output,
                "beta_held":c.free_with_beta==1,"pending_devices":pending,"first_difference":session.first_difference
            }
        }))
    }
}

impl Session {
    fn event(&mut self, node: u16, op: Op, now: u64, effect: Effect) -> Checked<Ack> {
        let ack = self.workers.exchange(node, op, now)?;
        require(
            ack.effect == effect
                && ack.member == self.replica.lease.manifest().members[node as usize - 1],
            "unexpected_transition",
        )?;
        Ok(ack)
    }

    fn activated(&mut self, expected: Placement, receipt: Ack) -> Checked<bool> {
        if receipt.effect != Effect::Active || receipt.member != expected {
            return Ok(false);
        }
        self.groups
            .activate(&self.replica.lease, receipt.member, 0)
            .map_err(|_| "activation")?;
        self.members[expected.node as usize - 1].active = true;
        Ok(true)
    }

    fn deploy(&mut self) -> Checked<()> {
        let lease = self.replica.lease.clone();
        for &member in &lease.manifest().members {
            let ack = self.event(member.node, Op::Prepare, 0, Effect::Prepared)?;
            self.groups
                .prepare(&lease, ack.member, 0)
                .map_err(|_| "prepare")?;
            self.members[member.node as usize - 1].prepared = true;
        }
        self.groups.commit(&lease, 0).map_err(|_| "commit")?;
        let mut previous = None;
        for &member in &lease.manifest().members {
            let node = member.node;
            if node == 4 && self.case == Case::LostMember {
                self.event(node, Op::Lost, 0, Effect::Lost)?;
                self.first_difference = Some("missing_exit");
                continue;
            }
            let ack = self.event(node, Op::Activate, 0, Effect::Active)?;
            if node == 4 && self.case == Case::Recovered {
                // Lose the first reply; do not create another decision.
                self.first_difference = Some("activation_replay");
                continue;
            }
            if node == 4 && self.case == Case::Duplicate {
                require(
                    !self.activated(member, previous.ok_or("third")?)?,
                    "wrong_channel",
                )?;
                self.first_difference = Some("activation_mismatch");
                continue;
            }
            require(self.activated(member, ack)?, "activation_receipt")?;
            previous = Some(ack);
        }
        let first = self.groups.status(&lease, 0).map_err(|_| "status")?;
        self.first_active = first.active_members;
        self.checks.committed = first.decision == Some(Decision::Commit);
        self.checks.first_open = first.ready;
        if !first.ready {
            require(
                self.groups.claim(&lease, ALPHA, 0) == Err(Reject::Incomplete),
                "partial_open",
            )?;
        }
        if self.case == Case::Recovered {
            require(self.checks.committed && !first.ready, "lost_ack")?;
            let ack = self.event(4, Op::Activate, 0, Effect::Active)?;
            require(
                self.activated(lease.manifest().members[3], ack)?,
                "recovery",
            )?;
        }
        let final_state = self.groups.status(&lease, 0).map_err(|_| "status")?;
        self.checks.ready = final_state.ready;
        require(
            final_state.active_members == self.members.iter().filter(|m| m.active).count(),
            "count",
        )
    }

    fn release(&mut self) -> Checked<u32> {
        let lease = self.replica.lease.clone();
        self.groups.fence(&lease).map_err(|_| "fence")?;
        for node in 1..=4 {
            if node == 4 && self.case == Case::LostMember {
                continue;
            }
            let ack = self.event(node, Op::Release, self.checks.cleanup_ms, Effect::Released)?;
            require(
                !ack.alpha_held && !ack.beta_held && ack.occupied == 0,
                "local_occupancy",
            )?;
            let proof = lease.cleanup(Cleanup {
                member: ack.member,
                stopped: true,
                transfers_done: true,
                readers_gone: true,
                devices_returned: true,
            });
            self.groups.release(&lease, proof).map_err(|_| "release")?;
            self.members[node as usize - 1].released = true;
        }
        let final_state = self
            .groups
            .status(&lease, self.checks.cleanup_ms)
            .map_err(|_| "pending")?;
        require(
            !final_state.ready && final_state.held_devices == final_state.pending_devices,
            "fenced",
        )?;
        Ok(final_state.pending_devices)
    }
}
