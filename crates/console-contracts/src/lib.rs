//! Versioned Control API contracts.
//!
//! The JSON Schemas under `schema/` remain the canonical wire contracts.
//! Rust types will be added only when each field has an explicit security,
//! versioning, idempotency, and replay meaning.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

pub mod billing;
pub mod cost;
pub mod tenancy;

/// A control API object must have named fields. Serde's derived struct decoder
/// also accepts positional arrays. Decode maps directly to retain duplicate
/// field errors rather than collecting a JSON value that merges them.
fn named_fields<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Fields<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Fields<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON object with named fields")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, fields: A) -> Result<T, A::Error> {
            T::deserialize(serde::de::value::MapAccessDeserializer::new(fields))
        }
    }
    deserializer.deserialize_map(Fields(std::marker::PhantomData))
}

pub fn json_object<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let result = named_fields(&mut decoder)?;
    decoder.end()?;
    Ok(result)
}

pub const CORE_PRINCIPLE: &str =
    "数据安全和性能两手都要抓，两手都要硬。数据安全和性能在我们的生态系统中永远都是第一位重要的。";

pub const NODE_ENROLLMENT_VERSION: &str = "tachy-node-enrollment.v0.1";
pub const NODE_HEARTBEAT_VERSION: &str = "tachy-node-heartbeat.v0.1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRegistrationRequest {
    pub cluster_id: String,
    pub tenant_id: String,
    pub node_id: String,
    pub node_identity: String,
    pub node_agent_version: String,
    pub environment_epoch: String,
    pub capability_revision: String,
    pub idempotency_key: String,
    pub token_proof: String,
    pub request_version: String,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeHeartbeatRequest {
    pub cluster_id: String,
    pub tenant_id: String,
    pub node_id: String,
    pub node_identity: String,
    pub node_agent_version: String,
    pub environment_epoch: String,
    pub capability_revision: String,
    pub status: String,
    pub idempotency_key: String,
    pub request_version: String,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    EmptyField(&'static str),
    MissingReference(&'static str),
    NoTargetNode,
    Expired,
    InvalidFormat(&'static str),
    UnsupportedVersion(&'static str),
    InvalidTimestamp,
    InvalidState,
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':'))
}

fn valid_idempotency_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| !byte.is_ascii_whitespace() && byte != 0)
}

fn valid_sha256_proof(value: &str) -> bool {
    let Some(digest) = value.strip_prefix("sha256:") else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

impl NodeRegistrationRequest {
    pub fn validate(&self, now_ms: u64) -> Result<(), ContractError> {
        for (name, value) in [
            ("cluster_id", &self.cluster_id),
            ("tenant_id", &self.tenant_id),
            ("node_id", &self.node_id),
            ("environment_epoch", &self.environment_epoch),
            ("capability_revision", &self.capability_revision),
        ] {
            if !valid_identifier(value) {
                return Err(ContractError::InvalidFormat(name));
            }
        }
        if !self.node_identity.starts_with("node:")
            || !self.node_identity.contains(&self.node_id)
            || self.node_identity.len() > 256
            || self
                .node_identity
                .bytes()
                .any(|byte| byte.is_ascii_whitespace())
        {
            return Err(ContractError::InvalidFormat("node_identity"));
        }
        if self.node_agent_version.is_empty() || self.node_agent_version.len() > 128 {
            return Err(ContractError::InvalidFormat("node_agent_version"));
        }
        if !valid_idempotency_key(&self.idempotency_key) {
            return Err(ContractError::InvalidFormat("idempotency_key"));
        }
        if !valid_sha256_proof(&self.token_proof) {
            return Err(ContractError::InvalidFormat("token_proof"));
        }
        if self.request_version != NODE_ENROLLMENT_VERSION {
            return Err(ContractError::UnsupportedVersion("request_version"));
        }
        if self.observed_at_ms == 0 || self.observed_at_ms > now_ms.saturating_add(60_000) {
            return Err(ContractError::InvalidTimestamp);
        }
        Ok(())
    }
}

impl NodeHeartbeatRequest {
    pub fn validate(&self, now_ms: u64) -> Result<(), ContractError> {
        for (name, value) in [
            ("cluster_id", &self.cluster_id),
            ("tenant_id", &self.tenant_id),
            ("node_id", &self.node_id),
            ("environment_epoch", &self.environment_epoch),
            ("capability_revision", &self.capability_revision),
        ] {
            if !valid_identifier(value) {
                return Err(ContractError::InvalidFormat(name));
            }
        }
        if !self.node_identity.starts_with("node:")
            || !self.node_identity.contains(&self.node_id)
            || self.node_identity.len() > 256
            || self
                .node_identity
                .bytes()
                .any(|byte| byte.is_ascii_whitespace())
        {
            return Err(ContractError::InvalidFormat("node_identity"));
        }
        if self.node_agent_version.is_empty() || self.node_agent_version.len() > 128 {
            return Err(ContractError::InvalidFormat("node_agent_version"));
        }
        if !matches!(
            self.status.as_str(),
            "ready" | "degraded" | "draining" | "offline"
        ) {
            return Err(ContractError::InvalidState);
        }
        if !valid_idempotency_key(&self.idempotency_key) {
            return Err(ContractError::InvalidFormat("idempotency_key"));
        }
        if self.request_version != NODE_HEARTBEAT_VERSION {
            return Err(ContractError::UnsupportedVersion("request_version"));
        }
        if self.observed_at_ms == 0 || self.observed_at_ms > now_ms.saturating_add(60_000) {
            return Err(ContractError::InvalidTimestamp);
        }
        Ok(())
    }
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

    type RegistrationCase = (
        &'static str,
        fn(&mut NodeRegistrationRequest),
        ContractError,
    );
    type HeartbeatCase = (&'static str, fn(&mut NodeHeartbeatRequest), ContractError);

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

    #[test]
    fn plan_draft_rejects_unknown_wire_fields() {
        let raw = r#"{
            "draft_id":"draft-1",
            "tenant_id":"tenant-a",
            "author":"human:operator",
            "instruction_refs":["doc:runbook"],
            "data_spec_refs":["spec:input"],
            "model_artifact_ref":"artifact:model",
            "target_nodes":["m6-local"],
            "requested_profile":"profile:small",
            "policy_revision":"policy-1",
            "idempotency_key":"idem-1",
            "expires_at_ms":100,
            "shell_command":"forbidden"
        }"#;
        assert!(serde_json::from_str::<PlanDraft>(raw).is_err());
    }

    fn registration() -> NodeRegistrationRequest {
        NodeRegistrationRequest {
            cluster_id: "local-dev".into(),
            tenant_id: "tenant-a".into(),
            node_id: "m6-local".into(),
            node_identity: "node:m6-local:key-1".into(),
            node_agent_version: "node-agent.v0.1".into(),
            environment_epoch: "env-local-1".into(),
            capability_revision: "cap:metal:v1".into(),
            idempotency_key: "idem:register:m6-local:1".into(),
            token_proof: format!("sha256:{}", "a".repeat(64)),
            request_version: NODE_ENROLLMENT_VERSION.into(),
            observed_at_ms: 1_000,
        }
    }

    #[test]
    fn node_registration_requires_tenant_identity_version_and_idempotency() {
        registration().validate(2_000).unwrap();
        let mut invalid = registration();
        invalid.tenant_id.clear();
        assert_eq!(
            invalid.validate(2_000),
            Err(ContractError::InvalidFormat("tenant_id"))
        );
        let mut invalid = registration();
        invalid.request_version = "tachy-node-enrollment.v0.0".into();
        assert_eq!(
            invalid.validate(2_000),
            Err(ContractError::UnsupportedVersion("request_version"))
        );
        let mut invalid = registration();
        invalid.token_proof = "sha256:bad".into();
        assert_eq!(
            invalid.validate(2_000),
            Err(ContractError::InvalidFormat("token_proof"))
        );
    }

    #[test]
    fn node_heartbeat_rejects_epoch_identity_and_future_timestamp() {
        let heartbeat = NodeHeartbeatRequest {
            cluster_id: "local-dev".into(),
            tenant_id: "tenant-a".into(),
            node_id: "m6-local".into(),
            node_identity: "node:m6-local:key-1".into(),
            node_agent_version: "node-agent.v0.1".into(),
            environment_epoch: "env-local-1".into(),
            capability_revision: "cap:metal:v1".into(),
            status: "ready".into(),
            idempotency_key: "idem:heartbeat:m6-local:1".into(),
            request_version: NODE_HEARTBEAT_VERSION.into(),
            observed_at_ms: 1_000,
        };
        heartbeat.validate(2_000).unwrap();
        let mut invalid = heartbeat.clone();
        invalid.node_identity = "node:other:key-1".into();
        assert_eq!(
            invalid.validate(2_000),
            Err(ContractError::InvalidFormat("node_identity"))
        );
        let mut invalid = heartbeat;
        invalid.observed_at_ms = 70_001;
        assert_eq!(
            invalid.validate(2_000),
            Err(ContractError::InvalidTimestamp)
        );
    }

    #[test]
    fn node_registration_rejection_matrix_covers_security_boundaries() {
        let cases: [RegistrationCase; 7] = [
            (
                "empty cluster",
                |request: &mut NodeRegistrationRequest| request.cluster_id.clear(),
                ContractError::InvalidFormat("cluster_id"),
            ),
            (
                "empty environment epoch",
                |request: &mut NodeRegistrationRequest| request.environment_epoch.clear(),
                ContractError::InvalidFormat("environment_epoch"),
            ),
            (
                "identity is not bound to node",
                |request: &mut NodeRegistrationRequest| {
                    request.node_identity = "node:other:key".into()
                },
                ContractError::InvalidFormat("node_identity"),
            ),
            (
                "missing idempotency",
                |request: &mut NodeRegistrationRequest| request.idempotency_key.clear(),
                ContractError::InvalidFormat("idempotency_key"),
            ),
            (
                "bad token proof",
                |request: &mut NodeRegistrationRequest| request.token_proof = "sha256:BAD".into(),
                ContractError::InvalidFormat("token_proof"),
            ),
            (
                "unsupported request version",
                |request: &mut NodeRegistrationRequest| {
                    request.request_version = "tachy-node-enrollment.v0.0".into()
                },
                ContractError::UnsupportedVersion("request_version"),
            ),
            (
                "future observed timestamp",
                |request: &mut NodeRegistrationRequest| request.observed_at_ms = 70_001,
                ContractError::InvalidTimestamp,
            ),
        ];
        for (name, mutate, expected) in cases {
            let mut request = registration();
            mutate(&mut request);
            assert_eq!(request.validate(2_000), Err(expected), "case: {name}");
        }
    }

    #[test]
    fn node_heartbeat_rejection_matrix_covers_version_epoch_and_status() {
        let base = NodeHeartbeatRequest {
            cluster_id: "local-dev".into(),
            tenant_id: "tenant-a".into(),
            node_id: "m6-local".into(),
            node_identity: "node:m6-local:key-1".into(),
            node_agent_version: "node-agent.v0.1".into(),
            environment_epoch: "env-local-1".into(),
            capability_revision: "cap:metal:v1".into(),
            status: "ready".into(),
            idempotency_key: "idem:heartbeat:m6-local:1".into(),
            request_version: NODE_HEARTBEAT_VERSION.into(),
            observed_at_ms: 1_000,
        };
        let cases: [HeartbeatCase; 4] = [
            (
                "empty tenant",
                |request: &mut NodeHeartbeatRequest| request.tenant_id.clear(),
                ContractError::InvalidFormat("tenant_id"),
            ),
            (
                "invalid status",
                |request: &mut NodeHeartbeatRequest| request.status = "running-shell".into(),
                ContractError::InvalidState,
            ),
            (
                "unsupported heartbeat version",
                |request: &mut NodeHeartbeatRequest| {
                    request.request_version = "tachy-node-heartbeat.v0.0".into()
                },
                ContractError::UnsupportedVersion("request_version"),
            ),
            (
                "missing capability revision",
                |request: &mut NodeHeartbeatRequest| request.capability_revision.clear(),
                ContractError::InvalidFormat("capability_revision"),
            ),
        ];
        for (name, mutate, expected) in cases {
            let mut request = base.clone();
            mutate(&mut request);
            assert_eq!(request.validate(2_000), Err(expected), "case: {name}");
        }
    }

    #[test]
    fn node_requests_reject_unknown_wire_fields() {
        let raw = r#"{
            "cluster_id":"local-dev",
            "tenant_id":"tenant-a",
            "node_id":"m6-local",
            "node_identity":"node:m6-local:key-1",
            "node_agent_version":"node-agent.v0.1",
            "environment_epoch":"env-local-1",
            "capability_revision":"cap:metal:v1",
            "idempotency_key":"idem:register:m6-local:1",
            "token_proof":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "request_version":"tachy-node-enrollment.v0.1",
            "observed_at_ms":1000,
            "shell_command":"forbidden"
        }"#;
        assert!(serde_json::from_str::<serde_json::Value>(raw).is_ok());
        assert!(json_object::<NodeRegistrationRequest>(raw.as_bytes()).is_err());
    }
}
