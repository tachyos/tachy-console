//! C39. Only a live, reviewed Run may describe timer coverage. Neither
//! window totals nor the individual timer or Cell identifiers are returned.
use super::*;
use loom_core::{
    Admission, Cell, ExecutionQuantum, ProfileRef, RootBudget, Run, RunKind, RunState,
    facts::quality::{QualityContext, QualityLedger},
    quota::{GpuReservation, GpuWindow, UsageTicket},
};
use tachy_console_api::tenancy::quality::TimerStatus;
use tachy_contract_ref::canonical_digest;

fn exercise(f: impl FnOnce(&mut Console, &Review, &Admission<'_>)) {
    let (mut c, _) = console();
    let review = Review::reviewed(&mut c);
    let r = review.request();
    let verified = c.approval_status(r, 11).unwrap();
    let intent = canonical_digest(
        "ct0/execute/v1",
        &[
            b"inference",
            b"root",
            r.draft.idempotency_key.as_bytes(),
            r.plan.intent_digest.as_bytes(),
            r.plan.scope_digest.as_bytes(),
            verified.review_digest.as_bytes(),
            r.proposer.subject().as_bytes(),
            r.draft.requested_profile.as_bytes(),
            b"r1",
        ],
    )
    .unwrap();
    let auth = Admission {
        scope: r.plan.scope.as_ref(),
        principal: r.proposer.subject(),
        intent_digest: &intent,
        not_before_ms: 12,
        expires_at_ms: 90,
        revocation_epoch: 1,
    };
    f(&mut c, &review, &auth);
}

fn source(r: &Review, auth: &Admission<'_>) -> (Cell, QualityLedger, GpuWindow, UsageTicket) {
    let mut cell = Cell::new("cell-private");
    let run = Run::new(
        "root",
        RunKind::Inference,
        auth.scope.tenant_id,
        ProfileRef {
            id: r.draft.requested_profile.clone(),
            revision: "r1".into(),
        },
        &r.draft.idempotency_key,
        RootBudget {
            gpu_seconds: 1.0,
            max_children: 1,
            max_inflight_tools: 1,
            max_event_bytes: 100,
            max_state_bytes: 100,
        },
    );
    cell.submit_scoped(run, auth, 1, 12).unwrap();
    for state in [RunState::Queued, RunState::Active] {
        cell.transition_scoped("root", 0, state, auth, 1, 13)
            .unwrap();
    }
    let mut w = GpuWindow::new("hidden-window", auth.scope, 500, 12, 90).unwrap();
    w.issue("cell-private", 1, 200, 80, 13).unwrap();
    let mut q = ExecutionQuantum::proposed("hidden-quantum", "root", 0, "hidden-lease");
    q.reserve(14, 30).unwrap();
    q.commit(14, 0).unwrap();
    let t = w
        .reserve(
            &cell,
            GpuReservation {
                auth,
                current_revocation_epoch: 1,
                generation: 1,
                quantum: &q,
                amount_ms: 10,
            },
            14,
        )
        .unwrap();
    let mut ledger = QualityLedger::new(2).unwrap();
    ledger
        .bind_window(&context(&cell, auth, 14), &mut w)
        .unwrap();
    (cell, ledger, w, t)
}
fn context<'a>(cell: &'a Cell, auth: &'a Admission<'a>, now: u64) -> QualityContext<'a> {
    QualityContext {
        cell,
        auth,
        current_revocation_epoch: 1,
        now_ms: now,
        run_id: "root",
    }
}

#[test]
fn only_registered_timer_costs_are_projected_and_a_cancellation_never_refunds() {
    exercise(|c, r, a| {
        let (cell, mut ledger, mut w, t) = source(r, a);
        let ctx = context(&cell, a, 14);
        let req = r.request();
        assert_eq!(c.gpu_progress(req, &mut ledger, &w, &ctx, 14), Err(Denied));
        c.begin_rollout(req, 14).unwrap();
        let unknown = c.gpu_progress(req, &mut ledger, &w, &ctx, 14).unwrap();
        assert_eq!(unknown.status, TimerStatus::Incomplete);
        assert_eq!(unknown.unregistered, 1);
        ledger.track_attempt(&ctx, &mut w, &t, 1).unwrap();
        w.report_used(&t, 3).unwrap();
        let p = c.gpu_progress(req, &mut ledger, &w, &ctx, 14).unwrap();
        assert_eq!(p.status, TimerStatus::Open);
        assert_eq!(
            (p.reserved_ms, p.observed_ms, p.held_ms, p.returned_ms),
            (10, 3, 7, 0)
        );
        assert_eq!((p.valid_until_ms, p.recorded_ms), (44, 0));
        assert!(!p.execution_allowed);
        let body = serde_json::to_string(&p).unwrap();
        for forbidden in [
            "hidden-",
            "cell-private",
            "500",
            a.intent_digest,
            req.proposer.subject(),
            &req.draft.idempotency_key,
        ] {
            assert!(!body.contains(forbidden));
        }
        w.cancel(&t).unwrap();
        w.cancel(&t).unwrap();
        let p = c.gpu_progress(req, &mut ledger, &w, &ctx, 14).unwrap();
        assert_eq!((p.status, p.cancel_pending), (TimerStatus::Draining, 1));
        w.set_connected("cell-private", 1, false).unwrap();
        let late = context(&cell, a, 44);
        let p = c.gpu_progress(req, &mut ledger, &w, &late, 44).unwrap();
        assert_eq!(p.status, TimerStatus::Disconnected);
        assert_eq!((p.expired, p.open, p.disconnected), (1, 1, 1));
        assert_eq!((p.held_ms, p.returned_ms), (7, 0));
        w.set_connected("cell-private", 1, true).unwrap();
        let p = c.gpu_progress(req, &mut ledger, &w, &late, 44).unwrap();
        assert_eq!(p.status, TimerStatus::Expired);
        w.confirm_release(&t, 4).unwrap();
        w.confirm_release(&t, 4).unwrap();
        let p = c.gpu_progress(req, &mut ledger, &w, &late, 44).unwrap();
        assert_eq!(p.status, TimerStatus::AwaitingRecord);
        assert_eq!((p.finalized, p.recorded), (1, 0));
        assert_eq!((p.observed_ms, p.held_ms, p.returned_ms), (4, 0, 6));
        assert_eq!(c.gpu_progress(req, &mut ledger, &w, &ctx, 14), Err(Denied));
        assert_eq!(
            c.gpu_progress(req, &mut ledger, &w, &context(&cell, a, 90), 90),
            Err(Denied)
        );
    })
}

#[test]
fn a_timer_read_cannot_swap_sources_approvals_time_or_scopes() {
    exercise(|c, r, a| {
        let req = r.request();
        c.begin_rollout(req, 12).unwrap();
        let (cell, mut l, w, _) = source(r, a);
        let (other, mut l2, w2, _) = source(r, a);
        let ctx = context(&cell, a, 14);
        assert_eq!(c.gpu_progress(req, &mut l, &w2, &ctx, 14), Err(Denied));
        let first = c.gpu_progress(req, &mut l, &w, &ctx, 14).unwrap();
        assert_eq!(
            c.gpu_progress(req, &mut l2, &w2, &context(&other, a, 14), 14),
            Err(Denied)
        );
        assert_eq!(c.gpu_progress(req, &mut l, &w, &ctx, 15), Err(Denied));
        let stale = PreviewForReview {
            generation: 2,
            ..req
        };
        assert_eq!(c.gpu_progress(stale, &mut l, &w, &ctx, 14), Err(Denied));
        let mut other_scope = *a;
        other_scope.scope.project_id = "next";
        assert_eq!(
            c.gpu_progress(req, &mut l, &w, &context(&cell, &other_scope, 14), 14),
            Err(Denied)
        );
        let old = QualityContext {
            current_revocation_epoch: 2,
            ..ctx
        };
        assert_eq!(c.gpu_progress(req, &mut l, &w, &old, 14), Err(Denied));
        assert_eq!(c.gpu_progress(req, &mut l, &w, &ctx, 14).unwrap(), first);
        c.revoke_reviewer(Reviewer::Second);
        assert_eq!(c.gpu_progress(req, &mut l, &w, &ctx, 14), Err(Denied));
    })
}
