use tachy_console_api::tenancy::{
    AccessError, BoundPlan, Console, PreviewForReview, PrincipalType, Reviewer, Session,
};
use tachy_console_contracts::PlanDraft;

const NOW: u64 = 50_000;
struct Setup {
    console: Console,
    proposer: Session,
    first: Session,
    second: Session,
    draft: PlanDraft,
    plan: BoundPlan,
}

fn setup(kind: PrincipalType) -> Setup {
    let mut console = Console::synthetic(NOW);
    let mut proposer = console.session_for(kind, NOW).unwrap();
    let mut first = console.reviewer_session(Reviewer::First, NOW).unwrap();
    let mut second = console.reviewer_session(Reviewer::Second, NOW).unwrap();
    let scope = console.scopes(&proposer, NOW).unwrap()[0].digest().unwrap();
    for s in [&mut proposer, &mut first, &mut second] {
        assert_eq!(console.select(s, 0, &scope, NOW), Ok(1));
    }
    let mut draft: PlanDraft =
        serde_json::from_str(include_str!("../../../examples/plan-draft.json")).unwrap();
    draft.author = proposer.subject().into();
    draft.target_nodes.truncate(1);
    let plan = console.preview(&proposer, 1, &draft, NOW).unwrap();
    Setup {
        console,
        proposer,
        first,
        second,
        draft,
        plan,
    }
}

#[test]
fn two_live_independent_humans_only_review_the_exact_preview() {
    let Setup {
        mut console,
        proposer,
        mut first,
        second,
        mut draft,
        plan,
    } = setup(PrincipalType::Human);
    let proposal = PreviewForReview {
        proposer: &proposer,
        generation: 1,
        draft: &draft,
        plan: &plan,
    };
    assert_eq!(
        console
            .approval_status(proposal, NOW)
            .unwrap()
            .valid_approvals,
        0
    );
    assert_eq!(
        console.approve_preview(&proposer, 1, proposal, NOW),
        Err(AccessError::Denied)
    );
    assert_eq!(
        console.approve_preview(&first, 0, proposal, NOW),
        Err(AccessError::Denied)
    );
    assert!(console.preview(&first, 1, &draft, NOW).is_err());
    assert!(
        console
            .query(
                &mut first,
                1,
                tachy_console_api::tenancy::Query::Overview,
                1,
                None,
                NOW
            )
            .is_err()
    );
    let first_vote = console.approve_preview(&first, 1, proposal, NOW).unwrap();
    assert_eq!(first_vote.valid_approvals, 1);
    assert!(!first_vote.review_complete && !first_vote.execution_allowed);
    let mut same = console.reviewer_session(Reviewer::First, NOW).unwrap();
    console
        .select(&mut same, 0, &plan.scope_digest, NOW)
        .unwrap();
    assert_eq!(
        console.approve_preview(&same, 1, proposal, NOW),
        Err(AccessError::Conflict)
    );
    let mut edited = plan.clone();
    edited.scope.policy_revision = "policy-18".into();
    let mismatch = PreviewForReview {
        plan: &edited,
        ..proposal
    };
    assert!(console.approve_preview(&second, 1, mismatch, NOW).is_err());
    assert_eq!(console.approval_status(proposal, NOW).unwrap(), first_vote);
    let complete = console
        .approve_preview(&second, 1, proposal, NOW + 1)
        .unwrap();
    assert_eq!(complete.valid_approvals, 2);
    assert!(complete.review_complete && !complete.execution_allowed);
    assert_ne!(first_vote.review_digest, complete.review_digest);
    assert_eq!(
        console.approval_status(proposal, NOW + 1).unwrap(),
        complete
    );
    draft.target_nodes.push("spark-222-29-100-59".into());
    let changed = PreviewForReview {
        proposer: &proposer,
        generation: 1,
        draft: &draft,
        plan: &plan,
    };
    assert!(console.approval_status(changed, NOW + 2).is_err());
}

#[test]
fn delegations_and_out_of_scope_sessions_cannot_vote_or_observe_a_prior_review() {
    let Setup {
        mut console,
        proposer,
        first,
        second,
        draft,
        plan,
    } = setup(PrincipalType::ModelAgent);
    let proposal = PreviewForReview {
        proposer: &proposer,
        generation: 1,
        draft: &draft,
        plan: &plan,
    };
    for kind in [
        PrincipalType::Human,
        PrincipalType::ModelAgent,
        PrincipalType::Service,
    ] {
        let mut s = console.session_for(kind, NOW).unwrap();
        console.select(&mut s, 0, &plan.scope_digest, NOW).unwrap();
        assert_eq!(
            console.approve_preview(&s, 1, proposal, NOW),
            Err(AccessError::Denied)
        );
    }
    let foreign = Console::synthetic(NOW);
    let mut outside = foreign.reviewer_session(Reviewer::First, NOW).unwrap();
    foreign
        .select(&mut outside, 0, &plan.scope_digest, NOW)
        .unwrap();
    assert_eq!(
        console.approve_preview(&outside, 1, proposal, NOW),
        Err(AccessError::Denied)
    );
    console.approve_preview(&first, 1, proposal, NOW).unwrap();
    let complete = console.approve_preview(&second, 1, proposal, NOW).unwrap();
    assert!(complete.review_complete && !complete.execution_allowed);
    console.revoke_reviewer(Reviewer::Second);
    assert!(console.approval_status(proposal, NOW).is_err());
    assert!(console.approve_preview(&second, 1, proposal, NOW).is_err());
    assert!(console.reviewer_session(Reviewer::Second, NOW).is_err());
    console.revoke(PrincipalType::Human);
    assert!(console.approval_status(proposal, NOW).is_err());
}

#[test]
fn switching_dropping_or_expiring_any_participant_invalidates_the_review() {
    for change in ["drop", "switch", "expiry", "policy", "reselect", "revoke"] {
        let Setup {
            mut console,
            mut proposer,
            first,
            mut second,
            draft,
            plan,
        } = setup(PrincipalType::Human);
        let proposal = PreviewForReview {
            proposer: &proposer,
            generation: 1,
            draft: &draft,
            plan: &plan,
        };
        console.approve_preview(&first, 1, proposal, NOW).unwrap();
        let status = console
            .approve_preview(&second, 1, proposal, NOW + 1)
            .unwrap();
        assert!(status.review_complete);
        let mut now = NOW + 1;
        let mut generation = 1;
        match change {
            "drop" => drop(second),
            "switch" => {
                console
                    .select(&mut second, 1, &plan.scope_digest, now)
                    .unwrap();
            }
            "expiry" => {
                assert!(status.expires_at_ms < plan.expires_at_ms);
                now = status.expires_at_ms;
                assert!(console.approval_status(proposal, now - 1).is_ok());
            }
            "policy" => {
                console
                    .retire_policy_revision(&plan.scope.policy_revision)
                    .unwrap();
            }
            "reselect" => {
                generation = console
                    .select(&mut proposer, 1, &plan.scope_digest, now)
                    .unwrap();
            }
            "revoke" => console.revoke(PrincipalType::Human),
            _ => unreachable!(),
        }
        let fresh = PreviewForReview {
            proposer: &proposer,
            generation,
            draft: &draft,
            plan: &plan,
        };
        assert!(console.approval_status(fresh, now).is_err(), "{change}");
        assert!(
            console.approve_preview(&first, 1, fresh, now).is_err(),
            "{change}"
        );
    }
}

#[test]
fn two_valid_previews_cannot_exchange_votes_between_projects_or_proposer_sessions() {
    let Setup {
        mut console,
        proposer,
        mut first,
        second,
        draft,
        plan,
    } = setup(PrincipalType::Human);
    let original = PreviewForReview {
        proposer: &proposer,
        generation: 1,
        draft: &draft,
        plan: &plan,
    };
    let first_vote = console.approve_preview(&first, 1, original, NOW).unwrap();
    let mut other = console.session_for(PrincipalType::Human, NOW).unwrap();
    console
        .select(&mut other, 0, &plan.scope_digest, NOW)
        .unwrap();
    let wrong_session = PreviewForReview {
        proposer: &other,
        ..original
    };
    assert!(console.approval_status(wrong_session, NOW).is_err());
    assert!(
        console
            .approve_preview(&second, 1, wrong_session, NOW)
            .is_err()
    );
    let b = console.scopes(&other, NOW).unwrap()[2].digest().unwrap();
    console.select(&mut other, 1, &b, NOW).unwrap();
    let mut d = draft.clone();
    d.tenant_id = "tenant-b".into();
    let p = console.preview(&other, 2, &d, NOW).unwrap();
    let unrelated = PreviewForReview {
        proposer: &other,
        generation: 2,
        draft: &d,
        plan: &p,
    };
    assert_eq!(
        console
            .approval_status(unrelated, NOW)
            .unwrap()
            .valid_approvals,
        0
    );
    assert!(console.select(&mut first, 1, &b, NOW).is_err());
    assert!(console.approve_preview(&second, 1, unrelated, NOW).is_err());
    assert_eq!(console.approval_status(original, NOW).unwrap(), first_vote);
    assert!(console.retire_policy_revision("policy-16").is_err());
    assert_eq!(console.approval_status(original, NOW).unwrap(), first_vote);
}

#[test]
fn revoked_or_lapsed_first_vote_blocks_second_vote_and_review_status() {
    for revoke in [true, false] {
        let Setup {
            mut console,
            proposer,
            first,
            second,
            draft,
            plan,
        } = setup(PrincipalType::Human);
        let original = PreviewForReview {
            proposer: &proposer,
            generation: 1,
            draft: &draft,
            plan: &plan,
        };
        let vote = console
            .approve_preview(&first, 1, original, NOW + 1)
            .unwrap();
        assert!(console.approval_status(original, NOW).is_err());
        let now = if revoke {
            console.revoke_reviewer(Reviewer::First);
            NOW + 2
        } else {
            vote.expires_at_ms
        };
        assert_eq!(
            console.approve_preview(&second, 1, original, now),
            Err(AccessError::Denied)
        );
        assert_eq!(
            console.approval_status(original, now),
            Err(AccessError::Denied)
        );
    }
}

#[test]
fn legacy_command_simulator_cannot_import_a_scoped_preview_as_authority() {
    use tachy_console_policy::{
        CommandAction, ControlProposal, PolicyEngine, PolicyError, Principal, ProposalState,
        RiskLevel,
    };
    let Setup {
        mut console,
        proposer,
        first,
        second,
        draft,
        plan,
    } = setup(PrincipalType::Human);
    let request = PreviewForReview {
        proposer: &proposer,
        generation: 1,
        draft: &draft,
        plan: &plan,
    };
    console.approve_preview(&first, 1, request, NOW).unwrap();
    let status = console.approve_preview(&second, 1, request, NOW).unwrap();
    assert!(status.review_complete && !status.execution_allowed);
    let simulator = PolicyEngine::new("v1");
    let mut cmd = ControlProposal::new(
        &plan.plan_id,
        Principal {
            principal_type: PrincipalType::Human,
            id: proposer.subject().into(),
        },
        "run:x",
        CommandAction::MigrateRun,
        "v1",
        RiskLevel::High,
        plan.expires_at_ms,
    );
    assert_eq!(cmd.policy_check(NOW, "v1"), Err(PolicyError::InvalidAction));
    cmd.proposal_id = "legacy-proposal".into();
    cmd.subject_ref = plan.plan_id.clone();
    assert_eq!(cmd.policy_check(NOW, "v1"), Err(PolicyError::InvalidAction));
    cmd.state = ProposalState::Approved;
    assert_eq!(
        simulator.begin_execution(&mut cmd, NOW, "v1"),
        Err(PolicyError::ApprovalRequired)
    );
    assert_eq!(console.approval_status(request, NOW).unwrap(), status);
}
