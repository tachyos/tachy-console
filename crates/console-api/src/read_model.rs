//! Read-only cluster operations projection.
//!
//! This is a Console query model. It carries source and freshness metadata and
//! never becomes authority for leases, routing, Completion, or payload data.

mod scoped;
pub use scoped::ScopedRow;
pub(crate) use scoped::SyntheticViews;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct ProjectionMeta {
    pub source: String,
    pub source_revision: String,
    pub authority: String,
    pub hot_path: bool,
    pub observed_at_ms: u64,
    pub environment_epoch: String,
    pub stale: bool,
    pub materialized: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NodeView {
    pub node_id: String,
    pub tenant_id: String,
    pub role: String,
    pub state: String,
    pub registration_status: String,
    pub node_agent_version: String,
    pub last_heartbeat_ms: u64,
    pub environment_epoch: String,
    pub capability_revision: String,
    pub provider_count: u32,
    pub data_plane_ready: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProviderView {
    pub provider_id: String,
    pub node_id: String,
    pub kind: String,
    pub state: String,
    pub model_revisions: Vec<String>,
    pub capability_revision: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RouteDecisionView {
    pub decision_id: String,
    pub scope_id: String,
    pub run_id: String,
    pub tenant_id: String,
    pub selected_endpoint: String,
    pub run_epoch: u64,
    pub environment_epoch: String,
    pub completion_ref: String,
    pub actual_path: String,
    pub hard_gate: String,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompletionView {
    pub completion_id: String,
    pub demand_id: String,
    pub status: String,
    pub actual_path: String,
    pub bytes_completed: u64,
    pub integrity_verified: bool,
    pub consumer_visible: bool,
    pub lease_epoch: u64,
    pub fencing_epoch: u64,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SecurityEventView {
    pub event_id: String,
    pub event_type: String,
    pub outcome: String,
    pub tenant_id: String,
    pub node_id: String,
    pub request_digest: String,
    pub security_gate: String,
    pub state_written: bool,
    pub authority: String,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ClusterReadModel {
    pub meta: ProjectionMeta,
    pub cluster_id: String,
    pub nodes: Vec<NodeView>,
    pub providers: Vec<ProviderView>,
    pub route_decisions: Vec<RouteDecisionView>,
    pub completions: Vec<CompletionView>,
}

pub fn local_reference_security_events(observed_at_ms: u64) -> Vec<SecurityEventView> {
    vec![
        SecurityEventView {
            event_id: "audit:node-register-preview-001".into(),
            event_type: "NodeRegistrationPreview".into(),
            outcome: "accepted-preview".into(),
            tenant_id: "tenant-reference".into(),
            node_id: "m6-local".into(),
            request_digest: "sha256:reference-register".into(),
            security_gate: "passed-reference-validation".into(),
            state_written: false,
            authority: "reference-only".into(),
            observed_at_ms,
        },
        SecurityEventView {
            event_id: "audit:node-heartbeat-preview-001".into(),
            event_type: "NodeHeartbeatPreview".into(),
            outcome: "rejected-reference".into(),
            tenant_id: "tenant-reference".into(),
            node_id: "spark".into(),
            request_digest: "sha256:reference-heartbeat".into(),
            security_gate: "rejected-before-state-write".into(),
            state_written: false,
            authority: "reference-only".into(),
            observed_at_ms,
        },
    ]
}

pub fn local_reference_projection(observed_at_ms: u64) -> ClusterReadModel {
    let meta = ProjectionMeta {
        source: "tachy-console:local-reference-projection".into(),
        source_revision: "local-reference.v0.1".into(),
        authority: "reference-only".into(),
        hot_path: false,
        observed_at_ms,
        environment_epoch: "env-local-reference-1".into(),
        stale: false,
        materialized: true,
    };
    ClusterReadModel {
        meta,
        cluster_id: "local-dev".into(),
        nodes: vec![
            NodeView {
                node_id: "m6-local".into(),
                tenant_id: "tenant-reference".into(),
                role: "node-agent-reference".into(),
                state: "ready".into(),
                registration_status: "reference-only".into(),
                node_agent_version: "node-agent.v0.1-reference".into(),
                last_heartbeat_ms: observed_at_ms,
                environment_epoch: "env-m6-reference-1".into(),
                capability_revision: "cap:m6-metal:v0.1".into(),
                provider_count: 1,
                data_plane_ready: true,
            },
            NodeView {
                node_id: "spark".into(),
                tenant_id: "tenant-reference".into(),
                role: "node-agent-reference".into(),
                state: "external".into(),
                registration_status: "not-enrolled".into(),
                node_agent_version: "unknown".into(),
                last_heartbeat_ms: 0,
                environment_epoch: "env-spark-reference-1".into(),
                capability_revision: "cap:spark-cuda:v0.1".into(),
                provider_count: 1,
                data_plane_ready: false,
            },
        ],
        providers: vec![
            ProviderView {
                provider_id: "provider:m6-reference".into(),
                node_id: "m6-local".into(),
                kind: "metal-reference".into(),
                state: "ready".into(),
                model_revisions: vec!["model-small@reference".into()],
                capability_revision: "cap:m6-metal:v0.1".into(),
                source: "local-reference".into(),
            },
            ProviderView {
                provider_id: "provider:spark-reference".into(),
                node_id: "spark".into(),
                kind: "cuda-reference".into(),
                state: "external".into(),
                model_revisions: vec!["model-small@reference".into()],
                capability_revision: "cap:spark-cuda:v0.1".into(),
                source: "local-reference".into(),
            },
        ],
        route_decisions: vec![RouteDecisionView {
            decision_id: "decision:reference-001".into(),
            scope_id: "scope:reference-001".into(),
            run_id: "run:reference-001".into(),
            tenant_id: "tenant-reference".into(),
            selected_endpoint: "provider:m6-reference".into(),
            run_epoch: 1,
            environment_epoch: "env-m6-reference-1".into(),
            completion_ref: "completion:reference-001".into(),
            actual_path: "LocalReuse".into(),
            hard_gate: "passed".into(),
            observed_at_ms,
        }],
        completions: vec![CompletionView {
            completion_id: "completion:reference-001".into(),
            demand_id: "demand:reference-001".into(),
            status: "Ready".into(),
            actual_path: "LocalReuse".into(),
            bytes_completed: 0,
            integrity_verified: true,
            consumer_visible: true,
            lease_epoch: 1,
            fencing_epoch: 1,
            observed_at_ms,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_contains_sources_and_safety_evidence() {
        let model = local_reference_projection(123);
        assert!(model.meta.materialized);
        assert!(!model.meta.stale);
        assert_eq!(model.meta.authority, "reference-only");
        assert!(!model.meta.hot_path);
        assert_eq!(model.nodes.len(), 2);
        assert_eq!(model.providers.len(), 2);
        assert_eq!(model.route_decisions[0].hard_gate, "passed");
        assert!(model.completions[0].integrity_verified);
        assert!(model.completions[0].consumer_visible);
    }

    #[test]
    fn projection_does_not_expose_payload_or_credentials() {
        let json = serde_json::to_string(&local_reference_projection(123)).unwrap();
        for forbidden in ["prompt", "secret", "private_key", "gpu_pointer"] {
            assert!(
                !json.contains(forbidden),
                "forbidden field leaked: {forbidden}"
            );
        }
    }

    #[test]
    fn security_event_projection_is_redacted_and_read_only() {
        let events = local_reference_security_events(123);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| !event.state_written));
        assert!(
            events
                .iter()
                .all(|event| event.authority == "reference-only")
        );
        let json = serde_json::to_string(&events).unwrap();
        for forbidden in ["token_proof", "bootstrap_token", "private_key", "prompt"] {
            assert!(
                !json.contains(forbidden),
                "sensitive field leaked: {forbidden}"
            );
        }
    }
}
