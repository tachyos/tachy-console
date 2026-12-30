//! Read-only cluster operations projection.
//!
//! This is a Console query model. It carries source and freshness metadata and
//! never becomes authority for leases, routing, Completion, or payload data.

mod scoped;
pub use scoped::ScopedRow;
pub(crate) use scoped::SyntheticViews;

use serde::Serialize;
use sha2::{Digest, Sha256};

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

/// Redacted, read-only RouteView projection. It carries source and freshness
/// facts for operators and audit consumers. It never grants execution access
/// and never includes the raw object reference or data-layer credentials.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct RouteViewProjection {
    pub route_view_generation: String,
    pub route_epoch: u64,
    pub member_epoch_digest: String,
    pub source_revision: u64,
    pub observed_at_ms: u64,
    pub max_staleness_ms: u64,
    pub tenant_scope_digest: String,
    pub object_ref_digest: String,
    pub layout_fingerprint: String,
    pub state_class: String,
    pub data_owner: String,
    pub tier: String,
    pub decision: String,
    pub consistency: String,
    pub freshness: String,
    pub stale_reason: Option<String>,
    pub allow_read: bool,
    pub allow_consume: bool,
    pub allow_release: bool,
    pub fallback_available: bool,
    pub replica_pending: bool,
    pub authority: String,
}

/// Input adapter for a RouteView snapshot. Raw tenant and object identities
/// are accepted only long enough to derive stable redacted digests. The
/// resulting Console projection never exposes either value or execution
/// credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteViewProjectionInput<'a> {
    pub route_view_generation: &'a str,
    pub route_epoch: u64,
    pub member_epoch_digest: &'a str,
    pub source_revision: u64,
    pub observed_at_ms: u64,
    pub max_staleness_ms: u64,
    pub tenant_scope: &'a str,
    pub object_ref: &'a str,
    pub layout_fingerprint: &'a str,
    pub state_class: &'a str,
    pub data_owner: &'a str,
    pub tier: &'a str,
    pub decision: &'a str,
    pub consistency: &'a str,
    pub allow_read: bool,
    pub allow_consume: bool,
    pub allow_release: bool,
    pub fallback_available: bool,
    pub replica_pending: bool,
    pub authority: &'a str,
}

/// Convert one RouteView snapshot to a read-only, redacted Console record.
/// This function performs no route lookup and grants no execution authority.
pub fn project_route_view(
    input: &RouteViewProjectionInput<'_>,
    now_ms: u64,
) -> RouteViewProjection {
    let time_stale = input.observed_at_ms > now_ms
        || input
            .observed_at_ms
            .checked_add(input.max_staleness_ms)
            .is_none_or(|end| now_ms >= end);
    // A recent observation can still report an obsolete source revision.
    let stale = time_stale || input.decision == "STALE" || input.consistency == "stale";
    // Never reflect unvalidated labels, raw identities or arbitrary enum
    // strings into the management response, even on diagnostic-only rows.
    let label = |value: &str| -> String {
        if value != input.tenant_scope && value != input.object_ref && public_label(value) {
            value.into()
        } else {
            String::new()
        }
    };
    let route_view_generation = label(input.route_view_generation);
    let member_epoch_digest = if member_digest(input.member_epoch_digest) {
        label(input.member_epoch_digest)
    } else {
        String::new()
    };
    let layout_fingerprint = label(input.layout_fingerprint);
    let data_owner = label(input.data_owner);
    let tier = match input.tier {
        "dram" | "nvme" => input.tier,
        _ => "unknown",
    };
    let decision = if is_known_decision(input.decision) {
        input.decision
    } else {
        "UNKNOWN"
    };
    let state_class = if is_known_state_class(input.state_class) {
        input.state_class
    } else {
        "unknown"
    };
    let tenant_scope_digest = digest_identity(input.tenant_scope);
    let object_ref_digest = digest_identity(input.object_ref);
    let structurally_valid = !route_view_generation.is_empty()
        && !member_epoch_digest.is_empty()
        && !layout_fingerprint.is_empty()
        && !data_owner.is_empty()
        && !tenant_scope_digest.is_empty()
        && !object_ref_digest.is_empty()
        && input.route_epoch > 0
        && input.source_revision > 0
        && tier != "unknown"
        && state_class != "unknown"
        && is_known_decision(input.decision)
        && is_known_consistency(input.consistency)
        && (!input.allow_consume || input.allow_read)
        && (!input.allow_release || input.allow_consume);
    let unknown =
        !structurally_valid || input.decision == "UNKNOWN" || input.consistency == "unknown";
    let actions_allowed = !unknown
        && !stale
        && input.decision == "FOUND"
        && input.consistency == "complete"
        && !input.fallback_available
        && !input.replica_pending;
    RouteViewProjection {
        route_view_generation,
        route_epoch: input.route_epoch,
        member_epoch_digest,
        source_revision: input.source_revision,
        observed_at_ms: input.observed_at_ms,
        max_staleness_ms: input.max_staleness_ms,
        tenant_scope_digest,
        object_ref_digest,
        layout_fingerprint,
        state_class: state_class.into(),
        data_owner,
        tier: tier.into(),
        decision: decision.into(),
        consistency: if stale {
            "stale"
        } else if unknown {
            "unknown"
        } else {
            input.consistency
        }
        .into(),
        freshness: if stale {
            "stale"
        } else if unknown {
            "unknown"
        } else {
            "fresh"
        }
        .into(),
        stale_reason: if time_stale {
            Some("observed_at_or_max_staleness".into())
        } else if stale {
            Some("routeview_source_stale".into())
        } else if !structurally_valid {
            Some("routeview_structural_validation".into())
        } else if unknown {
            Some("routeview_source_unknown".into())
        } else {
            None
        },
        allow_read: input.allow_read && actions_allowed,
        allow_consume: input.allow_consume && actions_allowed,
        allow_release: input.allow_release && actions_allowed,
        fallback_available: input.fallback_available,
        replica_pending: input.replica_pending,
        // Console is a read-only projection. Never let an upstream label turn
        // this object into an execution authority.
        authority: "reference-only".into(),
    }
}

// Public reference labels are compact identifiers, not free-form diagnostics.
fn public_label(value: &str) -> bool {
    tachy_contract_ref::valid_identifier(value)
        && !["unknown", "none", "null"]
            .iter()
            .any(|s| s.eq_ignore_ascii_case(value))
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-@".contains(&b))
}

fn member_digest(value: &str) -> bool {
    // The SDK emits SHA-256. Preserve the local reference projection's
    // established member-N and digest:member-reference labels.
    tachy_contract_ref::is_sha256(value.strip_prefix("sha256:").unwrap_or(value))
        || value == "digest:member-reference"
        || value
            .strip_prefix("member-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn is_known_decision(value: &str) -> bool {
    matches!(
        value,
        "FOUND" | "PARTIAL" | "MISS" | "STALE" | "CONFLICTING" | "UNKNOWN" | "MEMBER_DOWN"
    )
}

fn is_known_consistency(value: &str) -> bool {
    matches!(value, "complete" | "partial" | "unknown" | "stale")
}

fn is_known_state_class(value: &str) -> bool {
    matches!(
        value,
        "main_kv"
            | "index_kv"
            | "swa_stored_state"
            | "replay_state"
            | "runtime_state"
            | "multimodal_state"
    )
}

fn digest_identity(value: &str) -> String {
    if !tachy_contract_ref::valid_identifier(value) {
        return String::new();
    }
    format!("sha256:{:x}", Sha256::digest(value.as_bytes()))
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

/// Read-only Bundle registry projection. It carries immutable references and
/// verification state, never model bytes, credentials, or execution handles.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct BundleView {
    pub bundle_id: String,
    pub revision: u64,
    pub manifest_digest: String,
    pub provider_type: String,
    pub status: String,
    pub signature_status: String,
    pub compatibility_status: String,
    pub source_revision: String,
    pub environment_epoch: String,
    pub authority: String,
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
    pub route_views: Vec<RouteViewProjection>,
    pub completions: Vec<CompletionView>,
    pub bundles: Vec<BundleView>,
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
        route_views: vec![project_route_view(
            &RouteViewProjectionInput {
                route_view_generation: "routeview:reference-001",
                route_epoch: 9,
                member_epoch_digest: "digest:member-reference",
                source_revision: 12,
                observed_at_ms,
                max_staleness_ms: 1_000,
                tenant_scope: "tenant-reference",
                object_ref: "object-reference",
                layout_fingerprint: "paged-kv-v1",
                state_class: "main_kv",
                data_owner: "node-reference",
                tier: "dram",
                decision: "FOUND",
                consistency: "complete",
                allow_read: true,
                allow_consume: true,
                allow_release: false,
                fallback_available: false,
                replica_pending: false,
                authority: "reference-only",
            },
            observed_at_ms,
        )],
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
        bundles: vec![BundleView {
            bundle_id: "deepinfer-v4-1-flash-nvidia".into(),
            revision: 1,
            manifest_digest:
                "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            provider_type: "deepinfer".into(),
            status: "reference-only".into(),
            signature_status: "not-connected".into(),
            compatibility_status: "fixture-only".into(),
            source_revision: "local-reference.v0.1".into(),
            environment_epoch: "env-spark-reference-1".into(),
            authority: "reference-only".into(),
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
        assert_eq!(model.route_views[0].decision, "FOUND");
        assert!(!model.route_views[0].fallback_available);
        assert!(model.completions[0].integrity_verified);
        assert!(model.completions[0].consumer_visible);
        assert_eq!(model.bundles[0].provider_type, "deepinfer");
        assert_eq!(model.bundles[0].authority, "reference-only");
    }

    #[test]
    fn projection_does_not_expose_payload_or_credentials() {
        let json = serde_json::to_string(&local_reference_projection(123)).unwrap();
        for forbidden in [
            "prompt",
            "secret",
            "private_key",
            "gpu_pointer",
            "\"object_ref\":",
        ] {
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

    #[test]
    fn route_view_projection_redacts_identity_and_marks_stale_without_authorizing() {
        let projection = project_route_view(
            &RouteViewProjectionInput {
                route_view_generation: "routeview:test",
                route_epoch: 4,
                member_epoch_digest: "member-4",
                source_revision: 8,
                observed_at_ms: 10,
                max_staleness_ms: 5,
                tenant_scope: "tenant-secret",
                object_ref: "object-secret",
                layout_fingerprint: "layout-1",
                state_class: "main_kv",
                data_owner: "node-1",
                tier: "dram",
                decision: "FOUND",
                consistency: "complete",
                allow_read: true,
                allow_consume: true,
                allow_release: true,
                fallback_available: false,
                replica_pending: false,
                authority: "tachy-adapter",
            },
            20,
        );
        assert_eq!(projection.freshness, "stale");
        assert_eq!(projection.consistency, "stale");
        assert!(!projection.allow_read);
        assert!(!projection.allow_consume);
        assert_ne!(projection.tenant_scope_digest, "tenant-secret");
        assert_ne!(projection.object_ref_digest, "object-secret");
        let json = serde_json::to_string(&projection).unwrap();
        assert!(!json.contains("tenant-secret"));
        assert!(!json.contains("object-secret"));
    }

    #[test]
    fn route_view_projection_masks_actions_for_partial_or_pending_facts() {
        let projection = project_route_view(
            &RouteViewProjectionInput {
                route_view_generation: "routeview:partial",
                route_epoch: 4,
                member_epoch_digest: "member-4",
                source_revision: 8,
                observed_at_ms: 10,
                max_staleness_ms: 100,
                tenant_scope: "tenant-a",
                object_ref: "object-a",
                layout_fingerprint: "layout-1",
                state_class: "main_kv",
                data_owner: "node-1",
                tier: "dram",
                decision: "PARTIAL",
                consistency: "partial",
                allow_read: true,
                allow_consume: true,
                allow_release: true,
                fallback_available: false,
                replica_pending: true,
                authority: "tachy-adapter",
            },
            20,
        );
        assert!(!projection.allow_read);
        assert!(!projection.allow_consume);
        assert!(!projection.allow_release);

        let mut input = RouteViewProjectionInput {
            route_view_generation: "routeview:conflict",
            route_epoch: 4,
            member_epoch_digest: "member-4",
            source_revision: 8,
            observed_at_ms: 10,
            max_staleness_ms: 100,
            tenant_scope: "tenant-a",
            object_ref: "object-a",
            layout_fingerprint: "layout-1",
            state_class: "main_kv",
            data_owner: "node-1",
            tier: "dram",
            decision: "CONFLICTING",
            consistency: "complete",
            allow_read: true,
            allow_consume: true,
            allow_release: true,
            fallback_available: false,
            replica_pending: false,
            authority: "tachy-adapter",
        };
        let conflict = project_route_view(&input, 20);
        assert!(!conflict.allow_read);
        assert!(!conflict.allow_consume);
        assert!(!conflict.allow_release);
        input.decision = "FOUND";
        let found = project_route_view(&input, 20);
        assert!(found.allow_read);

        for (decision, consistency, freshness) in [
            ("FOUND", "stale", "stale"),
            ("STALE", "complete", "stale"),
            ("UNKNOWN", "complete", "unknown"),
            ("FOUND", "unknown", "unknown"),
        ] {
            let reported = RouteViewProjectionInput {
                decision,
                consistency,
                ..input.clone()
            };
            let row = project_route_view(&reported, 20);
            assert_eq!(row.freshness, freshness);
            assert_eq!(row.consistency, freshness);
            assert!(!row.allow_read && !row.allow_consume && !row.allow_release);
        }
        let blank = RouteViewProjectionInput {
            tenant_scope: " ",
            ..input.clone()
        };
        let row = project_route_view(&blank, 20);
        assert_eq!(row.freshness, "unknown");
        assert!(!row.allow_read && !row.allow_consume && !row.allow_release);

        input.state_class = "unknown_state";
        let unknown_state = project_route_view(&input, 20);
        assert!(!unknown_state.allow_read);
        assert!(!unknown_state.allow_consume);
    }

    fn route_view_input() -> RouteViewProjectionInput<'static> {
        RouteViewProjectionInput {
            route_view_generation: "routeview:valid",
            route_epoch: 4,
            member_epoch_digest: "member-4",
            source_revision: 8,
            observed_at_ms: 10,
            max_staleness_ms: 100,
            tenant_scope: "private-tenant",
            object_ref: "private-object",
            layout_fingerprint: "paged-kv-v1",
            state_class: "main_kv",
            data_owner: "node-1",
            tier: "dram",
            decision: "FOUND",
            consistency: "complete",
            allow_read: true,
            allow_consume: true,
            allow_release: true,
            fallback_available: false,
            replica_pending: false,
            authority: "reference-only",
        }
    }

    fn assert_unknown(row: &RouteViewProjection) {
        assert_eq!(row.consistency, "unknown");
        assert_eq!(row.freshness, "unknown");
        assert_eq!(row.authority, "reference-only");
        assert!(!row.allow_read && !row.allow_consume && !row.allow_release);
    }

    #[test]
    fn route_view_masks_actions_at_expiry_without_rewriting_source_evidence() {
        for (observed, budget, now) in [
            (21, 100, 20),
            (20, 0, 20),
            (10, 100, 110),
            (u64::MAX - 99, 100, u64::MAX - 1),
        ] {
            let input = RouteViewProjectionInput {
                observed_at_ms: observed,
                max_staleness_ms: budget,
                ..route_view_input()
            };
            let row = project_route_view(&input, now);
            assert_eq!(row.decision, "FOUND");
            assert_eq!(
                row.freshness, "stale",
                "observed={observed} budget={budget} now={now}"
            );
            assert_eq!(row.consistency, "stale");
            assert_eq!(
                row.stale_reason.as_deref(),
                Some("observed_at_or_max_staleness")
            );
            assert_eq!(row.authority, "reference-only");
            assert!(!row.allow_read && !row.allow_consume && !row.allow_release);
        }
        let input = RouteViewProjectionInput {
            observed_at_ms: u64::MAX - 100,
            ..route_view_input()
        };
        let fresh = project_route_view(&input, u64::MAX - 1);
        assert_eq!(fresh.freshness, "fresh");
        assert!(fresh.allow_read && fresh.allow_consume && fresh.allow_release);
        let expired = project_route_view(&input, u64::MAX);
        assert_eq!(expired.freshness, "stale");
        assert!(!expired.allow_read && !expired.allow_consume && !expired.allow_release);
    }

    #[test]
    fn route_permissions_must_form_a_valid_chain() {
        for read in [false, true] {
            for consume in [false, true] {
                for release in [false, true] {
                    let row = project_route_view(
                        &RouteViewProjectionInput {
                            allow_read: read,
                            allow_consume: consume,
                            allow_release: release,
                            ..route_view_input()
                        },
                        20,
                    );
                    if (consume && !read) || (release && !consume) {
                        assert_unknown(&row);
                    } else {
                        assert_eq!(
                            (row.allow_read, row.allow_consume, row.allow_release),
                            (read, consume, release)
                        );
                        assert_eq!(row.freshness, "fresh");
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_route_labels_and_invalid_identifiers_are_not_reflected() {
        let input = route_view_input();
        let bad = RouteViewProjectionInput {
            route_view_generation: "bad secret",
            member_epoch_digest: "bad-secret",
            layout_fingerprint: "<bad-secret>",
            state_class: "new-secret",
            data_owner: "bad-secret/addr",
            tier: "unknown-secret",
            decision: "unrecognized-secret",
            consistency: "bad-secret",
            authority: "secret",
            ..input.clone()
        };
        let row = project_route_view(&bad, 20);
        let json = serde_json::to_string(&row).unwrap();
        assert!(!json.contains("secret"));
        assert_eq!(row.decision, "UNKNOWN");
        assert_eq!(row.state_class, "unknown");
        assert_unknown(&row);
        for member in ["", " ", "unknown", "sha256:short", "bad-secret"] {
            let row = project_route_view(
                &RouteViewProjectionInput {
                    member_epoch_digest: member,
                    ..input.clone()
                },
                20,
            );
            assert_unknown(&row);
            assert!(row.member_epoch_digest.is_empty());
        }
        for owner in [
            input.tenant_scope,
            input.object_ref,
            r"bad\owner",
            "bad owner",
            "unknown",
        ] {
            let row = project_route_view(
                &RouteViewProjectionInput {
                    data_owner: owner,
                    ..input.clone()
                },
                20,
            );
            assert_unknown(&row);
            assert!(row.data_owner.is_empty());
        }
    }

    #[test]
    fn projection_preserves_official_sdk_identifiers_and_known_rejections() {
        let digest = "a".repeat(64);
        let input = RouteViewProjectionInput {
            route_view_generation: "3",
            member_epoch_digest: &digest,
            data_owner: "301",
            tier: "nvme",
            layout_fingerprint: "layout@v1",
            ..route_view_input()
        };
        let row = project_route_view(&input, 20);
        assert_eq!(row.route_view_generation, "3");
        assert_eq!(row.member_epoch_digest, digest);
        assert_eq!(row.data_owner, "301");
        assert_eq!(row.layout_fingerprint, "layout@v1");
        assert!(row.allow_consume);
        for decision in [
            "PARTIAL",
            "MEMBER_DOWN",
            "CONFLICTING",
            "UNKNOWN",
            "MISS",
            "STALE",
        ] {
            let row = project_route_view(
                &RouteViewProjectionInput {
                    decision,
                    ..input.clone()
                },
                20,
            );
            assert_eq!(row.decision, decision);
            assert!(!row.allow_read && !row.allow_consume && !row.allow_release);
        }
    }

    #[test]
    fn route_view_projection_forces_reference_authority_and_masks_invalid_facts() {
        let projection = project_route_view(
            &RouteViewProjectionInput {
                route_view_generation: "routeview:invalid",
                route_epoch: 0,
                member_epoch_digest: "",
                source_revision: 0,
                observed_at_ms: 10,
                max_staleness_ms: 100,
                tenant_scope: "tenant-a",
                object_ref: "object-a",
                layout_fingerprint: "layout-1",
                state_class: "main_kv",
                data_owner: "node-1",
                tier: "dram",
                decision: "FOUND",
                consistency: "complete",
                allow_read: true,
                allow_consume: true,
                allow_release: true,
                fallback_available: false,
                replica_pending: false,
                authority: "execution-authority",
            },
            20,
        );
        assert_eq!(projection.authority, "reference-only");
        assert_eq!(projection.freshness, "unknown");
        assert_eq!(projection.consistency, "unknown");
        assert!(!projection.allow_read);
        assert!(!projection.allow_consume);
        assert!(!projection.allow_release);
    }

    #[test]
    fn route_view_projection_rejects_missing_identity_even_when_epochs_are_present() {
        let projection = project_route_view(
            &RouteViewProjectionInput {
                route_view_generation: "",
                route_epoch: 1,
                member_epoch_digest: "member-1",
                source_revision: 1,
                observed_at_ms: 10,
                max_staleness_ms: 100,
                tenant_scope: "",
                object_ref: "",
                layout_fingerprint: "",
                state_class: "",
                data_owner: "node-1",
                tier: "",
                decision: "FOUND",
                consistency: "complete",
                allow_read: true,
                allow_consume: true,
                allow_release: true,
                fallback_available: false,
                replica_pending: false,
                authority: "reference-only",
            },
            20,
        );
        assert_eq!(projection.freshness, "unknown");
        assert_eq!(projection.consistency, "unknown");
        assert!(!projection.allow_read);
        assert!(!projection.allow_consume);
        assert!(!projection.allow_release);
    }
}
