//! A visible shard is a historical fact. Before the single slot charge,
//! borrow the current buffers together and keep that borrow until Start.
use super::*;
use tachy_connector_core::buffer::host::{
    HostError, HostReader,
    targets::{HostSlot, HostTargets},
};
use tachy_exec::binding::host_load::stage::Preparation;

impl Session {
    pub(super) fn readers(
        &mut self,
        ctx: &Context,
        ticket: &PreparationTicket,
        target: &Target<'_>,
        manifest: &HostTargets<'_>,
        slots: &mut [HostSlot<'_>],
        ready: Preparation,
    ) -> Checked<Option<Vec<HostReader>>> {
        let now = 100;
        if self.case == Case::Rebound {
            require(
                slots.len() == 12 && slots[11].current.registration_generation == 2,
                "original",
            )?;
            slots[11].current.registration_generation = 3;
        }
        let mut request = ctx.request();
        let admitted = request.root_prefetch_bytes;
        if self.case == Case::Budget {
            // Only the allowance changes, after visibility and before Start.
            request.root_prefetch_bytes -= 1;
            require(
                matches!(
                    self.groups
                        .preparation_intent(ticket, &ctx.scheduler, request, target, now),
                    Err(Reject::Stale)
                ) && matches!(
                    self.groups
                        .preparation_progress(ticket, &ctx.scheduler, request, target, now),
                    Err(Reject::Stale)
                ),
                "budget_intent",
            )?;
        }
        let mut calls = 0;
        let result =
            self.groups
                .dispatch_with_data(ticket, &ctx.scheduler, request, target, now, |bound| {
                    calls += 1;
                    if bound.target != target.lease.manifest()
                        || bound.stage != ALPHA
                        || bound.registration != 2
                        || bound.revision != 2
                        || bound.required_bytes != [BYTES; 4]
                        || bound.needed_ms != now
                    {
                        return Err(Reject::Stale);
                    }
                    manifest.pin_read(slots, now).map_err(|e| match e {
                        HostError::InvalidBinding => Reject::Conflict,
                        _ => Reject::Incomplete,
                    })
                });
        if matches!(self.case, Case::Revoked | Case::Budget) {
            require(
                calls == 0 && matches!(result, Err(Reject::Stale)),
                "unauthorized_guard",
            )?;
            require(
                self.groups
                    .status(target.lease, now)
                    .map_err(|_| "status")?
                    .free_slots
                    == 1,
                "unauthorized_slot",
            )?;
            self.first_difference = Some(if self.case == Case::Budget {
                self.limit = Some(json!({"at_ms":now,"admitted_bytes":admitted,
                    "current_bytes":request.root_prefetch_bytes,"guard_calls":calls}));
                "root_limit"
            } else {
                "revoked"
            });
            return Ok(None);
        }
        if self.case == Case::Rebound {
            require(matches!(result, Err(Reject::Conflict)), "unexpected_loan")?;
            drop(result);
            require(
                self.groups
                    .status(target.lease, now)
                    .map_err(|_| "status")?
                    .free_slots
                    == 1,
                "charge",
            )?;
            // A delayed repeat of generation 2 must not revive the old buffer.
            slots[11].current.registration_generation = 2;
            require(
                matches!(manifest.pin_read(slots, now), Err(HostError::NotReady)),
                "revived",
            )?;
            slots[11].current.registration_generation = 3;
            self.first_difference = Some("registration_changed");
            return Ok(None);
        }
        let (
            Dispatch::Start {
                data_ready_ms,
                start_ms,
                extra_ms,
            },
            Some(loan),
        ) = result.map_err(|_| "dispatch")?
        else {
            return Err("barrier");
        };
        require(
            (ready.data_ready_ms, ready.start_ms, ready.blocked_ms)
                == (data_ready_ms, start_ms, extra_ms),
            "wait_mismatch",
        )?;
        self.start_ms = Some(start_ms);
        self.extra_ms = Some(extra_ms);
        self.starts += 1;
        let readers = loan.read_all(now).map_err(|_| "reader")?;
        require(readers.len() == 12, "partial")?;
        require(
            self.groups.dispatch_with_data(
                ticket,
                &ctx.scheduler,
                ctx.request(),
                target,
                now,
                |_| Err::<(), _>(Reject::Conflict),
            ) == Ok((Dispatch::AlreadyStarted, None)),
            "repeat",
        )?;
        Ok(Some(readers))
    }
}
