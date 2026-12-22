//! CT0 local preview values. A scope or plan on the wire grants no rights.
use super::{ContractError, PlanDraft};
use serde::{Deserialize, Serialize};
use tachy_contract_ref::{BindingError, ScopeRef, canonical_digest, valid_identifier};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub tenant_id: String,
    pub project_id: String,
    pub isolation_domain: String,
    pub policy_revision: String,
}

impl Scope {
    pub fn as_ref(&self) -> ScopeRef<'_> {
        ScopeRef {
            tenant_id: &self.tenant_id,
            project_id: &self.project_id,
            isolation_domain: &self.isolation_domain,
            policy_revision: &self.policy_revision,
        }
    }

    pub fn digest(&self) -> Result<String, BindingError> {
        self.as_ref().digest()
    }
}

// The server retains the original intent digest, never a mutable client plan.
// This projection is intentionally output-only. There is no execution endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoundPlan {
    pub scope: Scope,
    pub scope_digest: String,
    pub authorization_digest: String,
    pub intent_digest: String,
    pub plan_revision: String,
    pub plan_id: String,
    pub expires_at_ms: u64,
    pub inference_plan_ref: Option<String>,
    pub backend_variant_ref: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Query {
    Overview,
    Nodes,
    Providers,
    Routes,
    Completions,
    Audit,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectRequest {
    pub generation: u64,
    pub scope_digest: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryRequest {
    pub generation: u64,
    pub query: Query,
    pub limit: usize,
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    pub generation: u64,
    #[serde(deserialize_with = "super::named_fields")]
    pub draft: PlanDraft,
}

impl PlanDraft {
    /// Fixed field order and separately framed vectors make boundaries explicit.
    pub fn preview_digest(&self) -> Result<String, ContractError> {
        let bad = |_| ContractError::InvalidFormat("draft");
        let items = |values: &[String]| {
            if values.len() > 64 || values.iter().any(|id| !valid_identifier(id)) {
                return Err(ContractError::InvalidFormat("references"));
            }
            canonical_digest(
                "console/list/v1",
                &values.iter().map(|v| v.as_bytes()).collect::<Vec<_>>(),
            )
            .map_err(bad)
        };
        if [
            &self.draft_id,
            &self.tenant_id,
            &self.author,
            &self.model_artifact_ref,
            &self.requested_profile,
            &self.policy_revision,
            &self.idempotency_key,
        ]
        .iter()
        .any(|v| !valid_identifier(v))
        {
            return Err(ContractError::InvalidFormat("draft"));
        }
        canonical_digest(
            "console/draft/v1",
            &[
                self.draft_id.as_bytes(),
                self.tenant_id.as_bytes(),
                self.author.as_bytes(),
                items(&self.instruction_refs)?.as_bytes(),
                items(&self.data_spec_refs)?.as_bytes(),
                self.model_artifact_ref.as_bytes(),
                items(&self.target_nodes)?.as_bytes(),
                self.requested_profile.as_bytes(),
                self.policy_revision.as_bytes(),
                self.idempotency_key.as_bytes(),
                &self.expires_at_ms.to_be_bytes(),
            ],
        )
        .map_err(bad)
    }
}
