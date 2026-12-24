//! Each live attempt retains its original twelve allocations, four member
//! tickets and the shared Exec account, including during cancellation.
use super::*;
use loom_core::deployment::{Dispatch, Reject, ShardReceipt};
use tachy_connector_core::buffer::host::{
    HostBuffer, HostError, HostReader, HostTicket,
    targets::{HostSlot, HostTarget, HostTargets},
};
use tachy_exec::binding::host_load::{Acceptance, DrainEvidence, stage::HostStage};
use tachy_infer_contracts::usage::{Attempt, Counts, RankReceipt, ReferenceCache, measure};
use warp_core::member::{
    MemberError,
    stage::{LocalReader, StageKey, StageTicket},
};

pub(super) struct Active<'a> {
    pub(super) group: usize,
    case: Case,
    target: Target<'a>,
    demand: Demand<'a>,
    ticket: PreparationTicket,
    pages: &'a [page::Page],
    stage: HostStage<'a>,
    manifest: HostTargets<'a>,
    buffers: Vec<HostBuffer>,
    tickets: Vec<HostTicket<'a>>,
    members: Vec<StageTicket>,
    pins: Vec<LocalReader>,
    readers: Vec<HostReader>,
    counts: Counts,
}

impl<'a> Active<'a> {
    pub(super) fn open(
        run: &mut Run<'a>,
        j: usize,
        target: Target<'a>,
        ticket: PreparationTicket,
        demand: Demand<'a>,
        h: &mut Handoff,
    ) -> Checked<Self> {
        let now = run.now;
        let group = target.lease.manifest().group as usize - 1;
        let case = if j == 0 { run.p.case } else { Case::Normal };
        let pages = run.storage[j].get().ok_or("no_pages")?.as_slice();
        let grants = pages
            .iter()
            .map(|p| HostTarget {
                rank: p.rank,
                grant: p.grant(),
            })
            .collect::<Vec<_>>();
        let manifest = HostTargets::new(&grants, 4, &BLOCKS, 16, TOKENS).map_err(|_| "targets")?;
        let mut buffers = pages
            .iter()
            .map(|p| HostBuffer::new(&p.attempt.target.buffer_handle, vec![0; PAGE as usize]))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "buffer")?;
        let tickets = buffers
            .iter_mut()
            .zip(pages)
            .map(|(b, p)| b.begin(&p.request, &p.grant(), &p.expected, now))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "host_ticket")?;
        let key = StageKey {
            tenant: SCOPE.tenant_id,
            project: SCOPE.project_id,
            run: &demand.demand.run_id,
            epoch: demand.stage.epoch,
            attempt: demand.stage.attempt,
            phase: demand.stage.phase,
            registration: demand.registration,
        };
        let members = run.members[group]
            .iter_mut()
            .map(|m| m.begin(key, now))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "warp_begin")?;
        let stage = if ticket.prefetch_bytes() == [0; 4] {
            let specs = super::super::window::loads(pages, run.link, now);
            HostStage::begin(&specs, 4, now).map_err(|_| "on_demand")?
        } else {
            super::super::window::prefetch(
                pages,
                run.link,
                now,
                &mut run.groups,
                &ticket,
                demand.stage,
            )?
        };
        // Generate completion events independently of the forecast. A
        // scheduled event still has to pass each owner's live acceptance.
        let tails = if group == 0 {
            [18, 16, 24, 52]
        } else {
            [8, 8, 8, 10]
        };
        let mut check = target.slot_ms;
        for (k, tail) in tails.into_iter().enumerate() {
            let at = now + ((k as u64 + 1) * BYTES).div_ceil(run.p.net_kib_ms * KIB) + tail;
            run.events.insert((at, Event::Visible(k), j));
            check = check.max(at);
        }
        require(h.predicted_ms == check, "forecast_drift")?;
        run.events.insert((check, Event::Dispatch, j));
        let release = if case == Case::Late {
            run.events.insert((check + 8, Event::TryDrain, j));
            check + 72
        } else {
            check + 8
        };
        run.events.insert((release, Event::Release, j));
        Ok(Self {
            group,
            case,
            target,
            ticket,
            demand,
            pages,
            manifest,
            buffers,
            tickets,
            stage,
            members,
            pins: Vec::new(),
            readers: Vec::new(),
            counts: Counts {
                logical_input: 0,
                exact_reuse: Some(0),
                prefill: Some(0),
                output: 0,
            },
        })
    }

    pub(super) fn complete(
        &mut self,
        k: usize,
        groups: &mut CellGroups,
        members: &mut [LocalMember],
        h: &mut Handoff,
        now: u64,
    ) -> Checked<()> {
        let mut complete = true;
        for i in 3 * k..3 * k + 3 {
            let p = &self.pages[i];
            let mut slot = HostSlot {
                slot: &mut self.buffers[i],
                ticket: &self.tickets[i],
                current: p.grant(),
            };
            let damaged = self.case == Case::Corrupt && i == 11;
            let ev = match p.evidence(now, &mut slot, damaged) {
                Err(HostError::DataMismatch) if damaged => {
                    complete = false;
                    continue;
                }
                Ok(ev) if !damaged => ev,
                _ => return Err("page_copy"),
            };
            require(
                self.stage.accept(&p.authority(), &ev, now) == Ok(Acceptance::Accepted),
                "exec_accept",
            )?;
        }
        let m = &mut members[k];
        let registration = self.demand.registration;
        if complete {
            require(
                m.visible(&self.members[k], registration, now) == Ok(true),
                "member_ack",
            )?;
            let receipt = ShardReceipt {
                member: self.target.shards[k].member,
                revision: self.demand.revision,
                registration,
                bytes: BYTES,
                consumer_visible: true,
                integrity_verified: true,
            };
            require(
                groups.mark_visible(&self.ticket, receipt, now) == Ok(true),
                "visible",
            )?;
            h.visible_ms[k] = Some(now);
        } else {
            m.transfer_done(&self.members[k], registration, now)
                .map_err(|_| "member_failed")?;
        }
        require(
            self.stage.complete_shards() as usize == h.visible_ms.iter().flatten().count(),
            "partial",
        )
    }

    fn attempt(&self) -> Attempt<'static> {
        Attempt {
            cell: "C1",
            group: if self.group == 0 { "G1" } else { "G2" },
            generation: self.target.lease.manifest().generation,
            tenant: SCOPE.tenant_id,
            project: SCOPE.project_id,
            run: "T001",
            epoch: self.demand.stage.epoch,
            attempt: self.demand.stage.attempt,
            stage: self.demand.stage.phase,
            revision: self.demand.revision,
            model: MODEL,
            tokenizer: TOKENIZER,
            instance: if self.group == 0 { "host-1" } else { "host-2" },
            ranks: 4,
        }
    }

    fn exit(&self, readers_gone: bool) -> StageExit {
        StageExit {
            stage: self.demand.stage,
            stopped: true,
            transfers_done: true,
            readers_gone,
        }
    }

    pub(super) fn dispatch(
        &mut self,
        ctx: &Context,
        groups: &mut CellGroups,
        members: &mut [LocalMember],
        h: &mut Handoff,
        now: u64,
        cut: bool,
    ) -> Checked<&'static str> {
        let authorities = self
            .pages
            .iter()
            .map(page::Page::authority)
            .collect::<Vec<_>>();
        let prep = self
            .stage
            .prepare(&authorities, h.slot_ms, now)
            .map_err(|_| "prepare")?;
        let mut demand = self.demand;
        if cut {
            demand.root_prefetch_bytes = 0;
        }
        if self.case == Case::Corrupt {
            require(
                prep.is_none() && self.stage.complete_shards() == 3,
                "corrupt_ready",
            )?;
        } else {
            let ready = prep.ok_or("missing_ready")?;
            require(
                ready.start_ms == now
                    && ready.data_ready_ms
                        == h.visible_ms
                            .iter()
                            .flatten()
                            .copied()
                            .max()
                            .ok_or("no_evidence")?,
                "actual_ready",
            )?;
        }
        if self.case == Case::Cancel {
            groups
                .cancel_preparation(&self.ticket, now)
                .map_err(|_| "cancel")?;
        }
        let mut slots = self
            .buffers
            .iter_mut()
            .zip(&self.tickets)
            .zip(self.pages)
            .map(|((slot, ticket), p)| HostSlot {
                slot,
                ticket,
                current: p.grant(),
            })
            .collect::<Vec<_>>();
        if self.case == Case::Rebound {
            slots[11].current.registration_generation += 1;
        }
        let result = groups.dispatch_with_data(
            &self.ticket,
            &ctx.scheduler,
            demand,
            &self.target,
            now,
            |intent| {
                h.guard_calls += 1;
                if intent.stage != demand.stage
                    || intent.demand != demand.demand
                    || intent.registration != 2
                    || intent.revision != 2
                    || intent.target != self.target.lease.manifest()
                    || intent.needed_ms != now
                    || intent.required_bytes != [BYTES; 4]
                    || intent.prefetch_bytes != self.ticket.prefetch_bytes()
                {
                    return Err(Reject::Stale);
                }
                self.manifest
                    .pin_read(&mut slots, now)
                    .map_err(|e| match e {
                        HostError::InvalidBinding => Reject::Conflict,
                        _ => Reject::Incomplete,
                    })
            },
        );
        let stopped = match (self.case, cut, result) {
            (_, true, Err(Reject::Stale)) => "cut",
            (Case::Cancel, false, Err(Reject::Stale)) => "cancel",
            (Case::Corrupt, false, Ok((Dispatch::Waiting, None))) => "corrupt",
            (Case::Rebound, false, Err(Reject::Conflict)) => "rebound",
            (
                Case::Normal | Case::Late,
                false,
                Ok((
                    Dispatch::Start {
                        start_ms,
                        data_ready_ms,
                        extra_ms,
                    },
                    Some(pin),
                )),
            ) => {
                let ready = prep.ok_or("no_ready")?;
                require(
                    (data_ready_ms, start_ms, extra_ms)
                        == (ready.data_ready_ms, now, ready.blocked_ms),
                    "dispatch",
                )?;
                self.readers = pin.read_all(now).map_err(|_| "read")?;
                require(
                    self.readers.len() == 12 && h.guard_calls == 1,
                    "partial_read",
                )?;
                for (member, ticket) in members.iter_mut().zip(&self.members) {
                    self.pins
                        .push(member.consume(ticket, now).map_err(|_| "consume")?);
                }
                let prompt = input::collect(
                    self.pages
                        .iter()
                        .zip(&self.readers)
                        .map(|(p, r)| (p.rank, p.block, r.bytes())),
                )?;
                let key = self.attempt();
                let out = ReferenceCache::prepare(&key, &[])
                    .and_then(|x| x.execute(&key, &prompt, 3))
                    .map_err(|_| "inference")?;
                require(
                    out.tokens == [87, 131, 218]
                        && out.counts.logical_input == 45
                        && out.counts.output == 3,
                    "tokens",
                )?;
                self.counts = out.counts;
                h.tokens = out.tokens;
                h.start_ms = Some(start_ms);
                require(
                    groups.dispatch_with_data(
                        &self.ticket,
                        &ctx.scheduler,
                        demand,
                        &self.target,
                        now,
                        |_| Err::<(), _>(Reject::Conflict),
                    ) == Ok((Dispatch::AlreadyStarted, None)),
                    "replay",
                )?;
                return Ok("started");
            }
            _ => return Err("dispatch_violation"),
        };
        require(
            h.guard_calls == usize::from(self.case == Case::Rebound),
            "guard_calls",
        )?;
        groups
            .cancel_preparation(&self.ticket, now)
            .map_err(|_| "stop")?;
        self.stage.cancel();
        for (m, key) in members.iter_mut().zip(&self.members) {
            m.cancel(key, now).map_err(|_| "member_cancel")?;
        }
        for (n, (b, t)) in self.buffers.iter_mut().zip(&self.tickets).enumerate() {
            let closed = n == 11 && matches!(self.case, Case::Corrupt | Case::Rebound);
            require(
                b.cancel(t)
                    == if closed {
                        Err(HostError::Terminal)
                    } else {
                        Ok(())
                    },
                "cancel_page",
            )?;
        }
        Ok(stopped)
    }

    pub(super) fn try_drain(
        &mut self,
        groups: &mut CellGroups,
        members: &mut [LocalMember],
        now: u64,
    ) -> Checked<()> {
        require(
            self.readers.len() == 12
                && self.pins.len() == 4
                && self.buffers[11].release(&self.tickets[11]) == Err(HostError::StillInUse)
                && members[3].finish(&self.members[3], now) == Err(MemberError::CleanupPending)
                && groups.drain_preparation(&self.ticket, self.exit(false))
                    == Err(Reject::Incomplete)
                && self.stage.release(&DrainEvidence {
                    key: self.pages[11].attempt.clone(),
                    transfer_stopped: true,
                    consumers_exited: false,
                }) == Err(tachy_exec::binding::host_load::Reject::StillInUse),
            "early_return",
        )
    }

    pub(super) fn release(
        &mut self,
        groups: &mut CellGroups,
        members: &mut [LocalMember],
        h: &mut Handoff,
        now: u64,
    ) -> Checked<()> {
        self.readers.clear();
        self.pins.clear();
        let key = self.attempt();
        let mut ranks: Vec<_> = (0..4)
            .map(|rank| RankReceipt {
                attempt: key,
                rank,
                counts: self.counts,
                copied_bytes: 0,
                unread_bytes: 0,
            })
            .collect();
        for (m, t) in members.iter_mut().zip(&self.members) {
            m.finish(t, now).map_err(|_| "finish")?;
            require(!m.held(t), "member_held")?;
        }
        for ((b, t), p) in self.buffers.iter_mut().zip(&self.tickets).zip(self.pages) {
            let usage = b.release_with_usage(t).map_err(|_| "host_release")?;
            require(
                usage.copied_bytes == PAGE && usage.reader_at_ms == h.start_ms,
                "actual_bytes",
            )?;
            let r = &mut ranks[p.rank as usize];
            r.copied_bytes += usage.copied_bytes;
            if usage.reader_at_ms.is_none() {
                r.unread_bytes += usage.copied_bytes;
            } else {
                h.readers += 1;
            }
            self.stage
                .release(&DrainEvidence {
                    key: p.attempt.clone(),
                    transfer_stopped: true,
                    consumers_exited: true,
                })
                .map_err(|_| "egress_release")?;
        }
        ranks.push(ranks[2]); // a repeated final receipt cannot increase usage
        let usage = measure(&key, &ranks).map_err(|_| "counts")?;
        require(
            usage.counts.output == h.tokens.len() as u64 && usage.copied_bytes == FILL,
            "measurement",
        )?;
        h.input_tokens = usage.counts.logical_input;
        h.copy_kib = usage.copied_bytes / KIB;
        h.unread_kib = usage.unread_bytes / KIB;
        groups
            .drain_preparation(&self.ticket, self.exit(true))
            .map_err(|_| "drain")?;
        h.release_ms = now;
        Ok(())
    }
}
