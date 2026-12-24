use super::page::{Page, stage_pages};
use crate::scenario::{ALPHA, BYTES, Context, END, SCOPE, SLOT, manifest};
use loom_core::deployment::{PreparationIntent, Stage};
use tachy_exec::binding::host_load::{
    Reject,
    stage::{Egress, HostStage, PlannedLoad, PrefetchRate},
};

fn batch(ctx: &Context, phase: u64, group: u64) -> Vec<Page> {
    let intent = PreparationIntent {
        stage: Stage { phase, ..ALPHA },
        demand: ctx.request().demand,
        scope_digest: &SCOPE.digest().unwrap(),
        environment_epoch: 1,
        revision: 2,
        registration: 2,
        target: &manifest(group),
        needed_ms: SLOT,
        expires_ms: END,
        required_bytes: &[BYTES; 4],
        prefetch_bytes: &[BYTES; 4],
    };
    stage_pages(&intent, phase, group).unwrap()
}

#[test]
fn a_rank_from_another_phase_or_group_cannot_complete_this_batch() {
    let ctx = Context::new().unwrap();
    let pages = batch(&ctx, 1, 1);
    let allowance = 4 * BYTES;
    for other in [batch(&ctx, 2, 1), batch(&ctx, 1, 2)] {
        let link = Egress::paced(
            "link",
            allowance,
            0,
            0,
            PrefetchRate {
                bytes_per_ms: 1024,
                protected_per_ms: 0,
                burst_bytes: allowance,
                now_ms: 0,
            },
        )
        .unwrap();
        // Every transfer, layout and rank is otherwise valid, and all
        // twelve completion references and buffer handles are distinct.
        for rank in 0..4 {
            let mixed: Vec<_> = pages
                .iter()
                .zip(&other)
                .map(|(a, b)| if a.rank == rank { b } else { a })
                .map(|p| PlannedLoad {
                    rank: p.rank,
                    authority: p.authority(),
                    completion_ref: &p.reference,
                    ready_after_ms: 0,
                    egress: &link,
                })
                .collect();
            assert!(matches!(
                HostStage::begin_prefetch(&mixed, 4, 0, allowance),
                Err(Reject::OutOfScope)
            ));
            assert!(matches!(
                HostStage::begin(&mixed, 4, 0),
                Err(Reject::OutOfScope)
            ));
            let w = link.prefetch_window(0).unwrap();
            assert_eq!((w.room_bytes, w.credit_bytes), (allowance, Some(allowance)));
        }
    }
}

#[test]
fn a_foreground_claim_between_hint_and_submission_retires_only_the_refused_plan() {
    use crate::scenario::{Replica, simulated};
    use loom_core::{
        deployment::CellGroups,
        preparation::{Policy, Reason},
    };
    use tachy_exec::binding::host_load::DrainEvidence;
    let ctx = Context::new().unwrap();
    let manifest = manifest(1);
    let mut groups = CellGroups::new(1, 1, &manifest.members).unwrap();
    let replica = Replica::new(simulated(&mut groups, manifest).unwrap(), 0);
    let cap = 4 * BYTES;
    let link = Egress::paced(
        "link",
        cap,
        0,
        0,
        PrefetchRate {
            bytes_per_ms: 1024,
            protected_per_ms: 0,
            burst_bytes: cap,
            now_ms: 0,
        },
    )
    .unwrap();
    let room = link.prefetch_window(0).unwrap().room_bytes;
    let targets = [replica.target(&ctx, SLOT, 1024, room, true)];
    let mut req = ctx.request();
    let plan = ctx
        .scheduler
        .plan_data(&mut groups, req, &targets, Policy::Adaptive, 0)
        .unwrap();
    assert_eq!(plan.forecast().reason, Reason::Overlap);
    let (ticket, first) = groups.begin_preparation(plan, 0).unwrap();
    assert!(first);
    let intent = groups
        .preparation_intent(&ticket, &ctx.scheduler, req, &targets[0], 0)
        .unwrap();
    let pages = stage_pages(&intent, 1, 1).unwrap();
    let foreground = batch(&ctx, 1, 2);
    let specs = foreground
        .iter()
        .map(|p| PlannedLoad {
            rank: p.rank,
            authority: p.authority(),
            completion_ref: &p.reference,
            ready_after_ms: 0,
            egress: &link,
        })
        .collect::<Vec<_>>();
    let mut work = HostStage::begin(&specs, 4, 0).unwrap();
    let before = link.prefetch_window(0).unwrap();
    assert_eq!((before.room_bytes, before.credit_bytes), (0, Some(cap)));
    assert!(matches!(
        super::window::prefetch(&pages, &link, 0, &mut groups, &ticket, ALPHA),
        Err("egress_denied")
    ));
    assert_eq!(link.prefetch_window(0).unwrap(), before);
    assert_eq!(groups.prefetched_bytes(ALPHA), cap);
    assert!(groups.cancel_preparation(&ticket, 0).is_err());
    assert_eq!(groups.status(&replica.lease, 0).unwrap().free_slots, 2);
    work.cancel();
    for p in foreground.iter() {
        work.release(&DrainEvidence {
            key: p.attempt.clone(),
            transfer_stopped: true,
            consumers_exited: true,
        })
        .unwrap();
    }
    assert_eq!(link.held_bytes(), 0);
    // Both preparation positions can now be used on demand. The authorization
    // cap remains spent even though the rejected fill moved no bytes.
    for phase in 2..=3 {
        req.stage.phase = phase;
        let fallback = ctx
            .scheduler
            .plan_data(&mut groups, req, &targets, Policy::Adaptive, 0)
            .unwrap();
        assert_eq!(fallback.forecast().reason, Reason::Budget);
        assert!(groups.begin_preparation(fallback, 0).unwrap().1);
    }
    assert_eq!(groups.prefetched_bytes(ALPHA), cap);
}
#[test]
fn wrong_page_order_cannot_hide_a_concurrent_change_to_the_last_registration() {
    use super::{BLOCKS, PAGE, TOKENS};
    use tachy_connector_core::buffer::host::{
        HostBuffer, HostError,
        targets::{HostSlot, HostTarget, HostTargets},
    };
    let ctx = Context::new().unwrap();
    let pages = batch(&ctx, 1, 1);
    let targets = pages
        .iter()
        .map(|p| HostTarget {
            rank: p.rank,
            grant: p.grant(),
        })
        .collect::<Vec<_>>();
    let model = HostTargets::new(&targets, 4, &BLOCKS, 16, TOKENS).unwrap();
    let mut buffers = pages
        .iter()
        .map(|p| HostBuffer::new(&p.attempt.target.buffer_handle, vec![0; PAGE as usize]).unwrap())
        .collect::<Vec<_>>();
    let tickets = buffers
        .iter_mut()
        .zip(&pages)
        .map(|(slot, p)| slot.begin(&p.request, &p.grant(), &p.expected, 0).unwrap())
        .collect::<Vec<_>>();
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
    for (slot, page) in slots.iter_mut().zip(&pages) {
        page.evidence(100, slot, false).unwrap();
    }
    assert!(model.pin_read(&mut slots, 100).is_ok());
    slots.swap(0, 1);
    // A malformed first rank must not prevent observation of a lost
    // registration on another one. Failure alone is insufficient evidence.
    slots[11].current.registration_generation = 3;
    assert!(matches!(
        model.pin_read(&mut slots, 100),
        Err(HostError::InvalidBinding)
    ));
    slots.swap(0, 1);
    slots[11].current.registration_generation = 2;
    assert!(matches!(
        model.pin_read(&mut slots, 100),
        Err(HostError::NotReady)
    ));
    assert!(matches!(
        model.read_all(&mut slots, 100),
        Err(HostError::NotReady)
    ));
    for (i, s) in slots.iter_mut().enumerate() {
        if i != 11 {
            s.slot.cancel(s.ticket).unwrap();
        }
        let usage = s.slot.release_with_usage(s.ticket).unwrap();
        assert_eq!(usage.copied_bytes, PAGE);
        assert_eq!(usage.verified_at_ms, Some(100));
        assert_eq!(usage.reader_at_ms, None);
    }
}
