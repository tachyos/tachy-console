//! C38 local review, desired revision and independent receiver observations.
use tachy_console_api::tenancy::{
    AccessError::{Conflict, Denied},
    BoundPlan, Console, PreviewForReview, PrincipalType, Reviewer, Session,
    rollout::{
        Coverage, Receipt, ReceiptSources, ReceiptState::*, Recipient, Recipient::*, RolloutView,
    },
};
use tachy_console_contracts::PlanDraft;

const EAST: Recipient<'static> = Warp("m6-local");
const WEST: Recipient<'static> = Warp("spark-222-29-100-59");

fn install(c: &mut Console) {
    let user = c.session_for(PrincipalType::Human, 10).unwrap();
    let scope = c.scopes(&user, 10).unwrap()[0].clone();
    c.confirm_inference(
        &scope,
        &format!("tachy-infer:infer-plan:demo@v1#sha256={}", "a".repeat(64)),
        &format!(
            "tachy-infer:backend-variant:reference@v1#sha256={}",
            "b".repeat(64)
        ),
    )
    .unwrap();
}

fn console() -> (Console, ReceiptSources) {
    let (mut c, sources) = Console::synthetic_with_receipts(10);
    install(&mut c);
    (c, sources)
}

fn assert_missing(view: &RolloutView<'_>) {
    assert!(!view.effective && !view.execution_allowed);
    for target in &view.targets {
        assert_eq!(target.coverage, Coverage::Missing);
        assert!(target.state.is_none());
    }
}

struct Review {
    operator: Session,
    first: Session,
    second: Session,
    draft: PlanDraft,
    plan: BoundPlan,
}
impl Review {
    fn new(c: &mut Console, key: &str, at: u64, kind: PrincipalType, nodes: usize) -> Self {
        let mut operator = c.session_for(kind, at).unwrap();
        let mut first = c.reviewer_session(Reviewer::First, at).unwrap();
        let mut second = c.reviewer_session(Reviewer::Second, at).unwrap();
        let scope = c.scopes(&operator, at).unwrap()[0].clone();
        for s in [&mut operator, &mut first, &mut second] {
            c.select(s, 0, &scope.digest().unwrap(), at).unwrap();
        }
        let mut draft: PlanDraft =
            serde_json::from_str(include_str!("../../../examples/plan-draft.json")).unwrap();
        draft.author = operator.subject().into();
        draft.idempotency_key = key.into();
        draft.target_nodes.truncate(nodes);
        let plan = c.preview(&operator, 1, &draft, at).unwrap();
        Self {
            operator,
            first,
            second,
            draft,
            plan,
        }
    }
    fn request(&self) -> PreviewForReview<'_> {
        PreviewForReview {
            proposer: &self.operator,
            generation: 1,
            draft: &self.draft,
            plan: &self.plan,
        }
    }
    fn approve(&self, c: &mut Console, now: u64) {
        let req = self.request();
        c.approve_preview(&self.first, 1, req, now).unwrap();
        let status = c.approve_preview(&self.second, 1, req, now).unwrap();
        assert!(status.review_complete && !status.execution_allowed);
    }
    fn reviewed(c: &mut Console) -> Self {
        let review = Self::new(c, "same-id", 10, PrincipalType::Human, 1);
        review.approve(c, 11);
        review
    }
    fn confirm(&self, c: &mut Console, sources: &ReceiptSources, view: &RolloutView<'_>, now: u64) {
        for target in [Loom, Data, EAST] {
            let event = Receipt {
                observed_at_ms: now,
                ..self.receipt(view, target)
            };
            c.observe_rollout(self.request(), &sources.source(target), &event, now)
                .unwrap();
        }
        assert!(c.rollout_status(self.request(), now).unwrap().effective);
    }
    fn receipt<'a>(&'a self, view: &'a RolloutView<'_>, recipient: Recipient<'a>) -> Receipt<'a> {
        Receipt {
            rollout_digest: &view.rollout_digest,
            recipient,
            plan_revision: &self.plan.plan_revision,
            policy_revision: &self.plan.scope.policy_revision,
            sequence: 1,
            observed_at_ms: 14,
            expires_at_ms: 30,
            state: Applied,
        }
    }
}

#[test]
fn ct_t09_t11_approval_and_delivery_are_not_applied_coverage() {
    let (mut c, sources) = console();
    let r = Review::new(&mut c, "ordered", 10, PrincipalType::Human, 2);
    let req = r.request();
    assert!(c.begin_rollout(req, 10).is_err());
    c.approve_preview(&r.first, 1, req, 11).unwrap();
    assert!(c.begin_rollout(req, 11).is_err());
    c.approve_preview(&r.second, 1, req, 12).unwrap();
    assert!(c.rollout_status(req, 12).is_err());
    let desired = c.begin_rollout(req, 13).unwrap();
    assert_eq!(desired.revision, 1);
    let names: Vec<_> = desired.targets.iter().map(|x| x.recipient).collect();
    assert_eq!(names, [Loom, Data, EAST, WEST]);
    assert_missing(&desired);
    for recipient in [Loom, Data, EAST] {
        let event = r.receipt(&desired, recipient);
        let source = sources.source(recipient);
        c.observe_rollout(req, &source, &event, 14).unwrap();
        c.observe_rollout(req, &source, &event, 14).unwrap();
        assert!(!c.rollout_status(req, 14).unwrap().effective);
    }
    let west = sources.source(WEST);
    let received = Receipt {
        state: Received,
        ..r.receipt(&desired, WEST)
    };
    c.observe_rollout(req, &west, &received, 14).unwrap();
    let partial = c.begin_rollout(req, 14).unwrap();
    assert!(!partial.effective);
    assert_eq!(partial.targets[3].state, Some(Received));
    assert_eq!(partial.rollout_digest, desired.rollout_digest);
    let applied = Receipt {
        state: Applied,
        sequence: 2,
        observed_at_ms: 15,
        expires_at_ms: 22,
        ..received
    };
    c.observe_rollout(req, &west, &applied, 15).unwrap();
    let all = c.rollout_status(req, 21).unwrap();
    assert!(all.effective && !all.execution_allowed);
    assert_eq!(all.valid_until_ms, 22);
    let expired = c.rollout_status(req, 22).unwrap();
    assert!(!expired.effective);
    assert_eq!(expired.targets[3].coverage, Coverage::Expired);
    assert_eq!(expired.targets[3].observed_at_ms, Some(15));
    assert!(c.observe_rollout(req, &west, &applied, 22).is_err());
    assert!(c.rollout_status(req, 21).is_err());
    assert!(!c.rollout_status(req, 22).unwrap().effective);
}

#[test]
fn ct_t04_t05_scope_source_target_versions_and_time_are_independent() {
    let (mut c, sources) = console();
    let (mut other, unrelated) = console();
    let r = Review::reviewed(&mut c);
    let f = Review::reviewed(&mut other);
    let req = r.request();
    let desired = c.begin_rollout(req, 13).unwrap();
    let event = r.receipt(&desired, EAST);
    let source = sources.source(EAST);
    assert_eq!(
        c.observe_rollout(req, &unrelated.source(EAST), &event, 14),
        Err(Denied)
    );
    assert_eq!(
        c.observe_rollout(req, &sources.source(Loom), &event, 14),
        Err(Denied)
    );
    assert_eq!(
        c.observe_rollout(f.request(), &source, &event, 14),
        Err(Denied)
    );
    for bad in [
        Receipt {
            recipient: WEST,
            ..event
        },
        Receipt {
            recipient: Warp("other"),
            ..event
        },
        Receipt {
            rollout_digest: &"0".repeat(64),
            ..event
        },
        Receipt {
            observed_at_ms: 12,
            ..event
        },
        Receipt {
            observed_at_ms: 15,
            ..event
        },
        Receipt {
            expires_at_ms: 14,
            ..event
        },
        Receipt {
            sequence: 0,
            ..event
        },
    ] {
        assert!(
            c.observe_rollout(req, &sources.source(bad.recipient), &bad, 14)
                .is_err()
        );
    }
    assert_missing(&c.rollout_status(req, 14).unwrap());
    c.observe_rollout(req, &source, &event, 14).unwrap();
    let wrong_plan = Receipt {
        sequence: 2,
        plan_revision: &"f".repeat(64),
        ..event
    };
    assert!(c.observe_rollout(req, &source, &wrong_plan, 15).is_err());
    let wrong_policy = Receipt {
        policy_revision: "policy-18",
        ..r.receipt(&desired, Data)
    };
    assert!(
        c.observe_rollout(req, &sources.source(Data), &wrong_policy, 15)
            .is_err()
    );
    let view = c.rollout_status(req, 15).unwrap();
    assert!(!view.effective);
    assert_ne!(view.targets[2].coverage, Coverage::Current);
}

#[test]
fn ct_t11_gap_conflict_or_disconnect_never_revalidates_an_old_applied_event() {
    for fault in ["gap", "conflict", "disconnect", "reject", "drain"] {
        let (mut c, sources) = console();
        let r = Review::reviewed(&mut c);
        let req = r.request();
        let view = c.begin_rollout(req, 13).unwrap();
        r.confirm(&mut c, &sources, &view, 14);
        let source = sources.source(EAST);
        let old = r.receipt(&view, EAST);
        let next = Receipt {
            sequence: 2,
            observed_at_ms: 15,
            ..old
        };
        let failed = match fault {
            "gap" => Receipt {
                sequence: 3,
                ..next
            },
            "conflict" => Receipt {
                expires_at_ms: 40,
                ..old
            },
            "disconnect" => Receipt {
                state: Disconnected,
                ..next
            },
            "reject" => Receipt {
                state: Rejected,
                ..next
            },
            "drain" => Receipt {
                state: Draining,
                ..next
            },
            _ => unreachable!(),
        };
        let observed = c.observe_rollout(req, &source, &failed, 15);
        if matches!(fault, "gap" | "conflict") {
            assert_eq!(observed, Err(Conflict));
        } else {
            observed.unwrap();
        }
        assert!(!c.rollout_status(req, 15).unwrap().effective, "{fault}");
        assert!(c.observe_rollout(req, &source, &old, 16).is_err());
        assert!(!c.rollout_status(req, 16).unwrap().effective);
        let renewed = Receipt {
            sequence: 3,
            observed_at_ms: 17,
            ..old
        };
        let result = c.observe_rollout(req, &source, &renewed, 17);
        if fault == "disconnect" {
            result.unwrap();
        } else {
            assert!(result.is_err());
        }
        assert_eq!(
            c.rollout_status(req, 17).unwrap().effective,
            fault == "disconnect"
        );
    }
}

#[test]
fn ct_t04_t10_roll_back_with_a_new_review_and_never_restore_the_old_receipts() {
    let (mut c, sources) = console();
    let r = Review::reviewed(&mut c);
    let competing = Review::new(&mut c, "pre-approved", 11, PrincipalType::Human, 1);
    competing.approve(&mut c, 11);
    let req = r.request();
    let original = c.begin_rollout(req, 13).unwrap();
    let old = r.receipt(&original, Loom);
    let loom = sources.source(Loom);
    c.observe_rollout(req, &loom, &old, 14).unwrap();
    assert_eq!(c.begin_rollout(competing.request(), 14), Err(Conflict));
    let mut edited = r.draft.clone();
    edited.target_nodes.push("spark-222-29-100-59".into());
    let changed = PreviewForReview {
        draft: &edited,
        ..req
    };
    assert!(c.begin_rollout(changed, 14).is_err());
    assert_eq!(c.rollout_status(req, 14).unwrap().revision, 1);
    let rollback = Review::new(&mut c, "recover", 15, PrincipalType::Human, 1);
    let next = rollback.request();
    assert!(c.begin_rollout(next, 15).is_err());
    rollback.approve(&mut c, 16);
    let revision = c.begin_rollout(next, 17).unwrap();
    assert_eq!(revision.revision, 2);
    assert_ne!(revision.rollout_digest, original.rollout_digest);
    assert!(!revision.effective && !revision.execution_allowed);
    assert!(c.rollout_status(req, 17).is_err());
    assert!(c.begin_rollout(req, 17).is_err());
    let stale = Receipt {
        observed_at_ms: 17,
        ..old
    };
    assert!(c.observe_rollout(next, &loom, &stale, 17).is_err());
    assert_missing(&c.rollout_status(next, 17).unwrap());
    rollback.confirm(&mut c, &sources, &revision, 18);
}

#[test]
fn ct_t05_t09_reauthorize_every_status_and_receipt_even_on_a_retry() {
    for fault in ["reviewer", "operator", "policy", "switch", "review-timeout"] {
        let (mut c, sources) = console();
        let mut r = Review::reviewed(&mut c);
        let req = PreviewForReview {
            proposer: &r.operator,
            generation: 1,
            draft: &r.draft,
            plan: &r.plan,
        };
        let view = c.begin_rollout(req, 13).unwrap();
        r.confirm(&mut c, &sources, &view, 14);
        let mut now = 15;
        match fault {
            "reviewer" => c.revoke_reviewer(Reviewer::Second),
            "operator" => c.revoke(PrincipalType::Human),
            "policy" => c.retire_policy_revision("policy-17").unwrap(),
            "switch" => {
                c.select(&mut r.first, 1, &r.plan.scope_digest, 15).unwrap();
            }
            "review-timeout" => now = c.approval_status(r.request(), 15).unwrap().expires_at_ms,
            _ => unreachable!(),
        }
        let req = r.request();
        assert!(c.rollout_status(req, now).is_err(), "{fault}");
        assert!(c.begin_rollout(req, now).is_err(), "{fault}");
        assert!(
            c.observe_rollout(req, &sources.source(EAST), &r.receipt(&view, EAST), now)
                .is_err(),
            "{fault}"
        );
    }
}

#[test]
fn ct_t09_a_model_preview_does_not_gain_operators_audit_access() {
    let (mut c, _) = console();
    let r = Review::new(&mut c, "agent", 10, PrincipalType::ModelAgent, 1);
    r.approve(&mut c, 11);
    assert_eq!(c.begin_rollout(r.request(), 12), Err(Denied));
    let mut ordinary = Console::synthetic(10);
    install(&mut ordinary);
    let review = Review::reviewed(&mut ordinary);
    assert!(ordinary.begin_rollout(review.request(), 12).is_err());
    let (mut unpinned, _) = Console::synthetic_with_receipts(10);
    let unsigned = Review::reviewed(&mut unpinned);
    assert_eq!(unpinned.begin_rollout(unsigned.request(), 12), Err(Denied));
}

#[test]
fn ct_t11_same_sequence_different_version_invalidates_previous_applied_cover() {
    let (mut c, sources) = console();
    let r = Review::reviewed(&mut c);
    let req = r.request();
    let view = c.begin_rollout(req, 13).unwrap();
    r.confirm(&mut c, &sources, &view, 14);
    let source = sources.source(EAST);
    let collision = Receipt {
        policy_revision: "policy-16",
        ..r.receipt(&view, EAST)
    };
    assert!(c.observe_rollout(req, &source, &collision, 15).is_err());
    let status = c.rollout_status(req, 15).unwrap();
    assert!(!status.effective);
    assert_eq!(status.targets[2].coverage, Coverage::Uncertain);
}

#[test]
fn ct_t10_a_new_view_cannot_vote_on_a_revision_before_it_was_installed() {
    let (mut c, _) = console();
    let current = Review::reviewed(&mut c);
    let req = current.request();
    c.begin_rollout(req, 30).unwrap();
    let mut late = c.session_for(PrincipalType::Human, 11).unwrap();
    c.select(&mut late, 0, &current.plan.scope_digest, 12)
        .unwrap();
    let mut restore = current.draft.clone();
    restore.idempotency_key = "restore".into();
    assert_eq!(c.preview(&late, 1, &restore, 13), Err(Denied));
    assert!(c.preview(&late, 1, &restore, 30).is_ok());
}

#[test]
fn ct_t11_restart_with_identical_labels_and_clocks_does_not_import_a_prior_report() {
    let (mut old, _) = console();
    let (mut new, sources) = console();
    let a = Review::reviewed(&mut old);
    let b = Review::reviewed(&mut new);
    assert_eq!(a.plan, b.plan);
    let prior = old.begin_rollout(a.request(), 13).unwrap();
    let latest = new.begin_rollout(b.request(), 13).unwrap();
    let east = sources.source(EAST);
    let old_event = a.receipt(&prior, EAST);
    assert_eq!(
        new.observe_rollout(b.request(), &east, &old_event, 14),
        Err(Denied)
    );
    new.observe_rollout(b.request(), &east, &b.receipt(&latest, EAST), 14)
        .unwrap();
}

#[test]
fn ct_t11_a_higher_sequence_cannot_renew_a_stale_observation() {
    for (state, at, arrival) in [
        (Disconnected, 14, 16),
        (Disconnected, 15, 16),
        (Applied, 17, 30),
    ] {
        let (mut c, sources) = console();
        let r = Review::reviewed(&mut c);
        let req = r.request();
        let view = c.begin_rollout(req, 13).unwrap();
        r.confirm(&mut c, &sources, &view, 14);
        let east = sources.source(EAST);
        let old = r.receipt(&view, EAST);
        let update = Receipt {
            state,
            sequence: 2,
            observed_at_ms: 15,
            ..old
        };
        c.observe_rollout(req, &east, &update, 15).unwrap();
        let replay = Receipt {
            sequence: 3,
            observed_at_ms: at,
            expires_at_ms: 50,
            ..old
        };
        assert_eq!(
            c.observe_rollout(req, &east, &replay, arrival),
            Err(Conflict)
        );
        let status = c.rollout_status(req, arrival).unwrap();
        assert!(!status.effective);
        assert_eq!(status.targets[2].coverage, Coverage::Uncertain);
    }
}

#[path = "rollout/progress.rs"]
mod progress;
