//! Independent Host runs under one fixed arrival trace. Stream measures
//! speculative work only. Batch also runs all deferred work on demand.
//! The synthetic event clock is local to a run. No sleeps or external I/O.
pub(crate) mod batch;
mod host;
mod selection;

use super::{BLOCKS, PAGE, TOKENS, input, page, require};
use crate::{
    Checked,
    scenario::{ALPHA, BYTES, Context, MODEL, Replica, SCOPE, TOKENIZER, manifest, simulated},
};
use host::Active;
use loom_core::{
    deployment::{CellGroups, PreparationTicket, StageExit},
    preparation::{Request as Demand, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cell::OnceCell, collections::BTreeSet};
use tachy_exec::binding::host_load::stage::{Egress, PrefetchRate, PrefetchWake};
use warp_core::member::{Phase, stage::LocalMember};

const KIB: u64 = 1024;
const FILL: u64 = BYTES * 4;
const N: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    token_stream: Inputs,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Case {
    Normal,
    Gap,
    Cancel,
    Corrupt,
    Rebound,
    Late,
    Cut,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    case: Case,
    gap_ms: u64,
    lead_ms: u64,
    net_kib_ms: u64,
    held_kib: u64,
    root_kib: u64,
    // Even absence of a quote must be explicit.
    #[serde(deserialize_with = "Option::deserialize")]
    price_fen_gib: Option<u64>,
}

#[derive(Default, Serialize)]
struct Handoff {
    group: &'static str,
    slot_ms: u64,
    admit_ms: u64,
    predicted_ms: u64,
    visible_ms: [Option<u64>; 4],
    start_ms: Option<u64>,
    release_ms: u64,
    e_groups: usize,
    f_groups: usize,
    index_groups: usize,
    guard_calls: usize,
    readers: usize,
    input_tokens: u64,
    tokens: Vec<u8>,
    copy_kib: u64,
    unread_kib: u64,
}

#[derive(Default, Serialize)]
struct Row {
    phase: u64,
    arrival_ms: u64,
    checks: Vec<Value>,
    outcome: &'static str,
    handoff: Option<Handoff>,
}

impl Request {
    pub fn run(self) -> Checked<Value> {
        let p = self.token_stream;
        if !(1..=120).contains(&p.gap_ms)
            || !(1..=160).contains(&p.lead_ms)
            || p.net_kib_ms > 4
            || p.held_kib > 144
            || p.root_kib > 384
            || p.price_fen_gib.is_some_and(|v| v > 1000)
        {
            return Err("input");
        }
        let once = run(&p, Mode::Stream(false))?;
        let queued = run(&p, Mode::Stream(true))?;
        Ok(
            json!({"schema":"tachy.token.stream.v1","source":"host-stream","inputs":p,
            "synthetic":true,"resource_lease":false,"execution_allowed":false,
            "once":once,"queued":queued}),
        )
    }
}

#[derive(Default, Serialize)]
struct Work {
    published_shards: usize,
    previews: usize,
    full_plans: usize,
    // Counterfactual checks of the same FIFO head, both boundaries included.
    poll_checks: u64,
    #[serde(skip)]
    expansion: batch::Expansion,
}

// An authority change interrupts both kinds of wait. It never advances
// a future arrival or short-circuits a final drain.
#[derive(PartialEq, Eq)]
enum Wait {
    Clock,
    Credit,
    Release,
}

// Events are delivery facts. A predicted ETA cannot free capacity.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Visible(usize),
    Dispatch,
    TryDrain,
    Release,
}

type Events = BTreeSet<(u64, Event, usize)>;

#[derive(Clone, Copy)]
enum Mode {
    Stream(bool),
    Batch(batch::Strategy, u64, bool),
}

struct Run<'a> {
    mode: Mode,
    p: &'a Inputs,
    ctx: &'a Context,
    replicas: &'a [Replica; 2],
    groups: CellGroups,
    members: [Vec<LocalMember>; 2],
    link: &'a Egress,
    storage: &'a [OnceCell<Vec<page::Page>>; N],
    rows: [Row; N],
    live: [Option<Active<'a>>; N],
    events: Events,
    now: u64,
    cut: Option<u64>,
    peak: u64,
    work: Work,
}

fn workers(r: &Replica) -> Checked<Vec<LocalMember>> {
    let m = r.lease.manifest();
    m.members
        .iter()
        .map(|&placement| {
            let mut member = LocalMember::new(m.clone(), placement).map_err(|_| "member")?;
            require(
                member.prepare(0) == Ok(Phase::Prepared) && member.activate(0) == Ok(Phase::Active),
                "activation",
            )?;
            Ok(member)
        })
        .collect()
}

fn run(p: &Inputs, mode: Mode) -> Checked<Value> {
    let ctx = Context::new()?;
    let a = manifest(1);
    let b = manifest(2);
    let mut groups = CellGroups::new(1, 1, &[&a.members[..], &b.members[..]].concat())
        .map_err(|_| "inventory")?;
    let replicas = [
        Replica::new(simulated(&mut groups, a)?, 0),
        Replica::new(simulated(&mut groups, b)?, 0).with_tails([8, 8, 8, 10]),
    ];
    let (reserve, protected) = match mode {
        Mode::Stream(_) => (16 * KIB, KIB),
        Mode::Batch(..) => (FILL, 0),
    };
    let link = Egress::paced(
        "uplink",
        160 * KIB,
        p.held_kib * KIB,
        reserve,
        PrefetchRate {
            bytes_per_ms: p.net_kib_ms * KIB + protected,
            protected_per_ms: protected,
            burst_bytes: FILL,
            now_ms: 0,
        },
    )
    .map_err(|_| "path")?;
    let storage = std::array::from_fn(|_| OnceCell::new());
    let mut runner = Run {
        mode,
        p,
        ctx: &ctx,
        replicas: &replicas,
        groups,
        members: [workers(&replicas[0])?, workers(&replicas[1])?],
        link: &link,
        storage: &storage,
        rows: std::array::from_fn(|j| Row {
            phase: j as u64 + 1,
            arrival_ms: j as u64 * p.gap_ms,
            ..Row::default()
        }),
        live: std::array::from_fn(|_| None),
        events: BTreeSet::new(),
        now: 0,
        cut: None,
        peak: link.held_bytes(),
        work: Work::default(),
    };
    match mode {
        Mode::Stream(retry) => runner.schedule(retry)?,
        Mode::Batch(strategy, ..) => runner.schedule_batch(strategy)?,
    }
    runner.advance(u64::MAX, Wait::Clock)?;
    runner.finish()
}

impl Run<'_> {
    fn audit(&mut self) -> Checked<()> {
        let granted = self
            .rows
            .iter()
            .filter(|r| {
                r.handoff
                    .as_ref()
                    .is_some_and(|h| h.admit_ms < r.arrival_ms + self.p.lead_ms)
            })
            .count() as u64;
        let limit = if matches!(self.mode, Mode::Batch(..)) {
            160
        } else {
            144
        };
        let mut held = [0, 0];
        let mut slots = [0, 0];
        for (j, item) in self.live.iter().enumerate() {
            if let Some(x) = item {
                held[x.group] += 1;
                slots[x.group] += u32::from(
                    self.rows[j]
                        .handoff
                        .as_ref()
                        .ok_or("missing")?
                        .start_ms
                        .is_some(),
                );
            }
        }
        require(
            self.groups.prefetched_bytes(ALPHA) == granted * FILL
                && self.link.held_bytes()
                    == self.p.held_kib * KIB + (held[0] + held[1]) as u64 * FILL
                && self.link.held_bytes() <= limit * KIB,
            "ledger",
        )?;
        self.peak = self.peak.max(self.link.held_bytes());
        for (i, r) in self.replicas.iter().enumerate() {
            let status = self
                .groups
                .status(&r.lease, self.now)
                .map_err(|_| "status")?;
            require(
                self.members[i].iter().all(|m| m.occupied() == held[i])
                    && status.ready
                    && status.free_slots + slots[i] == 2,
                "group_balance",
            )?;
        }
        Ok(())
    }

    fn advance(&mut self, until: u64, wait: Wait) -> Checked<()> {
        let mut stop = until;
        while let Some(&(now, event, j)) = self.events.first() {
            if now > stop {
                break;
            }
            require(self.now <= now, "clock")?;
            self.events.pop_first();
            self.now = now;
            let active = self.live[j].as_mut().ok_or("inactive")?;
            let members = &mut self.members[active.group];
            let row = &mut self.rows[j];
            let hand = row.handoff.as_mut().ok_or("no_start")?;
            match event {
                Event::Visible(k) => active.complete(k, &mut self.groups, members, hand, now)?,
                Event::Dispatch => {
                    if j == 0 && self.p.case == Case::Cut {
                        self.cut = Some(now);
                        if wait != Wait::Clock {
                            stop = now;
                        }
                    }
                    row.outcome = active.dispatch(
                        self.ctx,
                        &mut self.groups,
                        members,
                        hand,
                        now,
                        self.cut.is_some(),
                    )?;
                }
                Event::TryDrain => active.try_drain(&mut self.groups, members, now)?,
                Event::Release => {
                    active.release(&mut self.groups, members, hand, now)?;
                    self.live[j] = None;
                    // Finish all other events at the same instant first.
                    if wait == Wait::Release {
                        stop = now;
                    }
                }
            }
            self.audit()?;
        }
        if stop != u64::MAX {
            self.now = stop;
        }
        Ok(())
    }

    fn finish(mut self) -> Checked<Value> {
        self.audit()?;
        require(
            self.live.iter().all(Option::is_none) && self.events.is_empty(),
            "undrained",
        )?;
        for (members, r) in self.members.iter_mut().zip(self.replicas) {
            let lease = &r.lease;
            self.groups.fence(lease).map_err(|_| "stop_group")?;
            for (m, &member) in members.iter_mut().zip(&lease.manifest().members) {
                m.fence();
                require(
                    m.release(true, self.now) == Ok(Phase::Released),
                    "worker_exit",
                )?;
                let proof = lease.cleanup(warp_core::member::Cleanup {
                    member,
                    stopped: true,
                    transfers_done: true,
                    readers_gone: true,
                    devices_returned: true,
                });
                self.groups.release(lease, proof).map_err(|_| "return")?;
            }
            let status = self.groups.status(lease, self.now).map_err(|_| "retired")?;
            require(
                !status.ready && status.held_devices == 0 && status.pending_devices == 0,
                "return_balance",
            )?;
        }
        let hands: Vec<_> = self
            .rows
            .iter()
            .filter_map(|r| r.handoff.as_ref())
            .collect();
        if let Mode::Batch(_, target, expand) = self.mode {
            let mut result = self.batch_result(&hands, target)?;
            if expand {
                let work = &self.work.expansion;
                require(
                    work.matched == N
                        && work.groups == hands.iter().map(|h| h.f_groups).sum::<usize>()
                        && work.reference_shards == 4 * work.groups
                        && work.planned_shards == 4 * N
                        && self.work.published_shards == 8 * N,
                    "expansion",
                )?;
                result["work"] = json!(work);
                result["work"]["published_shards"] = json!(self.work.published_shards);
            }
            return Ok(result);
        }
        let checks = self.rows.iter().map(|r| r.checks.len()).sum::<usize>();
        let starts = hands.iter().filter(|h| h.start_ms.is_some()).count();
        let copied = hands.iter().map(|h| h.copy_kib).sum::<u64>();
        let unread = hands.iter().map(|h| h.unread_kib).sum::<u64>();
        let readers = hands.iter().map(|h| h.readers).sum::<usize>();
        let input = hands.iter().map(|h| h.input_tokens).sum::<u64>();
        let output = hands.iter().map(|h| h.tokens.len()).sum::<usize>();
        let quote = |kib: u64| {
            self.p
                .price_fen_gib
                .map(|price| (price * kib * 10_000_000 + (1 << 19)) >> 20)
        };
        Ok(
            json!({"rows":self.rows,"cut_ms":self.cut,"work":self.work,"totals":{
                "checks":checks,"grants":hands.len(),"starts":starts,"deferred":N-hands.len(),
                "charged_kib":self.groups.prefetched_bytes(ALPHA)/KIB,
                "copy_kib":copied,"unread_kib":unread,"readers":readers,
                "input_tokens":input,"output_tokens":output,"peak_held_kib":self.peak/KIB,
                "final_held_kib":self.link.held_bytes()/KIB,"end_ms":self.now,
                "copy_nano":quote(copied),"unread_nano":quote(unread)
            }}),
        )
    }
}
