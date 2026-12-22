use tachy_console_api::compile_plan;
use tachy_console_contracts::PlanDraft;

fn draft() -> PlanDraft {
    serde_json::from_str(include_str!("../../../examples/plan-draft.json")).unwrap()
}

#[test]
fn legacy_preview_ids_cannot_alias_different_tenants_or_target_orders() {
    let a = draft();
    let mut b = a.clone();
    b.tenant_id = "tenant-b".into();
    let original = compile_plan(&a, 10).unwrap();
    assert_ne!(original.plan_id, compile_plan(&b, 10).unwrap().plan_id);
    b = a.clone();
    b.target_nodes.reverse();
    assert_ne!(original.plan_id, compile_plan(&b, 10).unwrap().plan_id);
    assert!(original.plan_id.starts_with("preview:"));
}

use tachy_console_api::tenancy::{AccessError, Console, PrincipalType, Query};
const NOW: u64 = 10_000;
const PLAN: &str = "tachy-infer:infer-plan:p1@v1#sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const VARIANT: &str = "tachy-infer:backend-variant:b1@v1#sha256=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn same_name_isolated_by_authorized_scope_and_same_key_requires_same_intent() {
    let mut c = Console::synthetic(NOW);
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let scopes = c.scopes(&s, NOW).unwrap().to_vec();
    assert_eq!(scopes.len(), 3);
    assert!(c.preview(&s, 0, &draft(), NOW).is_err());
    let g = c
        .select(&mut s, 0, &scopes[0].digest().unwrap(), NOW)
        .unwrap();
    let a = draft();
    let original = c.preview(&s, g, &a, NOW).unwrap();
    assert_eq!(c.preview(&s, g, &a, NOW + 1).unwrap(), original);
    let retry = NOW + 1;
    let mut edited = a.clone();
    edited.target_nodes.reverse();
    assert_eq!(c.preview(&s, g, &edited, retry), Err(AccessError::Conflict));
    assert_eq!(c.preview(&s, g, &a, retry).unwrap(), original);
    let g = c
        .select(&mut s, g, &scopes[1].digest().unwrap(), retry)
        .unwrap();
    assert!(c.verify_plan(&s, g, &a, &original, retry).is_err());
    assert!(c.preview(&s, g, &a, retry).is_err());
    let g = c
        .select(&mut s, g, &scopes[2].digest().unwrap(), retry)
        .unwrap();
    let mut b = a.clone();
    assert!(c.preview(&s, g, &b, retry).is_err());
    b.tenant_id = "tenant-b".into();
    let other = c.preview(&s, g, &b, retry).unwrap();
    assert_ne!(original.scope_digest, other.scope_digest);
    assert_ne!(original.intent_digest, other.intent_digest);
    assert_ne!(original.plan_id, other.plan_id);
    assert!(c.verify_plan(&s, g, &b, &original, retry).is_err());
}

#[test]
fn verified_plan_requires_all_bindings_even_when_the_caller_has_a_copy() {
    let mut c = Console::synthetic(NOW);
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let a = c.scopes(&s, NOW).unwrap()[0].clone();
    let g = c.select(&mut s, 0, &a.digest().unwrap(), NOW).unwrap();
    assert!(c.confirm_inference(&a, VARIANT, PLAN).is_err());
    assert!(c.confirm_inference(&a, PLAN, "").is_err());
    assert!(
        c.confirm_inference(&a, &PLAN.replace("@v1", "@v2"), VARIANT)
            .is_err()
    );
    c.confirm_inference(&a, PLAN, VARIANT).unwrap();
    let d = draft();
    let original = c.preview(&s, g, &d, NOW).unwrap();
    assert_eq!(original.inference_plan_ref.as_deref(), Some(PLAN));
    assert_eq!(original.backend_variant_ref.as_deref(), Some(VARIANT));
    c.verify_plan(&s, g, &d, &original, NOW).unwrap();
    macro_rules! reject {
        ($field:ident $(.$sub:ident)?, $value:expr) => {{
            let mut p=original.clone();
            p.$field$(.$sub)?=$value;
            assert!(c.verify_plan(&s,g,&d,&p,NOW).is_err(),stringify!($field));
        }}
    }
    reject!(scope.project_id, "archive".into());
    reject!(scope.tenant_id, "tenant-b".into());
    reject!(scope.isolation_domain, "other".into());
    reject!(scope.policy_revision, "policy-16".into());
    reject!(authorization_digest, "a".repeat(64));
    reject!(scope_digest, "b".repeat(64));
    reject!(intent_digest, "c".repeat(64));
    reject!(plan_revision, "r0".into());
    reject!(plan_id, "preview:old".into());
    reject!(inference_plan_ref, None);
    reject!(backend_variant_ref, Some(VARIANT.replace(":b1@", ":b2@")));
    reject!(expires_at_ms, original.expires_at_ms + 1);
    let mut edited = d.clone();
    edited.data_spec_refs.push("spec:other".into());
    assert!(c.verify_plan(&s, g, &edited, &original, NOW).is_err());
    assert!(
        c.verify_plan(&s, g, &d, &original, original.expires_at_ms)
            .is_err()
    );
    assert!(c.preview(&s, g, &d, original.expires_at_ms).is_err());
    // Check revocation independently of the expired session above.
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let g = c.select(&mut s, 0, &a.digest().unwrap(), NOW).unwrap();
    c.verify_plan(&s, g, &d, &original, NOW + 1).unwrap();
    c.revoke(PrincipalType::Human);
    assert!(c.preview(&s, g, &d, NOW + 1).is_err());
    assert!(c.verify_plan(&s, g, &d, &original, NOW + 1).is_err());
    assert!(c.scopes(&s, NOW + 1).is_err());
}

#[test]
fn no_client_role_or_claim_can_expand_authority() {
    let mut c = Console::synthetic(NOW);
    let mut human = c.session_for(PrincipalType::Human, NOW).unwrap();
    let scopes = c.scopes(&human, NOW).unwrap();
    let key = scopes[0].digest().unwrap();
    let g = c.select(&mut human, 0, &key, NOW).unwrap();
    assert!(c.session_for(PrincipalType::Node, NOW).is_err());
    let mut model = c.session_for(PrincipalType::ModelAgent, NOW).unwrap();
    assert_eq!(c.scopes(&model, NOW).unwrap().len(), 1);
    assert!(
        c.select(&mut model, 0, &scopes[1].digest().unwrap(), NOW)
            .is_err()
    );
    c.select(&mut model, 0, &key, NOW).unwrap();
    assert!(c.preview(&model, g, &draft(), NOW).is_err());
    let mut proposal = draft();
    proposal.author = "model:planner".into();
    proposal.target_nodes.truncate(1);
    let p = c.preview(&model, g, &proposal, NOW).unwrap();
    assert!(c.verify_plan(&human, g, &proposal, &p, NOW).is_err());
    assert!(
        c.query(&mut model, g, Query::Completions, 1, None, NOW)
            .is_err()
    );
    assert!(
        c.query(&mut model, g, Query::Overview, 1, None, NOW)
            .is_ok()
    );
    c.revoke(PrincipalType::Human);
    assert!(c.preview(&model, g, &proposal, NOW).is_err());
    assert!(
        c.query(&mut model, g, Query::Overview, 1, None, NOW)
            .is_err()
    );
    let mut other = Console::synthetic(NOW);
    assert!(other.preview(&human, g, &draft(), NOW).is_err());
}

#[test]
fn isolated_rows_counts_and_cursors_require_current_generation() {
    let c = Console::synthetic(NOW);
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let scopes = c.scopes(&s, NOW).unwrap();
    let g = c
        .select(&mut s, 0, &scopes[0].digest().unwrap(), NOW)
        .unwrap();
    assert!(c.query(&mut s, g, Query::Providers, 0, None, NOW).is_err());
    assert!(c.query(&mut s, g, Query::Providers, 33, None, NOW).is_err());
    let p = c.query(&mut s, g, Query::Providers, 1, None, NOW).unwrap();
    assert_eq!(p.rows.len(), 1);
    assert_eq!(p.total, 2);
    assert_eq!(p.scope, scopes[0]);
    let cursor = p.next_cursor.unwrap();
    assert!(
        c.query(&mut s, g, Query::Completions, 1, Some(&cursor), NOW)
            .is_err()
    );
    assert!(
        c.query(&mut s, g, Query::Providers, 2, Some(&cursor), NOW)
            .is_err()
    );
    let mut second = c.session_for(PrincipalType::Human, NOW).unwrap();
    c.select(&mut second, 0, &scopes[0].digest().unwrap(), NOW)
        .unwrap();
    assert!(
        c.query(&mut second, g, Query::Providers, 1, Some(&cursor), NOW)
            .is_err()
    );
    let next = c
        .query(&mut s, g, Query::Providers, 1, Some(&cursor), NOW)
        .unwrap();
    assert_ne!(p.rows, next.rows);
    assert!(next.next_cursor.is_none());
    let cursor = c
        .query(&mut s, g, Query::Providers, 1, None, NOW)
        .unwrap()
        .next_cursor
        .unwrap();
    let new_g = c
        .select(&mut s, g, &scopes[1].digest().unwrap(), NOW)
        .unwrap();
    assert!(c.query(&mut s, g, Query::Providers, 1, None, NOW).is_err());
    assert!(
        c.query(&mut s, new_g, Query::Providers, 1, Some(&cursor), NOW)
            .is_err()
    );
    let other = c
        .query(&mut s, new_g, Query::Providers, 1, None, NOW)
        .unwrap();
    assert_eq!(other.scope, scopes[1]);
    assert_eq!(other.total, 1);
    assert!(!serde_json::to_string(&other).unwrap().contains("campus"));
    assert!(
        c.select(&mut s, g, &scopes[0].digest().unwrap(), NOW)
            .is_err()
    );
}

#[test]
fn independent_deadlines_and_revocation_cover_retries_and_cached_pages() {
    let mut c = Console::synthetic(NOW);
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let scope = c.scopes(&s, NOW).unwrap()[0].digest().unwrap();
    let g = c.select(&mut s, 0, &scope, NOW).unwrap();
    let mut d = draft();
    d.expires_at_ms = NOW + 1;
    let p = c.preview(&s, g, &d, NOW).unwrap();
    assert_eq!(p.expires_at_ms, d.expires_at_ms);
    assert_eq!(c.preview(&s, g, &d, NOW + 1), Err(AccessError::Invalid));
    assert!(c.verify_plan(&s, g, &d, &p, NOW + 1).is_err());
    // The independent cursor starts at NOW, before the draft expired.
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let g = c.select(&mut s, 0, &scope, NOW).unwrap();
    let q = Query::Providers;
    let first = c.query(&mut s, g, q, 1, None, NOW).unwrap();
    let cursor = first.next_cursor.as_deref();
    assert!(cursor.is_some());
    assert!(c.query(&mut s, g, q, 1, cursor, NOW + 60_000).is_err());
    let current = c.query(&mut s, g, q, 1, None, NOW + 60_000).unwrap();
    c.revoke(PrincipalType::Human);
    assert!(
        c.query(
            &mut s,
            g,
            q,
            1,
            current.next_cursor.as_deref(),
            NOW + 60_001
        )
        .is_err()
    );
    assert!(c.query(&mut s, g, q, 1, None, NOW + 60_001).is_err());
    assert!(c.select(&mut s, g, &scope, NOW + 60_001).is_err());
    assert!(c.session_for(PrincipalType::Human, NOW + 60_001).is_err());
}

#[test]
fn observer_cannot_propose_and_expired_delegation_cannot_replay() {
    let mut c = Console::synthetic(NOW);
    let mut observer = c.session_for(PrincipalType::Service, NOW).unwrap();
    let mut model = c.session_for(PrincipalType::ModelAgent, NOW).unwrap();
    let scope = c.scopes(&observer, NOW).unwrap()[0].digest().unwrap();
    let g = c.select(&mut observer, 0, &scope, NOW).unwrap();
    c.select(&mut model, 0, &scope, NOW).unwrap();
    assert!(
        c.query(&mut observer, g, Query::Completions, 1, None, NOW)
            .is_ok()
    );
    assert!(
        c.query(&mut observer, g, Query::Audit, 1, None, NOW)
            .is_err()
    );
    let mut d = draft();
    d.author = observer.subject().to_owned();
    assert_eq!(c.preview(&observer, g, &d, NOW), Err(AccessError::Denied));
    d.author = model.subject().to_owned();
    assert_eq!(c.preview(&model, g, &d, NOW), Err(AccessError::Denied));
    d.target_nodes.truncate(1);
    let p = c.preview(&model, g, &d, NOW).unwrap();
    assert_eq!(p.expires_at_ms, model.expires_at_ms());
    assert_eq!(c.preview(&model, g, &d, p.expires_at_ms - 1).unwrap(), p);
    assert_eq!(
        c.preview(&model, g, &d, p.expires_at_ms),
        Err(AccessError::Denied)
    );
    assert!(c.verify_plan(&model, g, &d, &p, p.expires_at_ms).is_err());
    assert!(
        c.query(
            &mut observer,
            g,
            Query::Completions,
            1,
            None,
            p.expires_at_ms
        )
        .is_err()
    );
}

#[test]
fn rejected_inputs_do_not_reserve_keys_and_scope_switch_cannot_reuse_another_projects_intent() {
    let mut c = Console::synthetic(NOW);
    let mut s = c.session_for(PrincipalType::Human, NOW).unwrap();
    let scopes = c.scopes(&s, NOW).unwrap().to_vec();
    let g = c
        .select(&mut s, 0, &scopes[0].digest().unwrap(), NOW)
        .unwrap();
    let mut d = draft();
    d.policy_revision = "policy-16".into();
    assert_eq!(c.preview(&s, g, &d, NOW), Err(AccessError::Denied));
    d = draft();
    d.idempotency_key = " ".into();
    assert_eq!(c.preview(&s, g, &d, NOW), Err(AccessError::Invalid));
    d = draft();
    d.target_nodes.push(d.target_nodes[0].clone());
    assert_eq!(c.preview(&s, g, &d, NOW), Err(AccessError::Denied));
    let p = c.preview(&s, g, &draft(), NOW).unwrap();
    assert_eq!(
        c.confirm_inference(&scopes[0], PLAN, VARIANT),
        Err(AccessError::Conflict)
    );
    let g = c
        .select(&mut s, g, &scopes[1].digest().unwrap(), NOW)
        .unwrap();
    d.target_nodes = vec!["archive-local".into()];
    d.data_spec_refs = vec!["spec:archive-input:v1".into()];
    assert_eq!(c.preview(&s, g, &d, NOW), Err(AccessError::Denied));
    d.idempotency_key = "idem:other".into();
    let p2 = c.preview(&s, g, &d, NOW).unwrap();
    assert_ne!(p.intent_digest, p2.intent_digest);
}
