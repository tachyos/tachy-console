//! Order the real Host copy, worker observations and Loom slot barrier on
//! one logical clock. Never infer an earlier live state from final totals.
use super::*;
use accounting::Reference;
use tachy_connector_core::buffer::host::{
    HostBuffer, HostError,
    targets::{HostSlot, HostTarget, HostTargets},
};
use tachy_exec::binding::host_load::{
    Acceptance, DrainEvidence, Reject as LoadError,
    stage::{Egress, HostStage, PlannedLoad},
};
use tachy_infer_contracts::usage::ReferenceOutput;

fn exit(readers_gone: bool) -> StageExit {
    StageExit {
        stage: ALPHA,
        stopped: true,
        transfers_done: true,
        readers_gone,
    }
}

impl Session {
    fn open(
        &mut self,
        ctx: &Context,
        target: &Target<'_>,
        watch: Option<&mut ready::Watch<'_>>,
    ) -> Checked<PreparationTicket> {
        self.groups
            .claim(target.lease, BETA, 0)
            .map_err(|_| "beta")?;
        let plan = ctx
            .scheduler
            .plan_data(
                &mut self.groups,
                ctx.request(),
                &[*target],
                Policy::Adaptive,
                0,
            )
            .map_err(|_| "plan")?;
        require(
            plan.target() == "G1" && plan.prefetch_bytes() == [BYTES; 4],
            "prefetch",
        )?;
        if let Some(watch) = watch {
            watch.planned(plan.forecast());
        }
        let (ticket, new) = self
            .groups
            .begin_preparation(plan, 0)
            .map_err(|_| "preload")?;
        require(
            new && self
                .groups
                .status(target.lease, 0)
                .map_err(|_| "status")?
                .free_slots
                == 1,
            "early_slot",
        )?;
        for n in 1..=4 {
            self.event(n, Op::BeginBeta, 0, Effect::Began)?;
            let ack = self.event(n, Op::BeginAlpha, 0, Effect::Began)?;
            require(
                ack.occupied == 2 && ack.alpha_held && ack.beta_held,
                "worker_hold",
            )?;
        }
        Ok(ticket)
    }

    fn cancel(
        &mut self,
        ticket: &PreparationTicket,
        link: &Egress,
        stage: &mut HostStage<'_>,
        slots: &mut [HostSlot<'_>],
    ) -> Checked<()> {
        self.groups
            .cancel_preparation(ticket, 90)
            .map_err(|_| "cancel")?;
        stage.cancel();
        for s in slots.iter_mut() {
            s.slot.cancel(s.ticket).map_err(|_| "cancel_page")?;
        }
        for n in 1..=4 {
            self.event(n, Op::Cancel, 90, Effect::Cancelled)?;
        }
        let pending = self.event(4, Op::FinishAlpha, 90, Effect::Pending)?;
        self.checks.held_at_cancel = pending.alpha_held
            && pending.beta_held
            && link.held_bytes() == 4 * BYTES
            && self.groups.prefetched_bytes(ALPHA) == 4 * BYTES
            && self
                .groups
                .status(&self.replica.lease, 90)
                .map_err(|_| "status")?
                .free_slots
                == 1
            && slots[9..]
                .iter_mut()
                .all(|s| s.slot.release(s.ticket) == Err(HostError::StillInUse));
        require(self.checks.held_at_cancel, "cancel_refund")?;
        self.first_difference = Some("cancel_90");
        Ok(())
    }

    fn visible(
        &mut self,
        ticket: &PreparationTicket,
        node: u16,
        now: u64,
        complete: bool,
    ) -> Checked<()> {
        if self.case == Case::Corrupt && node == 4 {
            require(!complete, "bad_page_visible")?;
            // The fourth transfer ended, but no visibility event exists.
            self.event(node, Op::FailedVerification, now, Effect::TransferDone)?;
            self.first_difference = Some("payload_mismatch");
            return Ok(());
        }
        let (op, effect, registration) = match (self.case, node) {
            (Case::Cancelled, 4) => (Op::Visible, Effect::Late, 2),
            (Case::Stale, 4) => (Op::Stale, Effect::Stale, 1),
            _ => (Op::Visible, Effect::Visible, 2),
        };
        let ack = self.event(node, op, now, effect)?;
        let receipt = ShardReceipt {
            member: ack.member,
            revision: 2,
            registration,
            bytes: BYTES,
            consumer_visible: true,
            integrity_verified: true,
        };
        match effect {
            Effect::Visible => {
                require(complete, "missing_page")?;
                require(
                    self.groups.mark_visible(ticket, receipt, now) == Ok(true),
                    "visibility",
                )?;
                self.members[node as usize - 1].visible_ms = Some(now);
            }
            Effect::Stale | Effect::Late => {
                require(
                    !complete
                        && self.groups.mark_visible(ticket, receipt, now) == Err(Reject::Stale),
                    "old_transfer",
                )?;
                if effect == Effect::Stale {
                    self.first_difference = Some("stale_registration");
                    self.event(node, Op::StopTransfer, now, Effect::TransferDone)?;
                }
            }
            _ => return Err("callback"),
        }
        Ok(())
    }

    fn finish_workers(
        &mut self,
        lease: &warp_core::member::Lease,
        ticket: &PreparationTicket,
    ) -> Checked<()> {
        let mut now = 110;
        for n in 1..=4 {
            if self.starts == 1 {
                if n == 4 && self.case == Case::LateReader {
                    let pending = self.event(n, Op::FinishAlpha, now, Effect::Pending)?;
                    let held = self.groups.drain_preparation(ticket, exit(false))
                        == Err(Reject::Incomplete);
                    let status = self.groups.status(lease, now).map_err(|_| "status")?;
                    self.checks.held_at_110 =
                        held && pending.alpha_held && pending.beta_held && status.free_slots == 0;
                    require(self.checks.held_at_110, "reader_refund")?;
                    self.first_difference = Some("reader_held");
                    now = 130;
                }
                self.event(n, Op::DropReader, now, Effect::ReaderExited)?;
            }
            let ack = self.event(n, Op::FinishAlpha, now, Effect::Finished)?;
            require(
                !ack.alpha_held && ack.beta_held && ack.occupied == 1,
                "isolation",
            )?;
        }
        self.checks.cleanup_ms = now;
        Ok(())
    }

    fn return_slots(
        &mut self,
        lease: &warp_core::member::Lease,
        ticket: &PreparationTicket,
    ) -> Checked<()> {
        let now = self.checks.cleanup_ms;
        self.groups
            .drain_preparation(ticket, exit(true))
            .map_err(|_| "drain")?;
        self.checks.free_with_beta = self
            .groups
            .status(lease, now)
            .map_err(|_| "status")?
            .free_slots;
        require(self.checks.free_with_beta == 1, "beta_held")?;
        for n in 1..=4 {
            let ack = self.event(n, Op::FinishBeta, now, Effect::Finished)?;
            require(ack.occupied == 0, "beta")?;
        }
        self.groups
            .finish(
                lease,
                StageExit {
                    stage: BETA,
                    ..exit(true)
                },
            )
            .map_err(|_| "beta_exit")?;
        require(
            self.groups
                .status(lease, now)
                .map_err(|_| "slots")?
                .free_slots
                == 2,
            "slot_balance",
        )
    }

    pub(super) fn handoff(
        &mut self,
        ctx: &Context,
        mut watch: Option<&mut ready::Watch<'_>>,
    ) -> Checked<Option<ReferenceOutput>> {
        let replica = Replica::new(self.replica.lease.clone(), 0);
        let reference = Reference::before(self.case)?;
        let link =
            Egress::with_protection("uplink", 80 * 1024, 0, 16 * 1024).map_err(|_| "uplink")?;
        let target = replica.target(ctx, SLOT, 1024, link.prefetch_headroom(), true);
        let ticket = self.open(ctx, &target, watch.as_deref_mut())?;
        let intent = self
            .groups
            .preparation_intent(&ticket, &ctx.scheduler, ctx.request(), &target, 0)
            .map_err(|_| "intent")?;
        require(
            intent.stage == ALPHA
                && intent.demand == ctx.request().demand
                && intent.target == target.lease.manifest()
                && intent.needed_ms == SLOT
                && intent.required_bytes == [BYTES; 4]
                && intent.prefetch_bytes == intent.required_bytes,
            "intent_binding",
        )?;
        let pages = page::pages(&intent)?;
        let targets = pages
            .iter()
            .map(|p| HostTarget {
                rank: p.rank,
                grant: p.grant(),
            })
            .collect::<Vec<_>>();
        let manifest = HostTargets::new(&targets, 4, &BLOCKS, 16, TOKENS).map_err(|_| "targets")?;
        let specs = pages
            .iter()
            .map(|p| PlannedLoad {
                rank: p.rank,
                authority: p.authority(),
                completion_ref: &p.reference,
                ready_after_ms: 0,
                egress: &link,
            })
            .collect::<Vec<_>>();
        let authorities = specs.iter().map(|s| s.authority).collect::<Vec<_>>();
        let allowance = intent.prefetch_bytes.iter().sum();
        let mut stage = HostStage::begin_prefetch(&specs, 4, 0, allowance).map_err(|_| "exec")?;
        self.checks.egress_before_bytes = link.held_bytes();
        let mut buffers = pages
            .iter()
            .map(|p| HostBuffer::new(&p.attempt.target.buffer_handle, vec![0; PAGE as usize]))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "buffer")?;
        let tickets = buffers
            .iter_mut()
            .zip(&pages)
            .map(|(slot, p)| slot.begin(&p.request, &p.grant(), &p.expected, 0))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "ticket")?;
        let mut slots = buffers
            .iter_mut()
            .zip(&tickets)
            .zip(&pages)
            .map(|((slot, ticket), p)| HostSlot {
                slot,
                ticket,
                current: p.grant(),
            })
            .collect::<Vec<_>>();

        for (i, &now) in TIMES.iter().enumerate() {
            if i == 3 {
                require(
                    stage.prepare(&authorities, SLOT, SLOT) == Ok(None),
                    "early_exec",
                )?;
                require(
                    self.groups.dispatch_prepared(
                        &ticket,
                        &ctx.scheduler,
                        ctx.request(),
                        &target,
                        false,
                        SLOT,
                    ) == Ok(Dispatch::Waiting),
                    "early_dispatch",
                )?;
                if self.case == Case::Cancelled {
                    self.cancel(&ticket, &link, &mut stage, &mut slots)?;
                }
            }
            let mut accepted = 0;
            for (p, s) in pages[i * 3..i * 3 + 3]
                .iter()
                .zip(&mut slots[i * 3..i * 3 + 3])
            {
                let damage = self.case == Case::Corrupt && i == 3 && p.block == 2;
                let mut evidence = match p.evidence(now, s, damage) {
                    Err(HostError::DataMismatch) if damage => continue,
                    Err(HostError::Terminal) if i == 3 && self.case == Case::Cancelled => continue,
                    Ok(e) if !damage => e,
                    _ => return Err("host_copy"),
                };
                if self.case == Case::Stale && i == 3 && p.block == 0 {
                    // Copy already happened. Reject the old registration at
                    // acceptance, and keep the current allocation charged.
                    evidence.key.target.registration_generation -= 1;
                    require(
                        stage.accept(&p.authority(), &evidence, now) == Err(LoadError::OutOfScope),
                        "old_registration",
                    )?;
                    require(
                        s.slot.release(s.ticket) == Err(HostError::StillInUse),
                        "early_stale_release",
                    )?;
                    continue;
                }
                require(
                    stage.accept(&p.authority(), &evidence, now) == Ok(Acceptance::Accepted),
                    "exec_accept",
                )?;
                accepted += 1;
            }
            self.visible(&ticket, i as u16 + 1, now, accepted == 3)?;
            if let Some(observer) = watch.as_deref_mut() {
                let verified = manifest
                    .verified_ranks(&mut slots, now)
                    .map_err(|_| "verified_ranks")?;
                let visible = self.members.each_ref().map(|m| m.visible_ms.is_some());
                require(
                    visible.iter().filter(|v| **v).count() == stage.complete_shards() as usize,
                    "accepted_ranks",
                )?;
                let progress = self
                    .groups
                    .preparation_progress(&ticket, &ctx.scheduler, ctx.request(), &target, now)
                    .map_err(|_| "barrier_progress")?;
                observer.observe(&intent, now, &verified, visible, progress)?;
            }
        }
        let preparation = if self.case == Case::Cancelled {
            None
        } else {
            stage
                .prepare(&authorities, SLOT, 100)
                .map_err(|_| "readiness")?
        };
        let mut result = None;
        let mut read = [false; 12];
        if matches!(self.case, Case::Corrupt | Case::Stale) {
            require(
                stage.complete_shards() == 3 && preparation.is_none(),
                "incomplete_accepted",
            )?;
        }
        let readers = if let Some(p) = preparation.filter(|_| self.case != Case::Unused) {
            require(stage.complete_shards() == 4, "incomplete_batch")?;
            self.readers(ctx, &ticket, &target, &manifest, &mut slots, p)?
        } else {
            None
        };
        if let Some(readers) = readers {
            for (j, ((reader, page), s)) in readers.iter().zip(&pages).zip(&mut slots).enumerate() {
                require(
                    reader.bytes() == page.expected
                        && s.slot.release(s.ticket) == Err(HostError::StillInUse),
                    "read",
                )?;
                read[j] = true;
            }
            for n in 1..=4 {
                self.event(n, Op::Consume, 100, Effect::Consuming)?;
            }
            let prompt = input::collect(
                pages
                    .iter()
                    .zip(&readers)
                    .map(|(p, r)| (p.rank, p.block, r.bytes())),
            )?;
            let output = reference.execute(&prompt)?;
            match self.case {
                Case::Prefix => self.first_difference = Some("cache32"),
                Case::Full => self.first_difference = Some("cache45"),
                Case::Unmetered => self.first_difference = Some("usage_gap"),
                _ => (),
            }
            result = Some(output);
            drop(readers);
        } else {
            if self.case == Case::Unused {
                require(preparation.is_some(), "prefetch_not_ready")?;
                self.first_difference = Some("no_consumer");
            }
            if self.case != Case::Cancelled {
                self.groups
                    .cancel_preparation(&ticket, 100)
                    .map_err(|_| "unused")?;
                stage.cancel();
                for (j, s) in slots.iter_mut().enumerate() {
                    let closed = j == 11 && matches!(self.case, Case::Corrupt | Case::Rebound);
                    let end = s.slot.cancel(s.ticket);
                    require(
                        if closed {
                            end == Err(HostError::Terminal)
                        } else {
                            end.is_ok()
                        },
                        "cancel_slot",
                    )?;
                }
                if matches!(
                    self.case,
                    Case::Corrupt | Case::Rebound | Case::Revoked | Case::Budget
                ) {
                    for node in 1..=4 {
                        self.event(node, Op::Cancel, 100, Effect::Cancelled)?;
                    }
                }
            }
            require(
                self.groups
                    .dispatch_prepared(&ticket, &ctx.scheduler, ctx.request(), &target, true, 100)
                    .is_err(),
                "blocked_dispatch",
            )?;
        }
        self.finish_workers(target.lease, &ticket)?;
        require(link.held_bytes() == 4 * BYTES, "early_egress_refund")?;
        for (j, (s, p)) in slots.iter_mut().zip(&pages).enumerate() {
            let usage = s.slot.release_with_usage(s.ticket).map_err(|_| "exit")?;
            require(
                usage.reader_at_ms == self.start_ms && read[j] == self.start_ms.is_some(),
                "unobserved_read",
            )?;
            let copied = !(self.case == Case::Cancelled && p.rank == 3);
            let verified = copied && !(self.case == Case::Corrupt && j == 11);
            require(
                usage.copied_bytes == if copied { PAGE } else { 0 }
                    && usage.verified_at_ms == verified.then_some(TIMES[p.rank as usize]),
                "page_usage",
            )?;
            let row = &mut self.members[p.rank as usize];
            row.copied_bytes += usage.copied_bytes;
            if read[j] {
                row.readers += 1;
            } else {
                row.unread_bytes += usage.copied_bytes;
            }
            stage
                .release(&DrainEvidence {
                    key: p.attempt.clone(),
                    transfer_stopped: true,
                    consumers_exited: true,
                })
                .map_err(|_| "egress_release")?;
        }
        self.checks.egress_after_bytes = link.held_bytes();
        require(self.checks.egress_after_bytes == 0, "egress_balance")?;
        self.return_slots(target.lease, &ticket)?;
        require(
            self.groups.prefetched_bytes(ALPHA) == 4 * BYTES,
            "early_budget_refund",
        )?;
        Ok(result)
    }
}
