//! CT-T09. All inputs come from the local synthetic Console.
use tachy_console_api::tenancy::{
    AccessError::{Capacity, Denied},
    Console, PrincipalType, Query, Reviewer, Session,
};

fn selected(c: &Console, who: PrincipalType, index: usize) -> Session {
    let mut s = c.session_for(who, 10).unwrap();
    let digest = c.scopes(&s, 10).unwrap()[index].digest().unwrap();
    c.select(&mut s, 0, &digest, 11).unwrap();
    s
}

#[test]
fn mixed_batches_deny_every_order_without_consuming_the_valid_entries() {
    let c = Console::synthetic(10);
    let mut a = selected(&c, PrincipalType::Human, 0);
    let one = c.capture_overview(&mut a, 1, 12).unwrap();
    let two = c.capture_overview(&mut a, 1, 13).unwrap();
    let batch = [one.clone(), two.clone()];
    let baseline = c.proposal_context(&a, 1, &batch, 13).unwrap();
    assert_eq!(baseline.history_len(), 2);
    assert_eq!(baseline.expires_at_ms(), 30_012);
    assert_eq!(c.proposal_context(&a, 1, &[], 13), Err(Denied));
    assert_eq!(
        c.proposal_context(&a, 1, &[one.clone(), one.clone()], 13),
        Err(Denied)
    );
    for (who, index) in [
        (PrincipalType::Human, 0),
        (PrincipalType::Human, 1),
        (PrincipalType::Human, 2),
        (PrincipalType::ModelAgent, 0),
        (PrincipalType::Service, 0),
    ] {
        let mut b = selected(&c, who, index);
        let foreign = c.capture_overview(&mut b, 1, 12).unwrap();
        for mixed in [
            vec![foreign.clone(), one.clone()],
            vec![one.clone(), foreign.clone(), two.clone()],
            vec![two.clone(), foreign.clone()],
        ] {
            assert_eq!(c.proposal_context(&a, 1, &mixed, 13), Err(Denied));
        }
        assert_eq!(c.proposal_context(&b, 1, &batch, 13), Err(Denied));
        assert!(c.proposal_context(&b, 1, &[foreign], 13).is_ok());
        assert_eq!(c.proposal_context(&a, 1, &batch, 13).unwrap(), baseline);
    }
    let other = Console::synthetic(10);
    assert_eq!(other.proposal_context(&a, 1, &batch, u64::MAX), Err(Denied));
    assert_eq!(c.proposal_context(&a, 1, &batch, 13).unwrap(), baseline);
}

#[test]
fn reselect_even_same_scope_and_return_from_another_project_discard_history() {
    let c = Console::synthetic(10);
    let mut s = selected(&c, PrincipalType::Human, 0);
    let ids: Vec<_> = c
        .scopes(&s, 11)
        .unwrap()
        .iter()
        .map(|x| x.digest().unwrap())
        .collect();
    let mut old = c.capture_overview(&mut s, 1, 12).unwrap();
    for i in [0, 1, 0, 2, 0] {
        let g = s.generation();
        let next = c.select(&mut s, g, &ids[i], 14).unwrap();
        assert_eq!(
            c.proposal_context(&s, g, std::slice::from_ref(&old), u64::MAX),
            Err(Denied)
        );
        let fresh = c.capture_overview(&mut s, next, 14).unwrap();
        assert_eq!(
            c.proposal_context(&s, next, &[fresh.clone(), old], 14),
            Err(Denied)
        );
        let ctx = c
            .proposal_context(&s, next, std::slice::from_ref(&fresh), 14)
            .unwrap();
        assert!(ctx.sections()[1].contains(&s.active().unwrap().project_id));
        old = fresh;
    }
}

#[test]
fn model_receives_exact_six_sections_and_only_its_overview() {
    let c = Console::synthetic(10);
    let mut s = selected(&c, PrincipalType::ModelAgent, 0);
    assert_eq!(c.scopes(&s, 12).unwrap().len(), 1);
    let human = selected(&c, PrincipalType::Human, 0);
    let other = c.scopes(&human, 12).unwrap()[2].digest().unwrap();
    assert_eq!(c.select(&mut s, 1, &other, 12), Err(Denied));
    assert!(c.query(&mut s, 1, Query::Nodes, 1, None, 12).is_err());
    let h = c.capture_overview(&mut s, 1, 13).unwrap();
    assert_eq!(format!("{h:?}"), "OverviewHistory(..)");
    let ctx = c.proposal_context(&s, 1, &[h], 14).unwrap();
    assert!(!ctx.execution_allowed());
    assert_eq!(format!("{ctx:?}"), "ProposalContext(..)");
    let [core, caller, target, tools, task, schema] = ctx.sections();
    assert_eq!(
        core.as_bytes(),
        include_bytes!("../../../prompts/defaults/core_principles_reminder.md")
    );
    for field in [
        "caller_identity_and_scope",
        "subject=model:planner",
        "delegator=human:operator",
        "tenant_id=tenant-a",
        "project_id=campus",
        "isolation_domain=campus-retrieval",
        "policy_revision=policy-17",
        "purpose=overview",
        "expires_at_ms=30013",
        "revocation_epoch=0",
        "allowed_tools=[]",
    ] {
        assert!(caller.contains(field), "missing {field}");
    }
    for field in [
        "target_snapshot_and_version",
        "synthetic-overview/v1",
        "observed_at_ms=10",
        "captured_at_ms=13",
        "token=preview-only",
        "agent=preview-only",
    ] {
        assert!(target.contains(field), "missing {field}");
    }
    assert!(tools.starts_with("allowed_tools_and_scopes"));
    assert!(tools.contains("allowed_tools=[]"));
    assert!(tools.contains("execution_allowed=false"));
    assert!(task.starts_with("task_instruction"));
    assert!(schema.starts_with("output_schema"));
    for field in [
        "facts",
        "reasoning_summary",
        "proposal",
        "risks",
        "rollback",
        "confidence",
        "expires_at",
    ] {
        assert!(schema.contains(field), "missing {field}");
    }
    let all = ctx.sections().join("\n");
    for secret in [
        "tenant-b",
        "archive",
        "cell-east",
        "m6-local",
        "spark-",
        "provider:",
        "authorization_digest",
        "http://",
        "https://",
        "private_key",
        "token_proof",
        "system_prompt",
        "tool_result",
    ] {
        assert!(!all.contains(secret), "unexpected {secret}");
    }
}

#[test]
fn reviewer_delegation_revocation_and_policy_retirement_are_checked_again() {
    let c = Console::synthetic(10);
    let mut reviewer = c.reviewer_session(Reviewer::First, 10).unwrap();
    let key = c.scopes(&reviewer, 10).unwrap()[0].digest().unwrap();
    c.select(&mut reviewer, 0, &key, 11).unwrap();
    assert_eq!(
        c.capture_overview(&mut reviewer, 1, 11).unwrap_err(),
        Denied
    );
    for retire in [
        None,
        Some(PrincipalType::Human),
        Some(PrincipalType::ModelAgent),
    ] {
        let mut c = Console::synthetic(10);
        let mut s = selected(&c, PrincipalType::ModelAgent, 0);
        let batch = [c.capture_overview(&mut s, 1, 12).unwrap()];
        assert!(c.proposal_context(&s, 1, &batch, 13).is_ok());
        match retire {
            None => c.retire_policy_revision("policy-17").unwrap(),
            Some(kind) => c.revoke(kind),
        }
        assert_eq!(c.proposal_context(&s, 1, &batch, 13), Err(Denied));
        assert_eq!(c.capture_overview(&mut s, 1, 13).unwrap_err(), Denied);
    }
}

#[test]
fn history_and_snapshot_are_bounded_and_deadlines_cannot_roll_back() {
    let c = Console::synthetic(10);
    let mut human = selected(&c, PrincipalType::Human, 0);
    let batch: Vec<_> = (12..20)
        .map(|t| c.capture_overview(&mut human, 1, t).unwrap())
        .collect();
    assert_eq!(c.capture_overview(&mut human, 1, 20).unwrap_err(), Capacity);
    assert_eq!(
        c.proposal_context(&human, 1, &batch, 30_011)
            .unwrap()
            .history_len(),
        8
    );
    assert_eq!(c.proposal_context(&human, 1, &batch, 30_012), Err(Denied));
    assert_eq!(c.proposal_context(&human, 1, &batch, 30_011), Err(Denied));
    assert!(c.proposal_context(&human, 1, &batch[1..], 30_012).is_ok());
    let fresh = c.capture_overview(&mut human, 1, 30_012).unwrap();
    assert_eq!(
        c.proposal_context(&human, 1, &[fresh.clone(), batch[0].clone()], 30_012),
        Err(Denied)
    );
    assert!(c.proposal_context(&human, 1, &[fresh], 30_012).is_ok());
    for (who, deadline) in [
        (PrincipalType::ModelAgent, 300_010),
        (PrincipalType::Human, 600_010),
    ] {
        let mut s = selected(&c, who, 0);
        let batch = [c.capture_overview(&mut s, 1, deadline - 1).unwrap()];
        assert_eq!(
            c.proposal_context(&s, 1, &batch, deadline - 1)
                .unwrap()
                .expires_at_ms(),
            deadline
        );
        assert_eq!(c.proposal_context(&s, 1, &batch, deadline), Err(Denied));
        assert_eq!(
            c.capture_overview(&mut s, 1, deadline - 1).unwrap_err(),
            Denied
        );
        assert_eq!(c.capture_overview(&mut s, 1, deadline).unwrap_err(), Denied);
    }
}
