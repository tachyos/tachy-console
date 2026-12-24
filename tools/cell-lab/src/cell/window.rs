//! Replay admission against a single owner of each physical path. The clock,
//! demand sequence and terminal evidence are synthetic. We reserve and retire
//! real local plans, but never copy, mark a shard visible or execute a model.
use super::{page, require};
use crate::{
    Checked,
    scenario::{ALPHA, BYTES, Context, Replica, SCOPE, SLOT, manifest, simulated},
};
use loom_core::{
    deployment::{CellGroups, PreparationTicket, Stage, StageExit},
    preparation::{Policy, Reason, SupplyLimit, SupplyWindow},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cell::OnceCell, collections::VecDeque};
use tachy_exec::binding::host_load::{
    DrainEvidence,
    stage::{Egress, HostStage, PlannedLoad, PrefetchRate, PrefetchWindow},
};

const KIB: u64 = 1024;
const FILL: u64 = 4 * BYTES;
const TASKS: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    token_window: Inputs,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    gap_ms: u64,
    link_kib_ms: u64,
    protect_kib_ms: u64,
    held_kib: u64,
    root_kib: u64,
    cancel_first: bool,
    fresh: bool,
}

struct Held<'a> {
    ticket: PreparationTicket,
    work: HostStage<'a>,
    stage: Stage,
    pages: &'a [page::Page],
    release: u64,
    cancelled: bool,
}

// This replay never starts a member or reader. An admitted plan must
// additionally release all pages before the stage can use this proof.
fn stopped(stage: Stage) -> StageExit {
    StageExit {
        stage,
        stopped: true,
        transfers_done: true,
        readers_gone: true,
    }
}

impl Held<'_> {
    fn stop(&mut self, groups: &mut CellGroups, now: u64) -> Checked<()> {
        if !self.cancelled {
            self.work.cancel();
            groups
                .cancel_preparation(&self.ticket, now)
                .map_err(|_| "cancel")?;
            self.cancelled = true;
        }
        Ok(())
    }
    fn drain(mut self, groups: &mut CellGroups) -> Checked<()> {
        // Even an immediate cancellation keeps every page until the
        // prerecorded terminal event. No dispatch or consumer exists here.
        self.stop(groups, self.release)?;
        for item in self.pages {
            self.work
                .release(&DrainEvidence {
                    key: item.attempt.clone(),
                    transfer_stopped: true,
                    consumers_exited: true,
                })
                .map_err(|_| "page_exit")?;
        }
        groups
            .drain_preparation(&self.ticket, stopped(self.stage))
            .map_err(|_| "stage_exit")
    }
}

fn projection<'a>(
    ctx: &'a Context,
    replica: &'a Replica,
    now: u64,
    w: &PrefetchWindow,
) -> SupplyWindow<'a> {
    let req = ctx.request();
    SupplyWindow {
        scope: SCOPE,
        demand: req.demand,
        lease: &replica.lease,
        environment_epoch: req.operation.environment_epoch,
        revision: req.revision,
        registration: req.registration,
        observed_ms: now,
        expires_ms: now + 1,
        room_bytes: w.room_bytes,
        credit_bytes: w.credit_bytes,
    }
}

pub(super) fn loads<'a>(
    pages: &'a [page::Page],
    link: &'a Egress,
    now: u64,
) -> Vec<PlannedLoad<'a>> {
    pages
        .iter()
        .map(|p| PlannedLoad {
            rank: p.rank,
            authority: p.authority(),
            completion_ref: &p.reference,
            ready_after_ms: now,
            egress: link,
        })
        .collect::<Vec<_>>()
}

pub(super) fn prefetch<'a>(
    pages: &'a [page::Page],
    link: &'a Egress,
    now: u64,
    groups: &mut CellGroups,
    ticket: &PreparationTicket,
    stage: Stage,
) -> Checked<HostStage<'a>> {
    let specs = loads(pages, link, now);
    let allowance = ticket.prefetch_bytes().iter().sum();
    match HostStage::begin_prefetch(&specs, 4, now, allowance) {
        Ok(work) => Ok(work),
        Err(_) => {
            // Only a synchronous, atomic refusal proves no page was sent.
            // Retire the preparation but preserve the root's authorization
            // charge. A timeout would not furnish this evidence.
            groups
                .cancel_preparation(ticket, now)
                .map_err(|_| "cancel")?;
            groups
                .drain_preparation(ticket, stopped(stage))
                .map_err(|_| "stage_exit")?;
            Err("egress_denied")
        }
    }
}

impl Request {
    pub fn run(self) -> Checked<Value> {
        let i = self.token_window;
        if !(1..=200).contains(&i.gap_ms)
            || !(1..=8).contains(&i.link_kib_ms)
            || i.protect_kib_ms > i.link_kib_ms
            || i.held_kib > 144
            || i.root_kib > 384
        {
            return Err("input");
        }
        let ctx = Context::new()?;
        let a = manifest(1);
        let b = manifest(2);
        let mut groups = CellGroups::new(1, 1, &[&a.members[..], &b.members[..]].concat())
            .map_err(|_| "inventory")?;
        let replicas = [
            Replica::new(simulated(&mut groups, a)?, 0),
            Replica::new(simulated(&mut groups, b)?, 0),
        ];
        let link = Egress::paced(
            "uplink",
            160 * KIB,
            i.held_kib * KIB,
            16 * KIB,
            PrefetchRate {
                bytes_per_ms: i.link_kib_ms * KIB,
                protected_per_ms: i.protect_kib_ms * KIB,
                burst_bytes: FILL,
                now_ms: 0,
            },
        )
        .map_err(|_| "link")?;
        let net = i.link_kib_ms - i.protect_kib_ms;
        let storage: [OnceCell<Vec<page::Page>>; TASKS] = std::array::from_fn(|_| OnceCell::new());
        let mut live: VecDeque<Held<'_>> = VecDeque::new();
        let mut peak = link.held_bytes();
        let mut grants = 0u64;
        let mut cancelled = 0;
        let mut rows = Vec::new();
        let mut end = 0;
        for (idx, store) in storage.iter().enumerate() {
            let phase = idx as u64 + 1;
            let now = idx as u64 * i.gap_ms;
            end = end.max(now);
            while live.front().is_some_and(|x| x.release <= now) {
                live.pop_front().ok_or("pending")?.drain(&mut groups)?;
            }
            let mut req = ctx.request();
            req.stage.phase = phase;
            req.root_prefetch_bytes = i.root_kib * KIB;
            let budget = req
                .root_prefetch_bytes
                .checked_sub(groups.prefetched_bytes(req.stage))
                .ok_or("budget")?;
            let window = link.prefetch_window(now).map_err(|_| "window")?;
            let credit = window.credit_bytes.ok_or("unpaced")?;
            let targets = replicas.each_ref().map(|replica| {
                // When the whole link is protected no early traffic is
                // possible. Ordinary capacity does not become a prefetch right.
                let rate = if net == 0 { i.link_kib_ms } else { net };
                let mut t = replica.target(&ctx, now + SLOT, rate * KIB, 144 * KIB, i.fresh);
                if let Some(h) = &mut t.hint {
                    h.observed_ms = now;
                    h.expires_ms = now + u64::from(i.fresh);
                }
                t.with_supply(projection(&ctx, replica, now, &window))
            });
            let plan = ctx
                .scheduler
                .plan_data(&mut groups, req, &targets, Policy::Adaptive, now)
                .map_err(|_| "planning")?;
            let group = plan.target().to_owned();
            let index = match group.as_str() {
                "G1" => 0,
                "G2" => 1,
                _ => return Err("group"),
            };
            let mut release = None;
            let outcome = match plan.forecast().reason {
                Reason::Stale => "stale",
                Reason::Budget => "budget",
                Reason::Protected => {
                    match projection(&ctx, &replicas[index], now, &window).limit(FILL) {
                        Some(SupplyLimit::InFlight) => "space",
                        Some(SupplyLimit::Rate) => "rate",
                        None => return Err("limit"),
                    }
                }
                Reason::Overlap => {
                    require(net > 0 && plan.prefetch_bytes() == [BYTES; 4], "grant")?;
                    let terminal = now + FILL.div_ceil(net * KIB) + 52;
                    let forecast = plan.forecast().visible_ms.as_ref().ok_or("forecast")?;
                    require(
                        forecast.iter().copied().max() == Some(terminal),
                        "last_rank",
                    )?;
                    let (ticket, new) = groups.begin_preparation(plan, now).map_err(|_| "begin")?;
                    require(new, "duplicate")?;
                    let intent = groups
                        .preparation_intent(&ticket, &ctx.scheduler, req, &targets[index], now)
                        .map_err(|_| "intent")?;
                    let pages = page::stage_pages(&intent, phase, index as u64 + 1)?;
                    store.set(pages).map_err(|_| "repeated_stage")?;
                    let pages = store.get().ok_or("pages")?;
                    let work = prefetch(pages, &link, now, &mut groups, &ticket, req.stage)?;
                    let mut h = Held {
                        ticket,
                        work,
                        stage: req.stage,
                        pages,
                        release: terminal,
                        cancelled: false,
                    };
                    let label = if i.cancel_first && phase == 1 {
                        h.stop(&mut groups, now)?;
                        cancelled += 1;
                        "cancelled"
                    } else {
                        "admitted"
                    };
                    require(
                        link.prefetch_window(now).map_err(|_| "spent")?.credit_bytes == Some(0),
                        "repeat_credit",
                    )?;
                    live.push_back(h);
                    grants += 1;
                    peak = peak.max(link.held_bytes());
                    end = end.max(terminal);
                    release = Some(terminal);
                    label
                }
                _ => return Err("policy"),
            };
            require(
                groups.prefetched_bytes(ALPHA) == grants * FILL
                    && link.held_bytes() == i.held_kib * KIB + live.len() as u64 * FILL,
                "conservation",
            )?;
            for replica in &replicas {
                require(
                    groups
                        .status(&replica.lease, now)
                        .map_err(|_| "group_status")?
                        .free_slots
                        == 2,
                    "compute",
                )?;
            }
            rows.push(json!({"phase":phase,"at_ms":now,"group":group,"room_kib":window.room_bytes/KIB,
                "credit_kib":credit/KIB,"budget_kib":budget/KIB,"outcome":outcome,"release_ms":release}));
        }
        for held in live {
            held.drain(&mut groups)?;
        }
        require(
            link.held_bytes() == i.held_kib * KIB
                && groups.prefetched_bytes(ALPHA) == grants * FILL,
            "exit",
        )?;
        Ok(
            json!({"schema":"tachy.token.window.v1","synthetic":true,"source":"admission-replay",
            "execution_allowed":false,"resource_lease":false,"inputs":i,"rows":rows,
            "totals":{"grants":grants,"cancelled":cancelled,"deferred":TASKS as u64-grants,
                "charged_kib":groups.prefetched_bytes(ALPHA)/KIB,"peak_held_kib":peak/KIB,
                "final_held_kib":link.held_bytes()/KIB,"end_ms":end,
                "required_kib_s":48_000u64.div_ceil(i.gap_ms),"available_kib_s":net*1000,
                "rate_fit":net*i.gap_ms>=48}}),
        )
    }
}
