#![forbid(unsafe_code)]
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{SystemTime, UNIX_EPOCH};

fn response(status: &str, value: serde_json::Value) -> Vec<u8> {
    let body = value.to_string();
    format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
}
struct HttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
}
fn request(s: &mut TcpStream) -> Option<HttpRequest> {
    let mut bytes = Vec::new();
    let mut buf = [0_u8; 4096];
    let (header_end, content_length) = loop {
        let n = s.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        bytes.extend_from_slice(&buf[..n]);
        if bytes.len() > 32 * 1024 {
            return None;
        }
        if let Some(pos) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = std::str::from_utf8(&bytes[..pos]).ok()?;
            let length = header
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    (name.eq_ignore_ascii_case("content-length"))
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if length > 32 * 1024 {
                return None;
            }
            if bytes.len() >= pos + 4 + length {
                break (pos, length);
            }
        }
    };
    let header = std::str::from_utf8(&bytes[..header_end]).ok()?;
    let line = header
        .lines()
        .next()?
        .split_whitespace()
        .collect::<Vec<_>>();
    if line.len() < 2 {
        return None;
    }
    Some(HttpRequest {
        method: line[0].to_owned(),
        path: line[1].to_owned(),
        body: bytes[header_end + 4..header_end + 4 + content_length].to_vec(),
    })
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn request_digest(body: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(body);
    format!("sha256:{digest:x}")
}

fn registration_preview(body: &[u8], observed_at_ms: u64) -> (String, serde_json::Value) {
    let request = match serde_json::from_slice::<tachy_console_contracts::NodeRegistrationRequest>(
        body,
    ) {
        Ok(request) => request,
        Err(_) => {
            return (
                "400 Bad Request".into(),
                serde_json::json!({"ok":false,"error":"invalid node registration request","security_gate":"rejected-before-state-write","mtls":"not-connected"}),
            );
        }
    };
    match request.validate(observed_at_ms) {
        Ok(()) => (
            "200 OK".into(),
            serde_json::json!({
                "ok": true,
                "mode": "preview",
                "accepted": true,
                "state_written": false,
                "security_gate": "passed-reference-validation",
                "cluster_id": request.cluster_id,
                "tenant_id": request.tenant_id,
                "node_id": request.node_id,
                "node_identity": request.node_identity,
                "node_agent_version": request.node_agent_version,
                "environment_epoch": request.environment_epoch,
                "capability_revision": request.capability_revision,
                "request_version": request.request_version,
                "idempotency_key_digest": request_digest(request.idempotency_key.as_bytes()),
                "mtls": "not-connected",
                "next": "production requires one-time token redemption, node-generated key, CSR and mTLS certificate issuance",
            }),
        ),
        Err(error) => (
            "422 Unprocessable Entity".into(),
            serde_json::json!({
                "ok": false,
                "accepted": false,
                "state_written": false,
                "security_gate": "rejected-before-state-write",
                "error": format!("invalid node registration: {error:?}"),
                "mtls": "not-connected",
            }),
        ),
    }
}

fn heartbeat_preview(body: &[u8], observed_at_ms: u64) -> (String, serde_json::Value) {
    let request = match serde_json::from_slice::<tachy_console_contracts::NodeHeartbeatRequest>(
        body,
    ) {
        Ok(request) => request,
        Err(_) => {
            return (
                "400 Bad Request".into(),
                serde_json::json!({"ok":false,"error":"invalid node heartbeat request","security_gate":"rejected-before-state-write","mtls":"not-connected"}),
            );
        }
    };
    match request.validate(observed_at_ms) {
        Ok(()) => (
            "200 OK".into(),
            serde_json::json!({
                "ok": true,
                "mode": "preview",
                "accepted": true,
                "state_written": false,
                "security_gate": "passed-reference-validation",
                "cluster_id": request.cluster_id,
                "tenant_id": request.tenant_id,
                "node_id": request.node_id,
                "node_identity": request.node_identity,
                "node_agent_version": request.node_agent_version,
                "environment_epoch": request.environment_epoch,
                "capability_revision": request.capability_revision,
                "status": request.status,
                "request_version": request.request_version,
                "idempotency_key_digest": request_digest(request.idempotency_key.as_bytes()),
                "mtls": "not-connected",
            }),
        ),
        Err(error) => (
            "422 Unprocessable Entity".into(),
            serde_json::json!({
                "ok": false,
                "accepted": false,
                "state_written": false,
                "security_gate": "rejected-before-state-write",
                "error": format!("invalid node heartbeat: {error:?}"),
                "mtls": "not-connected",
            }),
        ),
    }
}

fn node_preview_policy() -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "mode": "preview-policy",
        "authority": "reference-only",
        "state_written": false,
        "mtls": "not-connected",
        "production_registration": "unavailable",
        "hot_path": false,
        "security_gates": [
            "tenant_scope",
            "node_identity_binding",
            "environment_epoch",
            "capability_revision",
            "node_agent_version",
            "idempotency_key",
            "request_version",
            "observed_at_window",
            "registration_token_proof"
        ],
        "heartbeat_statuses": ["ready", "degraded", "draining", "offline"],
        "rejection_categories": [
            "invalid_json",
            "unknown_field",
            "invalid_tenant",
            "identity_mismatch",
            "invalid_epoch_or_capability",
            "invalid_version",
            "invalid_idempotency",
            "invalid_timestamp",
            "invalid_heartbeat_state"
        ],
        "sensitive_response_policy": "server_minimal_and_cli_redacted",
        "next_production_gates": [
            "one_time_token_redemption",
            "node_key_and_csr",
            "mtls_certificate_issuance",
            "durable_registration_ledger",
            "authorized_nodeagent_rpc"
        ]
    })
}

fn probe_json(port: u16, path: &str) -> serde_json::Value {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return serde_json::json!({"status":"unavailable","port":port,"path":path});
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return serde_json::json!({"status":"unavailable","port":port,"path":path});
    }
    let mut bytes = Vec::new();
    if stream.read_to_end(&mut bytes).is_err() {
        return serde_json::json!({"status":"unavailable","port":port,"path":path});
    }
    let text = String::from_utf8_lossy(&bytes);
    let Some((headers, body)) = text.split_once("\r\n\r\n") else {
        return serde_json::json!({"status":"invalid","port":port,"path":path});
    };
    let code = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("0");
    let payload = serde_json::from_str::<serde_json::Value>(body)
        .unwrap_or_else(|_| serde_json::json!({"raw":"unparseable"}));
    serde_json::json!({"status": if code.starts_with('2') {"ok"} else {"error"}, "http_status":code, "port":port, "path":path, "payload":payload})
}

fn preflight() -> serde_json::Value {
    serde_json::json!({
        "ok": true,
        "gate": "joint-control-plane-preflight",
        "core_principle": tachy_console_contracts::CORE_PRINCIPLE,
        "services": {
            "loom": probe_json(7312, "/v1/capabilities"),
            "warp": probe_json(7313, "/v1/capabilities"),
            "infer": probe_json(7315, "/v1/capabilities"),
            "tachy_control": probe_json(8521, "/healthz")
        },
        "production_gates": {
            "data_safety": "blocked",
            "identity_and_mtls": "blocked",
            "permissions": "blocked",
            "tenant_isolation": "blocked",
            "calculation_correctness": "blocked",
            "versions": "blocked",
            "ports": "blocked",
            "epochs": "blocked",
            "fencing": "blocked",
            "idempotency_store": "blocked",
            "completion": "blocked",
            "rollback": "blocked"
        },
        "performance_comparison_allowed": false,
        "result": "blocked",
        "reason": "production identity, tenant, durable command, Completion and rollback paths are not connected"
    })
}

fn handle(method: &str, path: &str, body: &[u8]) -> (String, serde_json::Value) {
    if method == "GET" && path == "/healthz" {
        return (
            "200 OK".into(),
            serde_json::json!({"ok":true,"service":"tachy-console","control_only":true,"port":7311}),
        );
    }
    if method == "GET"
        && (path == "/v1/cluster"
            || path == "/v1/nodes"
            || path == "/v1/providers"
            || path == "/v1/routing/decisions"
            || path == "/v1/completions")
    {
        let projection = tachy_console_api::read_model::local_reference_projection(now_ms());
        let value = match path {
            "/v1/nodes" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"nodes":projection.nodes})
            }
            "/v1/providers" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"providers":projection.providers})
            }
            "/v1/routing/decisions" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"route_decisions":projection.route_decisions})
            }
            "/v1/completions" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"completions":projection.completions})
            }
            _ => {
                serde_json::json!({"ok":true,"cluster_id":projection.cluster_id,"meta":projection.meta,"nodes":projection.nodes,"providers":projection.providers,"route_decisions":projection.route_decisions,"completions":projection.completions})
            }
        };
        return ("200 OK".into(), value);
    }
    if method == "GET" && path == "/v1/preflight" {
        return ("200 OK".into(), preflight());
    }
    if method == "GET" && path == "/v1/nodes/preview-policy" {
        return ("200 OK".into(), node_preview_policy());
    }
    if method == "GET" && path == "/v1/audit-events" {
        let observed_at_ms = now_ms();
        return (
            "200 OK".into(),
            serde_json::json!({
                "ok": true,
                "mode": "reference-audit-projection",
                "meta": {
                    "source": "tachy-console:local-reference-audit",
                    "source_revision": "local-reference-audit.v0.1",
                    "authority": "reference-only",
                    "hot_path": false,
                    "materialized": false,
                    "stale": false,
                    "observed_at_ms": observed_at_ms,
                    "state_written": false,
                    "mtls": "not-connected"
                },
                "events": tachy_console_api::read_model::local_reference_security_events(observed_at_ms)
            }),
        );
    }
    if method == "POST" && path == "/v1/nodes/register/preview" {
        return registration_preview(body, now_ms());
    }
    if method == "POST" && path == "/v1/nodes/heartbeat/preview" {
        return heartbeat_preview(body, now_ms());
    }
    if method == "POST" && path == "/v1/plan/preview" {
        let draft = match serde_json::from_slice::<tachy_console_contracts::PlanDraft>(body) {
            Ok(draft) => draft,
            Err(_) => {
                return (
                    "400 Bad Request".into(),
                    serde_json::json!({"ok":false,"error":"body must be a PlanDraft JSON object"}),
                );
            }
        };
        return match tachy_console_api::compile_plan(&draft, now_ms()) {
            Ok(plan) => (
                "200 OK".into(),
                serde_json::json!({"ok":true,"plan_id":plan.plan_id,"mode":"preview","resource_lease":false}),
            ),
            Err(_) => (
                "422 Unprocessable Entity".into(),
                serde_json::json!({"ok":false,"error":"invalid plan"}),
            ),
        };
    }
    (
        "404 Not Found".into(),
        serde_json::json!({"ok":false,"error":"not found"}),
    )
}
fn main() {
    let port = std::env::var("TACHY_CONSOLE_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7311);
    let bind = std::env::var("TACHY_CONSOLE_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = TcpListener::bind((bind.as_str(), port)).expect("bind Console port");
    eprintln!("tachy-console-service listen={bind}:{port}");
    for mut stream in listener.incoming().flatten() {
        if let Some(req) = request(&mut stream) {
            let result = handle(&req.method, &req.path, &req.body);
            let _ = stream.write_all(&response(&result.0, result.1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registration_json() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "cluster_id": "local-dev",
            "tenant_id": "tenant-a",
            "node_id": "m6-local",
            "node_identity": "node:m6-local:key-1",
            "node_agent_version": "node-agent.v0.1",
            "environment_epoch": "env-local-1",
            "capability_revision": "cap:metal:v1",
            "idempotency_key": "idem:register:m6-local:1",
            "token_proof": format!("sha256:{}", "a".repeat(64)),
            "request_version": tachy_console_contracts::NODE_ENROLLMENT_VERSION,
            "observed_at_ms": 1_000_u64,
        }))
        .unwrap()
    }

    fn heartbeat_json() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "cluster_id": "local-dev",
            "tenant_id": "tenant-a",
            "node_id": "m6-local",
            "node_identity": "node:m6-local:key-1",
            "node_agent_version": "node-agent.v0.1",
            "environment_epoch": "env-local-1",
            "capability_revision": "cap:metal:v1",
            "status": "ready",
            "idempotency_key": "idem:heartbeat:m6-local:1",
            "request_version": tachy_console_contracts::NODE_HEARTBEAT_VERSION,
            "observed_at_ms": 1_000_u64,
        }))
        .unwrap()
    }

    #[test]
    fn registration_preview_is_read_only_and_mtls_explicit() {
        let (status, value) = registration_preview(&registration_json(), 2_000);
        assert_eq!(status, "200 OK");
        assert_eq!(value["mode"], "preview");
        assert_eq!(value["state_written"], false);
        assert_eq!(value["mtls"], "not-connected");
    }

    #[test]
    fn heartbeat_preview_is_read_only_and_rejects_invalid_state() {
        let (status, value) = heartbeat_preview(&heartbeat_json(), 2_000);
        assert_eq!(status, "200 OK");
        assert_eq!(value["state_written"], false);
        let mut invalid: serde_json::Value = serde_json::from_slice(&heartbeat_json()).unwrap();
        invalid["status"] = serde_json::Value::String("shell".into());
        let (status, value) = heartbeat_preview(&serde_json::to_vec(&invalid).unwrap(), 2_000);
        assert_eq!(status, "422 Unprocessable Entity");
        assert_eq!(value["security_gate"], "rejected-before-state-write");
    }

    #[test]
    fn preview_rejects_malformed_json_before_any_state_write() {
        let (status, value) = registration_preview(br"{bad", 2_000);
        assert_eq!(status, "400 Bad Request");
        assert!(value.get("state_written").is_none());
        assert_eq!(value["security_gate"], "rejected-before-state-write");
    }

    #[test]
    fn preview_policy_is_read_only_and_blocks_production_registration() {
        let policy = node_preview_policy();
        assert_eq!(policy["mode"], "preview-policy");
        assert_eq!(policy["state_written"], false);
        assert_eq!(policy["mtls"], "not-connected");
        assert_eq!(policy["production_registration"], "unavailable");
        assert_eq!(policy["hot_path"], false);
    }

    #[test]
    fn audit_events_are_reference_only_and_do_not_claim_state_writes() {
        let (status, value) = handle("GET", "/v1/audit-events", &[]);
        assert_eq!(status, "200 OK");
        assert_eq!(value["mode"], "reference-audit-projection");
        assert_eq!(value["meta"]["authority"], "reference-only");
        assert_eq!(value["meta"]["materialized"], false);
        assert_eq!(value["meta"]["state_written"], false);
        assert_eq!(value["meta"]["mtls"], "not-connected");
        assert!(value["events"].as_array().unwrap().iter().all(|event| {
            event["state_written"] == false && event["authority"] == "reference-only"
        }));
    }
}
