//! CT-T04/09. The caller passes the server's time, never a payload timestamp.
//! Equal times model idempotent retries in one millisecond.
use tachy_console_api::tenancy::{
    AccessError::*,
    Console, PreviewForReview, PrincipalType, Query, Reviewer, Session,
    delivery::{DeliveryKind, DeliveryRequest},
};
use tachy_console_contracts::PlanDraft;

fn selected(c: &Console, index: usize, at: u64) -> Session {
    let mut s = c.session_for(PrincipalType::Human, 10).unwrap();
    let id = c.scopes(&s, 10).unwrap()[index].digest().unwrap();
    c.select(&mut s, 0, &id, at).unwrap();
    s
}
fn draft() -> PlanDraft {
    serde_json::from_str(include_str!("../../../examples/plan-draft.json")).unwrap()
}
fn export(key: &str) -> DeliveryRequest<'_> {
    DeliveryRequest {
        generation: 1,
        kind: DeliveryKind::Export,
        query: Query::Providers,
        limit: 1,
        idempotency_key: key,
    }
}

#[test]
fn no_operation_predates_selection_and_equal_time_is_valid() {
    let mut c = Console::synthetic(10);
    c.install_quality_examples(10).unwrap();
    let mut user = selected(&c, 0, 20);
    let d = draft();
    assert!(
        c.query(&mut user, 1, Query::Providers, 1, None, 19)
            .is_err()
    );
    assert_eq!(c.preview(&user, 1, &d, 19), Err(Denied));
    assert_eq!(c.quality_overview(&user, 1, 19), Err(Denied));
    assert_eq!(c.open_delivery(&user, export("report"), 19), Err(Denied));
    assert!(c.scopes(&user, 19).is_err());
    let p = c.preview(&user, 1, &d, 20).unwrap();
    assert_eq!(c.preview(&user, 1, &d, 20).unwrap(), p);
    assert!(c.query(&mut user, 1, Query::Providers, 1, None, 20).is_ok());
    assert!(c.quality_overview(&user, 1, 20).is_ok());
    let lease = c.open_delivery(&user, export("report"), 20).unwrap();
    assert_eq!(c.open_delivery(&user, export("report"), 20).unwrap(), lease);
    assert!(c.scopes(&user, 21).is_ok());
    assert_eq!(c.verify_plan(&user, 1, &d, &p, 20), Err(Denied));
    assert_eq!(
        c.deliver(&user, export("report"), &lease.cursor, 20),
        Err(Denied)
    );
    assert_eq!(c.select(&mut user, 1, &p.scope_digest, 20), Err(Denied));
    assert!(
        c.deliver(&user, export("report"), &lease.cursor, 21)
            .is_ok()
    );
}

#[test]
fn cursor_draft_and_session_expiry_are_not_reversible() {
    let mut c = Console::synthetic(10);
    c.install_quality_examples(10).unwrap();
    let mut user = selected(&c, 0, 20);
    let query = Query::Providers;
    let cursor = c
        .query(&mut user, 1, query, 1, None, 20)
        .unwrap()
        .next_cursor
        .unwrap();
    assert!(
        c.query(&mut user, 1, query, 1, Some(&cursor), 60_020)
            .is_err()
    );
    assert!(
        c.query(&mut user, 1, query, 1, Some(&cursor), 60_019)
            .is_err()
    );
    assert!(c.query(&mut user, 1, query, 1, None, 60_020).is_ok());
    let mut d = draft();
    d.expires_at_ms = 60_022;
    let p = c.preview(&user, 1, &d, 60_021).unwrap();
    assert_eq!(c.preview(&user, 1, &d, 60_022), Err(Invalid));
    assert_eq!(c.verify_plan(&user, 1, &d, &p, 60_021), Err(Denied));
    let end = user.expires_at_ms();
    c.quality_overview(&user, 1, end - 1).unwrap();
    assert!(c.scopes(&user, end).is_err());
    assert!(c.scopes(&user, end - 1).is_err());
    assert_eq!(c.quality_overview(&user, 1, end - 1), Err(Denied));
    assert!(c.query(&mut user, 1, query, 1, None, end - 1).is_err());
    assert_eq!(
        c.select(&mut user, 1, &p.scope_digest, end - 1),
        Err(Denied)
    );
}

#[test]
fn live_review_cannot_predate_a_voter_or_return_after_expiry() {
    let mut c = Console::synthetic(10);
    let s = selected(&c, 0, 11);
    let d = draft();
    let p = c.preview(&s, 1, &d, 12).unwrap();
    let req = PreviewForReview {
        proposer: &s,
        generation: 1,
        draft: &d,
        plan: &p,
    };
    let mut east = c.reviewer_session(Reviewer::First, 10).unwrap();
    let mut west = c.reviewer_session(Reviewer::Second, 10).unwrap();
    for reviewer in [&mut east, &mut west] {
        c.select(reviewer, 0, &p.scope_digest, 20).unwrap();
    }
    assert_eq!(c.approve_preview(&east, 1, req, 19), Err(Denied));
    assert_eq!(c.approval_status(req, 20).unwrap().valid_approvals, 0);
    c.approve_preview(&east, 1, req, 21).unwrap();
    assert!(c.scopes(&east, 20).is_err());
    c.scopes(&east, 22).unwrap();
    assert_eq!(c.approve_preview(&west, 1, req, 21), Err(Denied));
    let both = c.approve_preview(&west, 1, req, 22).unwrap();
    assert!(both.review_complete && !both.execution_allowed);
    let end = both.expires_at_ms;
    assert_eq!(c.approval_status(req, end - 1).unwrap(), both);
    assert_eq!(c.approval_status(req, end), Err(Denied));
    assert_eq!(c.approval_status(req, end - 1), Err(Denied));
}

#[test]
fn unrelated_or_stale_requests_cannot_advance_an_active_view() {
    let mut c = Console::synthetic(10);
    let f = Console::synthetic(10);
    let mut a = selected(&c, 0, 11);
    let b = selected(&c, 2, 11);
    let issued_elsewhere = selected(&f, 0, 11);
    let job = c.open_delivery(&a, export("job"), 12).unwrap();
    assert!(
        c.open_delivery(&issued_elsewhere, export("other"), u64::MAX)
            .is_err()
    );
    assert!(f.scopes(&issued_elsewhere, 12).is_ok());
    assert!(f.scopes(&a, u64::MAX).is_err());
    assert!(
        c.query(&mut a, 0, Query::Providers, 1, None, u64::MAX)
            .is_err()
    );
    assert!(c.open_delivery(&b, export("job"), 100_000).is_ok());
    let page = c.deliver(&a, export("job"), &job.cursor, 13).unwrap();
    assert_eq!(page.rows[0].ordinal, 1);
}

#[test]
fn same_owner_lease_expiry_reclaimed_once_and_key_retained() {
    let mut c = Console::synthetic(10);
    let a = selected(&c, 0, 11);
    let b = selected(&c, 0, 11);
    let first = c.open_delivery(&a, export("a"), 12).unwrap();
    for k in ["b", "c", "d"] {
        c.open_delivery(&a, export(k), 12).unwrap();
    }
    let end = first.expires_at_ms;
    assert_eq!(c.open_delivery(&b, export("e"), end - 1), Err(Capacity));
    c.open_delivery(&b, export("e"), end).unwrap();
    assert_eq!(
        c.deliver(&a, export("a"), &first.cursor, end - 1),
        Err(Denied)
    );
    for s in [&a, &b] {
        assert_eq!(c.open_delivery(s, export("a"), end), Err(Denied));
    }
}

#[test]
fn foreign_or_stale_delivery_does_not_close_a_live_position() {
    let mut c = Console::synthetic(10);
    let a = selected(&c, 0, 11);
    let b = selected(&c, 0, 11);
    let other = selected(&c, 0, 11);
    let first = c.open_delivery(&a, export("held"), 12).unwrap();
    let later = c.open_delivery(&a, export("live"), 13).unwrap();
    let end = first.expires_at_ms;
    // The same subject in a different view cannot spend or replace "held".
    assert_eq!(c.open_delivery(&b, export("held"), end), Err(Denied));
    assert!(
        c.deliver(&a, export("held"), &first.cursor, end - 1)
            .is_ok()
    );
    c.open_delivery(&b, export("next"), end).unwrap();
    assert_eq!(
        c.open_delivery(&other, export("held"), end - 1),
        Err(Denied)
    );
    // The one-millisecond younger lease remains live at this boundary.
    assert!(c.deliver(&a, export("live"), &later.cursor, end).is_ok());
    assert_eq!(c.open_delivery(&b, export("held"), end), Err(Denied));
}

#[test]
fn later_session_can_replay_a_preview_but_cannot_retain_votes_or_create_a_new_intent() {
    let mut c = Console::synthetic(10);
    let mut a = selected(&c, 0, 11);
    let d = draft();
    let p = c.preview(&a, 1, &d, 12).unwrap();
    let mut v = c.reviewer_session(Reviewer::First, 12).unwrap();
    c.select(&mut v, 0, &p.scope_digest, 12).unwrap();
    let original = PreviewForReview {
        proposer: &a,
        generation: 1,
        draft: &d,
        plan: &p,
    };
    let status = c.approve_preview(&v, 1, original, 13).unwrap();
    assert_eq!(status.valid_approvals, 1);
    let next = selected(&c, 0, 14);
    assert_eq!(c.preview(&next, 1, &d, 14).unwrap(), p);
    let copied = PreviewForReview {
        proposer: &next,
        ..original
    };
    assert_eq!(c.approval_status(copied, 14), Err(Denied));
    assert_eq!(c.approval_status(original, 14).unwrap(), status);
    assert_eq!(c.select(&mut a, 1, &p.scope_digest, 15), Ok(2));
    assert_eq!(
        c.approval_status(
            PreviewForReview {
                proposer: &a,
                generation: 2,
                draft: &d,
                plan: &p
            },
            15
        ),
        Err(Denied)
    );
    let mut edited = d.clone();
    edited.expires_at_ms -= 1;
    assert_eq!(c.preview(&next, 1, &edited, 15), Err(Conflict));
    assert_eq!(c.preview(&next, 1, &d, 15).unwrap(), p);
}
