//! Only head-of-line work examines the shared account. A wait carries no
//! right to choose the old destination or to use its previous balance.
use super::*;
use loom_core::preparation::{
    Frame, FrameKind, IndexState, Policy, PreparedCandidates, ReadinessIndex, Reason, SupplyWindow,
};
use tachy_exec::binding::host_load::stage::PrefetchWindow;

enum Projection<'a> {
    Ordinary(ReadinessIndex<'a>),
    Detailed(PreparedCandidates<'a>),
}

struct Board<'a> {
    demand: Demand<'a>,
    nominations: [Target<'a>; 2],
    index: Projection<'a>,
}

impl<'a> Board<'a> {
    // This frame is local to one arrival. It may be constructed independently
    // while an older phase waits. No group or path is borrowed for the wait.
    fn new(run: &mut Run<'a>, j: usize) -> Checked<Self> {
        let row = &run.rows[j];
        let at = row.arrival_ms;
        let gate = at + run.p.lead_ms;
        let mut demand = run.ctx.request();
        demand.stage.phase = row.phase;
        demand.root_prefetch_bytes = run.p.root_kib * KIB;
        let nominations = std::array::from_fn(|i| {
            let rate = run.p.net_kib_ms.max(1) * KIB;
            let (slot, expires) = match run.mode {
                Mode::Stream(_) => (gate + 12 * i as u64, gate),
                Mode::Batch(..) => (gate, at + 2001),
            };
            let mut t = run.replicas[i].target(run.ctx, slot, rate, FILL, true);
            if let Some(h) = t.hint.as_mut() {
                h.observed_ms = at;
                h.expires_ms = expires;
            }
            t
        });
        let [a, b] = nominations;
        let hints = [a.hint.ok_or("observation")?, b.hint.ok_or("observation")?];
        let full = Frame {
            stage: demand.stage,
            kind: FrameKind::Full,
            sequence: 1,
            hints: &hints,
        };
        let (index, n) = if matches!(run.mode, Mode::Batch(_, _, true)) {
            let mut p = PreparedCandidates::new(demand, &nominations).map_err(|_| "nominations")?;
            require(p.publish(full, at) == Ok(IndexState::Live), "frame")?;
            let n = p.prepared_shards();
            (Projection::Detailed(p), n)
        } else {
            let mut index = ReadinessIndex::new(demand, &nominations).map_err(|_| "nominations")?;
            require(index.publish(full, at) == Ok(IndexState::Live), "frame")?;
            let n = index.prepared_shards();
            if run.p.case == Case::Gap && j == 0 {
                let skipped = Frame {
                    stage: demand.stage,
                    kind: FrameKind::Next,
                    sequence: 3,
                    hints: &hints,
                };
                require(index.publish(skipped, at) == Ok(IndexState::Gap), "gap")?;
            }
            (Projection::Ordinary(index), n)
        };
        require(n == 8, "frame")?;
        run.work.published_shards += n;
        Ok(Self {
            demand,
            nominations,
            index,
        })
    }

    fn supply(&self, window: PrefetchWindow, now: u64) -> [SupplyWindow<'a>; 2] {
        self.nominations.map(|t| SupplyWindow {
            scope: SCOPE,
            demand: self.demand.demand,
            lease: t.lease,
            environment_epoch: self.demand.operation.environment_epoch,
            revision: self.demand.revision,
            registration: self.demand.registration,
            observed_ms: now,
            expires_ms: now + 1,
            room_bytes: window.room_bytes,
            credit_bytes: window.credit_bytes,
        })
    }

    fn launch(&mut self, run: &mut Run<'a>, j: usize, window: PrefetchWindow) -> Checked<()> {
        let now = run.now;
        let supply = self.supply(window, now);
        let targets: [Target<'a>; 2] =
            std::array::from_fn(|i| self.nominations[i].with_supply(supply[i]));
        let scheduler = &run.ctx.scheduler;
        run.work.previews += 1;
        let p = match &mut self.index {
            Projection::Ordinary(board) => {
                board.preview_with_supply(scheduler, &mut run.groups, now, &supply)
            }
            Projection::Detailed(board) => {
                board.preview_with_supply(scheduler, &mut run.groups, now, &supply)
            }
        }
        .map_err(|_| "preview")?;
        // Two references use exactly the same clock and online authority.
        // Only an adaptive Plan may enter begin_preparation.
        run.work.full_plans += 1;
        let e = scheduler
            .plan_data(
                &mut run.groups,
                self.demand,
                &targets,
                Policy::EarliestWithOverlap,
                now,
            )
            .map_err(|_| "compare")?;
        run.work.full_plans += 1;
        let f = scheduler
            .plan_data(
                &mut run.groups,
                self.demand,
                &targets,
                Policy::Adaptive,
                now,
            )
            .map_err(|_| "plan")?;
        let fc = f.forecast();
        let early = now < run.rows[j].arrival_ms + run.p.lead_ms;
        let (reason, expected, balance) = if early {
            (Reason::Overlap, [BYTES; 4], Some(0))
        } else {
            require(matches!(run.mode, Mode::Batch(..)), "late_prefetch")?;
            (Reason::NoOverlap, [0; 4], window.credit_bytes)
        };
        require(
            f.target() == e.target()
                && e.forecast().start_ms == fc.start_ms
                && e.forecast().visible_ms == fc.visible_ms
                && e.prefetch_bytes() == f.prefetch_bytes()
                && p.target == f.target()
                && p.reason == reason
                && p.reason == fc.reason
                && p.slot_ms == fc.slot_ms
                && p.start_ms == fc.start_ms
                && p.extra_ms == fc.extra_ms
                && p.copy_bytes == Some(FILL)
                && p.copy_bytes == fc.copy_bytes
                && p.evaluated == fc.evaluated
                && f.prefetch_bytes() == expected,
            "ranking",
        )?;
        let (i, name) = match f.target() {
            "G1" => (0, "G1"),
            "G2" => (1, "G2"),
            _ => return Err("destination"),
        };
        let mut hand = Handoff {
            group: name,
            slot_ms: fc.slot_ms,
            admit_ms: now,
            predicted_ms: fc.start_ms.ok_or("prediction")?,
            e_groups: e.forecast().evaluated,
            f_groups: fc.evaluated,
            index_groups: p.evaluated,
            ..Handoff::default()
        };
        // A new live decision, never an upgrade of p. The reference F and
        // the candidate F share no debit or ticket. Submit exactly one.
        let decision = match &mut self.index {
            Projection::Ordinary(_) => f,
            Projection::Detailed(board) => {
                let plan = scheduler
                    .plan_published(&mut run.groups, board, &supply, now)
                    .map_err(|_| "publish")?;
                require(plan.same_decision(&f), "decision")?;
                let work = &mut run.work.expansion;
                work.groups += plan.forecast().evaluated;
                work.reference_shards += f.expanded_shards();
                work.planned_shards += plan.expanded_shards();
                work.matched += 1;
                plan
            }
        };
        let (ticket, fresh) = run
            .groups
            .begin_preparation(decision, now)
            .map_err(|_| "begin")?;
        require(fresh, "repeat")?;
        let target = targets[i];
        let intent = run
            .groups
            .preparation_intent(&ticket, scheduler, self.demand, &target, now)
            .map_err(|_| "intent")?;
        require(
            intent.prefetch_bytes == expected && intent.needed_ms == hand.slot_ms,
            "bounds",
        )?;
        let pages = page::stage_pages(&intent, run.rows[j].phase, i as u64 + 1)?;
        run.storage[j].set(pages).map_err(|_| "reuse")?;
        let active = Active::open(run, j, target, ticket, self.demand, &mut hand)?;
        require(
            run.link
                .prefetch_window(now)
                .map_err(|_| "debit")?
                .credit_bytes
                == balance,
            "credit",
        )?;
        run.live[j] = Some(active);
        run.rows[j].handoff = Some(hand);
        run.audit()
    }
}

impl<'a> Run<'a> {
    pub(super) fn schedule(&mut self, retry: bool) -> Checked<()> {
        // Only the published arrival trace and static hints are known here.
        // No balance, dynamic authorization or future completion is captured.
        let boards = (0..N)
            .map(|j| Board::new(self, j))
            .collect::<Checked<Vec<_>>>()?;
        for (j, board) in boards.into_iter().enumerate() {
            let head = self.now.max(self.rows[j].arrival_ms);
            self.advance(head, Wait::Clock)?;
            self.decide(j, retry, board)?;
            self.work.poll_checks += self.now - head + 1;
        }
        Ok(())
    }

    fn decide(&mut self, j: usize, retry: bool, mut board: Board<'a>) -> Checked<()> {
        let arrival = self.rows[j].arrival_ms;
        let gate = arrival + self.p.lead_ms;
        loop {
            let now = self.now;
            let charged = self.groups.prefetched_bytes(ALPHA);
            let budget = if self.cut.is_some() {
                0
            } else {
                self.p.root_kib * KIB - charged
            };
            let (window, wake) = self.link.prefetch_status(now, FILL).map_err(|_| "window")?;
            let reason = if now >= gate {
                "deadline"
            } else if let Projection::Ordinary(index) = &mut board.index
                && index.state() == IndexState::Gap
            {
                self.work.previews += 1;
                let p = index
                    .preview(&self.ctx.scheduler, &mut self.groups, now)
                    .map_err(|_| "gap")?;
                require(p.reason == Reason::Stale && p.copy_bytes.is_none(), "stale")?;
                "gap"
            } else if budget < FILL {
                "budget"
            } else {
                match wake {
                    PrefetchWake::Ready => "ready",
                    PrefetchWake::CreditAt(_) => "rate",
                    PrefetchWake::Release => "space",
                    PrefetchWake::Unavailable => "protected",
                }
            };
            let credit = window.credit_bytes.ok_or("rate")?;
            self.rows[j].checks.push(
                json!({"at_ms":now,"reason":reason,"room_kib":window.room_bytes/KIB,
                "credit_kib":credit/KIB,"budget_kib":budget/KIB}),
            );
            if reason == "ready" {
                return board.launch(self, j, window);
            }
            // Both groups require a full batch on this one account. Ranking
            // either group while the account is blocked cannot help. This
            // shortcut would not hold for partially resident candidates.
            if retry && matches!(reason, "space" | "rate") {
                match wake {
                    PrefetchWake::CreditAt(next) => self.advance(next.min(gate), Wait::Credit)?,
                    PrefetchWake::Release if self.live.iter().any(Option::is_some) => {
                        self.advance(gate, Wait::Release)?
                    }
                    _ => {
                        self.rows[j].outcome = reason;
                        return Ok(());
                    }
                }
                require(self.now > now, "stalled")?;
                continue;
            }
            self.rows[j].outcome = reason;
            return Ok(());
        }
    }
}

impl<'a> Run<'a> {
    /// One non-preemptible wire. Overdue requests own its next opening.
    /// Every wake starts from current authority and live physical occupancy.
    pub(super) fn schedule_batch(&mut self, policy: batch::Strategy) -> Checked<()> {
        use batch::Strategy;
        let mut boards = (0..N)
            .map(|j| Board::new(self, j))
            .collect::<Checked<Vec<_>>>()?;
        while let Some(head) = self.rows.iter().position(|r| r.handoff.is_none()) {
            let arrival = self.rows[head].arrival_ms;
            if self.now < arrival {
                self.advance(arrival, Wait::Clock)?;
            }
            let now = self.now;
            let gate = arrival + self.p.lead_ms;
            let (window, wake) = self.link.prefetch_status(now, FILL).map_err(|_| "window")?;
            let pick = if now >= gate {
                (self.link.held_bytes() + FILL <= 160 * KIB).then_some(head)
            } else if !matches!(wake, PrefetchWake::Ready)
                || self.groups.prefetched_bytes(ALPHA) + FILL > self.p.root_kib * KIB
            {
                None
            } else {
                match policy {
                    Strategy::Demand => None,
                    Strategy::Once => self
                        .rows
                        .iter()
                        .position(|r| r.handoff.is_none() && r.arrival_ms == now),
                    Strategy::Queued => Some(head),
                }
            };
            if let Some(j) = pick {
                boards[j].launch(self, j, window)?;
                self.advance(now + self.wire_ms(), Wait::Clock)?;
                continue;
            }
            // Transmission of a whole batch always replenishes an entire
            // burst, even if it is sent on demand. There is no rate timer
            // while idle. A release event must actually drain to free space.
            require(!matches!(wake, PrefetchWake::CreditAt(_)), "wire_rate")?;
            let release = self
                .events
                .iter()
                .find(|(_, e, _)| *e == Event::Release)
                .map(|v| v.0);
            let next_arrival = self
                .rows
                .iter()
                .find(|r| r.arrival_ms > now)
                .map(|r| r.arrival_ms);
            let next = [release, next_arrival, Some(gate)]
                .into_iter()
                .flatten()
                .filter(|t| *t > now)
                .min()
                .ok_or("no_event")?;
            self.advance(next, Wait::Clock)?;
        }
        Ok(())
    }
}
