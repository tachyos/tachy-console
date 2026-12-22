use loom_core::{
    Admission, Cell, ProfileRef, ResourceUsage, RootBudget, Run, RunKind, RunState,
    facts::quality::*,
};
use tachy_console_api::tenancy::{AccessError, Console, PreviewForReview, PrincipalType, Reviewer};
use tachy_console_contracts::PlanDraft;
use tachy_contract_ref::canonical_digest;

#[test]
fn quality_requires_live_plan_admission_review_and_current_usage() {
    reviewed(RunKind::Inference, true);
}

#[test]
fn inference_needs_confirmed_pair_even_with_a_real_scoped_loom_ledger() {
    reviewed(RunKind::Inference, false);
}

#[test]
fn agent_output_is_not_a_completed_task_until_loom_succeeds() {
    reviewed(RunKind::Agent, false);
}

fn reviewed(kind: RunKind, confirm: bool) {
    let mut c = Console::synthetic(10);
    let mut s = c.session_for(PrincipalType::Human, 10).unwrap();
    let a = c.scopes(&s, 10).unwrap()[0].clone();
    let g = c.select(&mut s, 0, &a.digest().unwrap(), 10).unwrap();
    if confirm {
        let plan = "tachy-infer:infer-plan:p1@v1#sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let backend = "tachy-infer:backend-variant:b1@v1#sha256=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        c.confirm_inference(&a, plan, backend).unwrap();
    }
    let mut d: PlanDraft =
        serde_json::from_str(include_str!("../../../examples/plan-draft.json")).unwrap();
    d.target_nodes.truncate(1);
    let p = c.preview(&s, g, &d, 10).unwrap();
    let r = PreviewForReview {
        proposer: &s,
        generation: g,
        draft: &d,
        plan: &p,
    };
    let mut reviewers = Vec::new();
    for who in [Reviewer::First, Reviewer::Second] {
        let mut reviewer = c.reviewer_session(who, 10).unwrap();
        let rg = c.select(&mut reviewer, 0, &p.scope_digest, 10).unwrap();
        c.approve_preview(&reviewer, rg, r, 10).unwrap();
        reviewers.push(reviewer);
    }
    let review = c.approval_status(r, 10).unwrap();
    let execution = canonical_digest(
        "ct0/execute/v1",
        &[
            if kind == RunKind::Inference {
                b"inference"
            } else {
                b"agent"
            },
            b"root",
            d.idempotency_key.as_bytes(),
            p.intent_digest.as_bytes(),
            p.scope_digest.as_bytes(),
            review.review_digest.as_bytes(),
            s.subject().as_bytes(),
            d.requested_profile.as_bytes(),
            b"r1",
        ],
    )
    .unwrap();
    let auth = Admission {
        scope: a.as_ref(),
        principal: s.subject(),
        intent_digest: &execution,
        not_before_ms: 11,
        expires_at_ms: 100,
        revocation_epoch: 1,
    };
    let build = |grant: &Admission| {
        let mut cell = Cell::new("test");
        let run = Run::new(
            "root",
            kind.clone(),
            "tenant-a",
            ProfileRef {
                id: d.requested_profile.clone(),
                revision: "r1".into(),
            },
            &d.idempotency_key,
            RootBudget {
                gpu_seconds: 1.0,
                max_children: 0,
                max_inflight_tools: 1,
                max_event_bytes: 4096,
                max_state_bytes: 4096,
            },
        );
        cell.submit_scoped(run, grant, 1, 12).unwrap();
        for state in [RunState::Queued, RunState::Active] {
            cell.transition_scoped("root", 0, state, grant, 1, 13)
                .unwrap();
        }
        cell
    };
    let mut cell = build(&auth);
    let ctx = QualityContext {
        cell: &cell,
        auth: &auth,
        current_revocation_epoch: 1,
        now_ms: 15,
        run_id: "root",
    };
    let mut ledger = QualityLedger::new(2).unwrap();
    let wrong = Admission {
        intent_digest: &p.intent_digest,
        ..auth
    };
    let wrong_cell = build(&wrong);
    let fake = QualityContext {
        cell: &wrong_cell,
        auth: &wrong,
        ..ctx
    };
    assert!(c.quality(r, &mut ledger, &fake, 15).is_err());
    assert!(c.quality(r, &mut ledger, &ctx, 16).is_err());
    assert!(
        c.quality(
            r,
            &mut ledger,
            &QualityContext {
                current_revocation_epoch: 2,
                ..ctx
            },
            15
        )
        .is_err()
    );
    assert!(c.quality(r, &mut ledger, &ctx, 15).is_err());
    let output = "e".repeat(64);
    let execution_digest = "b".repeat(64);
    let proof = canonical_digest(
        "infer/result/v1",
        &[execution_digest.as_bytes(), output.as_bytes()],
    )
    .unwrap();
    let usage = AttemptUsage {
        scope: auth.scope,
        run_id: "root",
        run_epoch: 0,
        revocation_epoch: 1,
        attempt: 1,
        completion_id: "c1",
        execution_digest: &execution_digest,
        resource_usage: ResourceUsage {
            gpu_millis: 12,
            ..Default::default()
        },
        outcome: AttemptOutcome::Published(Publication {
            output_digest: &output,
            verification_digest: &proof,
            draft_digest: None,
            rule_revision: "rule-1",
            accepted_output_units: 6,
        }),
    };
    ledger.record(&ctx, &usage).unwrap();
    if kind == RunKind::Inference && !confirm {
        assert_eq!(
            c.quality(r, &mut ledger, &ctx, 15),
            Err(AccessError::Denied)
        );
        return;
    }
    for forged in [
        Admission {
            not_before_ms: 16,
            ..auth
        },
        Admission {
            expires_at_ms: 15,
            ..auth
        },
        Admission {
            expires_at_ms: review.expires_at_ms + 1,
            ..auth
        },
        Admission {
            principal: "human:different",
            ..auth
        },
    ] {
        assert_eq!(
            c.quality(
                r,
                &mut ledger,
                &QualityContext {
                    auth: &forged,
                    ..ctx
                },
                15
            ),
            Err(AccessError::Denied)
        );
    }
    let mut changed = p.clone();
    changed.plan_revision.push('0');
    assert!(
        c.quality(
            PreviewForReview {
                plan: &changed,
                ..r
            },
            &mut ledger,
            &ctx,
            15
        )
        .is_err()
    );
    let pending = c.quality(r, &mut ledger, &ctx, 15).unwrap();
    assert_eq!(
        (
            pending.pending,
            pending.qualified_output_units,
            pending.qualified_tasks
        ),
        (1, 0, 0)
    );
    let digest = usage.subject_digest().unwrap();
    let result = QualityResult {
        run_epoch: 0,
        attempt: 1,
        subject_digest: &digest,
        output_digest: &output,
        draft_digest: None,
        rule_revision: "rule-1",
        revision: 1,
        verdict: QualityVerdict::Qualified,
    };
    ledger.evaluate(&ctx, &result).unwrap();
    let qualified = c.quality(r, &mut ledger, &ctx, 15).unwrap();
    if kind == RunKind::Agent {
        assert_eq!(
            (
                qualified.status,
                qualified.qualified_tasks,
                qualified.qualified_output_units
            ),
            ("awaiting_completion", 0, 0)
        );
        for state in [RunState::Completing, RunState::Succeeded] {
            cell.transition_scoped("root", 0, state, &auth, 1, 16)
                .unwrap();
        }
        let end = QualityContext {
            cell: &cell,
            auth: &auth,
            current_revocation_epoch: 1,
            now_ms: 16,
            run_id: "root",
        };
        let completed = c.quality(r, &mut ledger, &end, 16).unwrap();
        assert_eq!(
            (
                completed.status,
                completed.qualified_tasks,
                completed.qualified_output_units
            ),
            ("qualified", 1, 0)
        );
        assert_eq!(qualified.resource_usage, completed.resource_usage);
        return;
    }
    assert_eq!(
        (qualified.quality_revision, qualified.qualified_output_units),
        (1, 6)
    );
    // A second writer in the same Cell is denied. Exercise the Console
    // independently with separate, internally valid sources having the same
    // scope, principal, names and generation but conflicting evidence.
    let mut fork = QualityLedger::new(2).unwrap();
    assert!(fork.record(&ctx, &usage).is_err());
    // A restarted source may reconstruct every prior fact correctly and
    // still have no authority to issue the next evaluator revision.
    let restored_cell = build(&auth);
    let restored_ctx = QualityContext {
        cell: &restored_cell,
        ..ctx
    };
    let mut restored = QualityLedger::new(2).unwrap();
    restored.record(&restored_ctx, &usage).unwrap();
    restored.evaluate(&restored_ctx, &result).unwrap();
    restored
        .evaluate(
            &restored_ctx,
            &QualityResult {
                revision: 2,
                verdict: QualityVerdict::Failed,
                ..result
            },
        )
        .unwrap();
    assert_eq!(
        c.quality(r, &mut restored, &restored_ctx, 15),
        Err(AccessError::Denied)
    );
    assert_eq!(c.quality(r, &mut ledger, &ctx, 15).unwrap(), qualified);
    let replacement_cell = build(&auth);
    let replacement_ctx = QualityContext {
        cell: &replacement_cell,
        ..ctx
    };
    let mut replacement = QualityLedger::new(2).unwrap();
    replacement.record(&replacement_ctx, &usage).unwrap();
    replacement
        .evaluate(
            &replacement_ctx,
            &QualityResult {
                verdict: QualityVerdict::Failed,
                ..result
            },
        )
        .unwrap();
    assert_eq!(
        c.quality(r, &mut replacement, &replacement_ctx, 15),
        Err(AccessError::Denied)
    );
    let mut repriced = usage.clone();
    repriced.resource_usage.gpu_millis += 1;
    let cost_digest = repriced.subject_digest().unwrap();
    let conflict_cell = build(&auth);
    let conflict_ctx = QualityContext {
        cell: &conflict_cell,
        ..ctx
    };
    let mut conflict = QualityLedger::new(2).unwrap();
    conflict.record(&conflict_ctx, &repriced).unwrap();
    conflict
        .evaluate(
            &conflict_ctx,
            &QualityResult {
                subject_digest: &cost_digest,
                ..result
            },
        )
        .unwrap();
    assert_eq!(
        c.quality(r, &mut conflict, &conflict_ctx, 15),
        Err(AccessError::Denied)
    );
    assert_eq!(c.quality(r, &mut ledger, &ctx, 15).unwrap(), qualified);
    let stale_cell = build(&auth);
    let stale_ctx = QualityContext {
        cell: &stale_cell,
        auth: &auth,
        current_revocation_epoch: 1,
        run_id: "root",
        now_ms: 15,
    };
    let mut stale = QualityLedger::new(2).unwrap();
    stale.record(&stale_ctx, &usage).unwrap();
    stale.evaluate(&stale_ctx, &result).unwrap();
    let later = QualityContext { now_ms: 16, ..ctx };
    ledger
        .evaluate(
            &later,
            &QualityResult {
                revision: 2,
                verdict: QualityVerdict::Withdrawn,
                ..result
            },
        )
        .unwrap();
    let withdrawn = c.quality(r, &mut ledger, &later, 16).unwrap();
    let stale_later = QualityContext {
        now_ms: 16,
        ..stale_ctx
    };
    assert_eq!(
        (withdrawn.quality_revision, withdrawn.qualified_output_units),
        (2, 0)
    );
    assert_eq!(withdrawn.resource_usage, pending.resource_usage);
    assert_eq!(withdrawn.late_attempts, 0);
    assert!(!withdrawn.resource_usage_partial);
    assert!(!withdrawn.execution_allowed);
    assert!(c.quality(r, &mut stale, &stale_later, 16).is_err());
    for revision in 2..=3 {
        stale
            .evaluate(&stale_later, &QualityResult { revision, ..result })
            .unwrap();
        assert!(c.quality(r, &mut stale, &stale_later, 16).is_err());
    }
    assert_eq!(c.quality(r, &mut ledger, &later, 16).unwrap(), withdrawn);
    // Pausing hides the evaluator fields, but must not clear the terminal
    // decision if an older source attempts to reappear under a later revision.
    let unrelated = build(&auth);
    assert_eq!(
        c.quality(
            r,
            &mut ledger,
            &QualityContext {
                cell: &unrelated,
                ..later
            },
            16
        ),
        Err(AccessError::Denied)
    );
    cell.transition_scoped("root", 0, RunState::Pausing, &auth, 1, 16)
        .unwrap();
    let later = QualityContext {
        cell: &cell,
        auth: &auth,
        current_revocation_epoch: 1,
        now_ms: 16,
        run_id: "root",
    };
    let hidden = c.quality(r, &mut ledger, &later, 16).unwrap();
    assert_eq!(
        (hidden.status, hidden.qualified_output_units),
        ("unqualified", 0)
    );
    assert_eq!(hidden.resource_usage, withdrawn.resource_usage);
    assert_eq!(
        c.quality(r, &mut stale, &stale_later, 16),
        Err(AccessError::Denied)
    );
    c.revoke_reviewer(Reviewer::Second);
    assert_eq!(
        c.quality(r, &mut ledger, &later, 16),
        Err(AccessError::Denied)
    );
}

#[test]
fn policy_retirement_clears_model_and_operator_quality() {
    let mut c = Console::synthetic(10);
    c.install_quality_examples(10).unwrap();
    let mut model = c.session_for(PrincipalType::ModelAgent, 10).unwrap();
    let mut human = c.session_for(PrincipalType::Human, 10).unwrap();
    let scope = c.scopes(&model, 10).unwrap()[0].clone();
    for s in [&mut human, &mut model] {
        c.select(s, 0, &scope.digest().unwrap(), 10).unwrap();
        assert!(c.quality_overview(s, 1, 10).is_ok());
    }
    c.retire_policy_revision(&scope.policy_revision).unwrap();
    for s in [&human, &model] {
        assert_eq!(c.quality_overview(s, 1, 11), Err(AccessError::Denied));
    }
}

#[test]
fn fixture_quality_is_an_authorized_read_only_projection_not_a_session_default() {
    let mut c = Console::synthetic(10);
    let mut s = c.session_for(PrincipalType::Human, 10).unwrap();
    let scopes = c.scopes(&s, 10).unwrap().to_vec();
    let key = scopes[0].digest().unwrap();
    let g = c.select(&mut s, 0, &key, 10).unwrap();
    assert!(c.quality_overview(&s, g, 10).is_err());
    assert!(c.install_quality_examples(9).is_err());
    assert!(c.install_quality_examples(11).is_err());
    c.install_quality_examples(10).unwrap();
    assert!(c.install_quality_examples(10).is_err());
    let rows = c.quality_overview(&s, g, 11).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows, c.quality_overview(&s, g, 11).unwrap());
    assert_eq!(
        (
            rows[0].factory,
            rows[0].status,
            rows[0].qualified_output_units
        ),
        ("token", "qualified", 24)
    );
    assert_eq!(
        (rows[1].factory, rows[1].status, rows[1].pending),
        ("agent", "pending", 1)
    );
    assert!(
        rows.iter()
            .all(|v| v.scope == scopes[0] && !v.execution_allowed)
    );
    assert!(c.quality_overview(&s, g, 10).is_err());
    let a2 = c
        .select(&mut s, g, &scopes[1].digest().unwrap(), 12)
        .unwrap();
    assert!(c.quality_overview(&s, g, 12).is_err());
    let archive = c.quality_overview(&s, a2, 12).unwrap();
    assert_eq!(archive[0].status, "withdrawn");
    assert_eq!(archive[0].quality_revision, 2);
    assert_eq!(archive[0].qualified_output_units, 0);
    assert!(archive[0].resource_usage.gpu_millis > 0);
    assert_eq!(archive[1].qualified_tasks, 1);
    assert!(archive.iter().all(|v| v.scope == scopes[1]));
    let b = c
        .select(&mut s, a2, &scopes[2].digest().unwrap(), 13)
        .unwrap();
    let other = c.quality_overview(&s, b, 13).unwrap();
    assert!(other.iter().all(|v| v.scope == scopes[2]));
    assert_eq!(other[0].pending, 1);
    assert_eq!(other[1].status, "withdrawn");
    assert_eq!(other[1].qualified_tasks, 0);
    c.revoke(PrincipalType::Human);
    assert!(c.quality_overview(&s, b, 13).is_err());
}

#[test]
fn only_direct_operator_or_specifically_delegated_model_can_see_fixture_quality() {
    let mut c = Console::synthetic(10);
    c.install_quality_examples(10).unwrap();
    let mut model = c.session_for(PrincipalType::ModelAgent, 10).unwrap();
    let key = c.scopes(&model, 10).unwrap()[0].digest().unwrap();
    let mut service = c.session_for(PrincipalType::Service, 10).unwrap();
    let mut reviewer = c.reviewer_session(Reviewer::First, 10).unwrap();
    let other = Console::synthetic(10);
    let mut wrong = other.session_for(PrincipalType::Human, 10).unwrap();
    other.select(&mut wrong, 0, &key, 10).unwrap();
    assert!(c.quality_overview(&wrong, 1, 10).is_err());
    for s in [&mut service, &mut reviewer] {
        let g = c.select(s, 0, &key, 10).unwrap();
        assert!(c.quality_overview(s, g, 10).is_err());
    }
    assert!(c.quality_overview(&model, 0, 10).is_err());
    let g = c.select(&mut model, 0, &key, 10).unwrap();
    let rows = c.quality_overview(&model, g, 10).unwrap();
    assert_eq!(rows[0].valid_until_ms, model.expires_at_ms());
    assert!(
        c.quality_overview(&model, g, model.expires_at_ms())
            .is_err()
    );
    c.revoke(PrincipalType::ModelAgent);
    assert!(c.quality_overview(&model, g, 10).is_err());
}
