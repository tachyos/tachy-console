//! Versioned Control API contracts.
//!
//! The JSON Schemas under `schema/` remain the canonical wire contracts.
//! Rust types will be added only when each field has an explicit security,
//! versioning, idempotency, and replay meaning.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

pub const CORE_PRINCIPLE: &str =
    "数据安全和性能两手都要抓，两手都要硬。数据安全和性能在我们的生态系统中永远都是第一位重要的。";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanDraft {
    pub draft_id: String,
    pub tenant_id: String,
    pub author: String,
    pub instruction_refs: Vec<String>,
    pub data_spec_refs: Vec<String>,
    pub model_artifact_ref: String,
    pub target_nodes: Vec<String>,
    pub requested_profile: String,
    pub policy_revision: String,
    pub idempotency_key: String,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploymentPlan {
    pub plan_id: String,
    pub draft_id: String,
    pub plan_revision: String,
    pub artifact_digest: String,
    pub profile_ref: String,
    pub node_ids: Vec<String>,
    pub inference_plan_ref: Option<String>,
    pub backend_variant_ref: Option<String>,
    pub policy_revision: String,
    pub signature_ref: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    EmptyField(&'static str),
    MissingReference(&'static str),
    NoTargetNode,
    Expired,
}

impl PlanDraft {
    pub fn validate(&self, now_ms: u64) -> Result<(), ContractError> {
        for (name, value) in [
            ("draft_id", &self.draft_id),
            ("tenant_id", &self.tenant_id),
            ("author", &self.author),
            ("model_artifact_ref", &self.model_artifact_ref),
            ("requested_profile", &self.requested_profile),
            ("policy_revision", &self.policy_revision),
            ("idempotency_key", &self.idempotency_key),
        ] {
            if value.is_empty() {
                return Err(ContractError::EmptyField(name));
            }
        }
        if self.instruction_refs.is_empty() {
            return Err(ContractError::MissingReference("instruction_refs"));
        }
        if self.data_spec_refs.is_empty() {
            return Err(ContractError::MissingReference("data_spec_refs"));
        }
        if self.target_nodes.is_empty() {
            return Err(ContractError::NoTargetNode);
        }
        if now_ms >= self.expires_at_ms {
            return Err(ContractError::Expired);
        }
        Ok(())
    }
}

impl DeploymentPlan {
    pub fn validate(&self) -> Result<(), ContractError> {
        for (name, value) in [
            ("plan_id", &self.plan_id),
            ("draft_id", &self.draft_id),
            ("plan_revision", &self.plan_revision),
            ("artifact_digest", &self.artifact_digest),
            ("profile_ref", &self.profile_ref),
            ("policy_revision", &self.policy_revision),
            ("signature_ref", &self.signature_ref),
        ] {
            if value.is_empty() {
                return Err(ContractError::EmptyField(name));
            }
        }
        if self.node_ids.is_empty() {
            return Err(ContractError::NoTargetNode);
        }
        if self.inference_plan_ref.is_some() != self.backend_variant_ref.is_some() {
            return Err(ContractError::MissingReference(
                "inference/backend variant pair",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> PlanDraft {
        PlanDraft {
            draft_id: "draft-1".into(),
            tenant_id: "tenant-a".into(),
            author: "human:operator".into(),
            instruction_refs: vec!["doc:runbook".into()],
            data_spec_refs: vec!["spec:token-input".into()],
            model_artifact_ref: "artifact:model".into(),
            target_nodes: vec!["m6-local".into()],
            requested_profile: "profile:small-model".into(),
            policy_revision: "policy-1".into(),
            idempotency_key: "idem-1".into(),
            expires_at_ms: 100,
        }
    }

    #[test]
    fn plan_draft_requires_docs_data_scope_and_expiry() {
        draft().validate(10).unwrap();
        let mut invalid = draft();
        invalid.instruction_refs.clear();
        assert_eq!(
            invalid.validate(10),
            Err(ContractError::MissingReference("instruction_refs"))
        );
        assert_eq!(draft().validate(100), Err(ContractError::Expired));
    }

    #[test]
    fn deployment_plan_requires_inference_reference_pair() {
        let plan = DeploymentPlan {
            plan_id: "plan-1".into(),
            draft_id: "draft-1".into(),
            plan_revision: "r1".into(),
            artifact_digest: "sha256:model".into(),
            profile_ref: "profile:1".into(),
            node_ids: vec!["m6-local".into()],
            inference_plan_ref: Some("infer:1".into()),
            backend_variant_ref: None,
            policy_revision: "policy-1".into(),
            signature_ref: "sig:plan".into(),
        };
        assert_eq!(
            plan.validate(),
            Err(ContractError::MissingReference(
                "inference/backend variant pair"
            ))
        );
    }
}
