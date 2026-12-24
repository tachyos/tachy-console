//! Console API service boundary placeholder.
//!
//! Query traffic reads materialized views. Command traffic is asynchronous,
//! versioned, idempotent, policy-checked, and auditable. Neither path may
//! synchronously enter the Token or Decode data hot path.

#![forbid(unsafe_code)]

pub mod artifact;
pub mod billing;
pub mod cost;
pub mod read_model;
pub mod tenancy;

use tachy_console_contracts::{ContractError, DeploymentPlan, PlanDraft};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannerError {
    InvalidDraft(ContractError),
    InvalidPlan(ContractError),
}

/// Deterministic local planner used by the API boundary and UI preview.
/// It emits a plan only from validated references and never accepts commands.
pub fn compile_plan(draft: &PlanDraft, now_ms: u64) -> Result<DeploymentPlan, PlannerError> {
    draft.validate(now_ms).map_err(PlannerError::InvalidDraft)?;
    // A v0.1 draft carries no membership, grant or verified artifact.
    // Keep the ID in a disjoint preview namespace, even if the name matches.
    let digest = draft.preview_digest().map_err(PlannerError::InvalidDraft)?;
    let artifact_digest = format!("unverified:{}", draft.model_artifact_ref);
    let plan = DeploymentPlan {
        plan_id: format!("preview:{digest}"),
        draft_id: draft.draft_id.clone(),
        plan_revision: format!("{}:compiled", draft.policy_revision),
        artifact_digest,
        profile_ref: draft.requested_profile.clone(),
        node_ids: draft.target_nodes.clone(),
        inference_plan_ref: None,
        backend_variant_ref: None,
        policy_revision: draft.policy_revision.clone(),
        signature_ref: "unsigned:legacy-preview".into(),
    };
    plan.validate().map_err(PlannerError::InvalidPlan)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> PlanDraft {
        PlanDraft {
            draft_id: "draft-1".into(),
            tenant_id: "tenant-a".into(),
            author: "model:planner".into(),
            instruction_refs: vec!["doc:runbook".into()],
            data_spec_refs: vec!["spec:input".into()],
            model_artifact_ref: "model-small".into(),
            target_nodes: vec!["m6-local".into(), "spark".into()],
            requested_profile: "profile:small".into(),
            policy_revision: "policy-1".into(),
            idempotency_key: "idem-1".into(),
            expires_at_ms: 100,
        }
    }

    #[test]
    fn planner_is_deterministic_and_keeps_model_out_of_command_path() {
        let first = compile_plan(&draft(), 10).unwrap();
        let second = compile_plan(&draft(), 10).unwrap();
        assert_eq!(first, second);
        assert!(first.inference_plan_ref.is_none());
        assert!(first.backend_variant_ref.is_none());
    }

    #[test]
    fn planner_rejects_expired_or_unscoped_draft() {
        assert!(matches!(
            compile_plan(&draft(), 100),
            Err(PlannerError::InvalidDraft(ContractError::Expired))
        ));
        let mut invalid = draft();
        invalid.target_nodes.clear();
        assert!(matches!(
            compile_plan(&invalid, 10),
            Err(PlannerError::InvalidDraft(ContractError::NoTargetNode))
        ));
    }
}
