#![forbid(unsafe_code)]
mod scoped;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

fn wire(status: &str, content_type: &str, body: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store, private\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; base-uri 'none'; frame-ancestors 'none'; connect-src 'self'; script-src 'self'; style-src 'self'; form-action 'none'\r\nConnection: close\r\n\r\n{body}",body.len()).into_bytes()
}
fn response(status: &str, value: serde_json::Value) -> Vec<u8> {
    wire(status, "application/json", &value.to_string())
}
struct HttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
    authorization: Option<String>,
    host: String,
    origin: Option<String>,
    is_json: bool,
}

fn request(s: &mut TcpStream) -> Option<HttpRequest> {
    const MAX_BODY: usize = 32 * 1024;
    let mut bytes = Vec::new();
    let mut buf = [0u8; 4096];
    let (mut req, body_start, body_len) = loop {
        let n = s.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        bytes.extend_from_slice(&buf[..n]);
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut parsed = httparse::Request::new(&mut headers);
        let pos = match parsed.parse(&bytes).ok()? {
            httparse::Status::Partial if bytes.len() < 8192 => continue,
            httparse::Status::Complete(pos) if pos <= 8192 => pos,
            _ => return None,
        };
        let mut req = HttpRequest {
            method: parsed.method?.into(),
            path: parsed.path?.into(),
            body: vec![],
            authorization: None,
            host: String::new(),
            origin: None,
            is_json: false,
        };
        let mut seen = std::collections::HashSet::new();
        let mut length = 0;
        for h in parsed.headers.iter() {
            let name = h.name.to_ascii_lowercase();
            let value = std::str::from_utf8(h.value).ok()?;
            match name.as_str() {
                "host" | "origin" | "authorization" | "content-length" | "content-type"
                    if !seen.insert(name.clone()) =>
                {
                    return None;
                }
                "host" => req.host = value.into(),
                "origin" => req.origin = Some(value.into()),
                "authorization" => req.authorization = Some(value.into()),
                "content-length" if value.bytes().all(|c| c.is_ascii_digit()) => {
                    length = value.parse::<usize>().ok()?
                }
                "content-type" => req.is_json = value.eq_ignore_ascii_case("application/json"),
                "content-length" | "transfer-encoding" | "x-tenant-id" | "x-project-id"
                | "x-subject" | "x-role" | "x-verified" => return None,
                _ => {}
            }
        }
        if length > MAX_BODY || bytes.len() > pos + length {
            return None;
        }
        break (req, pos, length);
    };
    req.body.extend_from_slice(&bytes[body_start..]);
    let already = req.body.len();
    req.body.resize(body_len, 0);
    s.read_exact(&mut req.body[already..]).ok()?;
    Some(req)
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
    let request = match tachy_console_contracts::json_object::<
        tachy_console_contracts::NodeRegistrationRequest,
    >(body)
    {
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
    let request = match tachy_console_contracts::json_object::<
        tachy_console_contracts::NodeHeartbeatRequest,
    >(body)
    {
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

fn preflight(demo: bool) -> serde_json::Value {
    let probe = |port, path| {
        if demo {
            serde_json::json!({"status":"not_probed","port":port})
        } else {
            probe_json(port, path)
        }
    };
    serde_json::json!({
        "ok": true,
        "gate": "joint-control-plane-preflight",
        "mode": if demo { "demo" } else { "management" },
        "core_principle": tachy_console_contracts::CORE_PRINCIPLE,
        "services": {
            "loom": probe(7312, "/v1/capabilities"),
            "warp": probe(7313, "/v1/capabilities"),
            "infer": probe(7315, "/v1/capabilities"),
            "tachy_control": probe(8521, "/healthz")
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

// Keep the management gate, reference data and response labels in sync.
fn reference_read_model(path: &str) -> bool {
    matches!(
        path,
        "/v1/cluster"
            | "/v1/nodes"
            | "/v1/providers"
            | "/v1/bundles"
            | "/v1/routing/decisions"
            | "/v1/routing/routeviews"
            | "/v1/completions"
            | "/v1/audit-events"
    )
}

fn handle(method: &str, path: &str, body: &[u8], demo: bool) -> (String, serde_json::Value) {
    if method == "GET" && path == "/healthz" {
        return (
            "200 OK".into(),
            serde_json::json!({"ok":true,"service":"tachy-console","control_only":true,"port":7311}),
        );
    }
    let reference = method == "GET" && reference_read_model(path);
    if !demo && reference {
        return (
            "503 Service Unavailable".into(),
            serde_json::json!({"ok":false,"mode":"management","error":"read_model_unavailable"}),
        );
    }
    if reference && path != "/v1/audit-events" {
        let projection = tachy_console_api::read_model::local_reference_projection(now_ms());
        let value = match path {
            "/v1/nodes" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"nodes":projection.nodes})
            }
            "/v1/providers" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"providers":projection.providers})
            }
            "/v1/bundles" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"bundles":projection.bundles})
            }
            "/v1/routing/decisions" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"route_decisions":projection.route_decisions})
            }
            "/v1/routing/routeviews" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"route_views":projection.route_views})
            }
            "/v1/completions" => {
                serde_json::json!({"ok":true,"meta":projection.meta,"completions":projection.completions})
            }
            _ => {
                serde_json::json!({"ok":true,"cluster_id":projection.cluster_id,"meta":projection.meta,"nodes":projection.nodes,"providers":projection.providers,"route_decisions":projection.route_decisions,"route_views":projection.route_views,"completions":projection.completions})
            }
        };
        return ("200 OK".into(), value);
    }
    if method == "GET" && path == "/v1/preflight" {
        return ("200 OK".into(), preflight(demo));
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
        let draft = match tachy_console_contracts::json_object::<tachy_console_contracts::PlanDraft>(
            body,
        ) {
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
                serde_json::json!({"ok":true,"plan_id":plan.plan_id,"mode":"preview","authority":"unscoped-reference-only","execution_allowed":false,"resource_lease":false}),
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
fn serve(
    req: &HttpRequest,
    preview: Option<&mut scoped::LocalPreview>,
    actual_port: u16,
    demo: bool,
) -> Vec<u8> {
    if req.path.starts_with("/v1/scoped/") {
        let (status, value) = match preview {
            Some(local) => local.handle(req, now_ms()),
            None => scoped::unavailable(),
        };
        return response(&status, value);
    }
    // Never silently downgrade a scoped operation to an anonymous fixture.
    if req.authorization.is_some() {
        let (status, value) = scoped::unavailable();
        return response(&status, value);
    }
    if preview.is_some() && req.method == "GET" {
        let asset = match req.path.as_str() {
            "/tenancy" => Some((
                "text/html; charset=utf-8",
                include_str!("../../../ui/tenancy.html"),
            )),
            "/tenancy.js" => Some((
                "text/javascript; charset=utf-8",
                include_str!("../../../ui/tenancy.js"),
            )),
            "/tenancy.css" => Some((
                "text/css; charset=utf-8",
                include_str!("../../../ui/tenancy.css"),
            )),
            _ => None,
        };
        if let Some((kind, body)) = asset {
            return wire("200 OK", kind, body);
        }
    }
    let (status, mut value) = handle(&req.method, &req.path, &req.body, demo);
    if demo && req.method == "GET" && reference_read_model(&req.path) {
        // Keep the established operation-specific audit mode on the wire.
        if value.get("mode").is_some() {
            value["console_mode"] = serde_json::json!("demo");
        } else {
            value["mode"] = serde_json::json!("demo");
        }
    }
    if req.path == "/healthz" && req.method == "GET" {
        value["mode"] = serde_json::json!(if demo { "demo" } else { "management" });
        value["port"] = serde_json::json!(actual_port);
        value["tenant_preview"] = serde_json::json!(preview.is_some());
    }
    response(&status, value)
}

fn console_port(value: Result<String, std::env::VarError>) -> io::Result<u16> {
    let raw = value.map(Some).or_else(|err| match err {
        std::env::VarError::NotPresent => Ok(None),
        std::env::VarError::NotUnicode(_) => Err(io::Error::other("invalid console port")),
    })?;
    tachy_control_http::port(
        raw.as_deref().map(std::ffi::OsStr::new),
        tachy_control_http::CONSOLE_PORT,
    )
    .map_err(|_| io::Error::other("invalid console port"))
}

// The Web creates or migrates the database. The API may only open an existing
// typed store. Embed the same read-only verifier so no checkout is needed at run time.
fn demo_enabled(bind: &str) -> io::Result<bool> {
    use std::process::{Command, Stdio};
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() {
        return Ok(false);
    }
    let invalid =
        || io::Error::other("expected --demo-db PATH and an initialized local demo database");
    let [flag, path] = args.as_slice() else {
        return Err(invalid());
    };
    if flag != "--demo-db" || path.is_empty() || bind != "127.0.0.1" {
        return Err(invalid());
    }
    let checked = Command::new("python3")
        .args([
            "-IB",
            "-c",
            concat!(
                include_str!("../../../tools/demo_format.py"),
                "\nvalidate_existing(sys.argv[1])\n"
            ),
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| invalid())?;
    if !checked.success() {
        return Err(invalid());
    }
    Ok(true)
}

fn main() -> io::Result<()> {
    let port = console_port(std::env::var("TACHY_CONSOLE_PORT"))?;
    let bind = std::env::var("TACHY_CONSOLE_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let demo = demo_enabled(&bind)?;
    let session_file = if demo {
        std::env::var_os("TACHY_CONSOLE_SYNTHETIC_SESSION_FILE")
    } else {
        None
    };
    let listener = TcpListener::bind((bind.as_str(), port))?;
    let mut preview = session_file
        .map(|f| {
            scoped::LocalPreview::bootstrap(
                std::path::Path::new(&f),
                &format!("{bind}:{port}"),
                now_ms(),
            )
        })
        .transpose()?;
    eprintln!(
        "tachy-console-service listen={bind}:{port} mode={} synthetic_preview={}",
        if demo { "demo" } else { "management" },
        preview.is_some()
    );
    for mut stream in listener.incoming().flatten() {
        let timeout = Some(Duration::from_secs(3));
        if stream.set_read_timeout(timeout).is_err() || stream.set_write_timeout(timeout).is_err() {
            continue;
        }
        let result = match request(&mut stream) {
            Some(req) => serve(&req, preview.as_mut(), port, demo),
            None => response(
                "400 Bad Request",
                serde_json::json!({"ok":false,"error":"invalid request"}),
            ),
        };
        let _ = stream.write_all(&result);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_missing_port_defaults_and_explicit_ports_are_canonical() {
        use std::env::VarError;
        assert_eq!(console_port(Err(VarError::NotPresent)).unwrap(), 7311);
        assert!(console_port(Err(VarError::NotUnicode(Default::default()))).is_err());
        for bad in [
            "",
            " ",
            "0",
            "0000",
            "+7311",
            "07311",
            "-1",
            " 7311",
            "7311 ",
            "７３１１",
            "7314",
            "65536",
            "7312",
            "7313",
            "7315",
            "7316",
            "8520",
            "8521",
            "8522",
        ] {
            assert!(console_port(Ok(bad.into())).is_err());
        }
        for valid in [1, 7311, 17626, 65535] {
            assert_eq!(console_port(Ok(valid.to_string())).unwrap(), valid);
        }
    }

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

    const REFERENCE_PATHS: [&str; 8] = [
        "/v1/cluster",
        "/v1/nodes",
        "/v1/providers",
        "/v1/bundles",
        "/v1/routing/decisions",
        "/v1/routing/routeviews",
        "/v1/completions",
        "/v1/audit-events",
    ];

    #[test]
    fn management_never_serves_local_reference_data() {
        for path in REFERENCE_PATHS {
            let (status, value) = handle("GET", path, &[], false);
            assert_eq!(status, "503 Service Unavailable", "{path}");
            assert_eq!(
                value,
                serde_json::json!({
                    "ok": false, "mode": "management", "error": "read_model_unavailable"
                })
            );
        }
    }

    #[test]
    fn every_reference_response_on_the_wire_is_marked_as_demo() {
        for path in REFERENCE_PATHS {
            let request = HttpRequest {
                method: "GET".into(),
                path: path.into(),
                body: vec![],
                authorization: None,
                host: "localhost".into(),
                origin: None,
                is_json: false,
            };
            let wire = String::from_utf8(serve(&request, None, 7311, true)).unwrap();
            let (headers, body) = wire.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 200 OK"));
            let value: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(value["meta"]["authority"], "reference-only", "{path}");
            if path == "/v1/audit-events" {
                assert_eq!(value["mode"], "reference-audit-projection");
                assert_eq!(value["console_mode"], "demo");
            } else {
                assert_eq!(value["mode"], "demo", "{path}");
            }
        }
    }

    #[test]
    fn demo_preflight_does_not_query_management_services() {
        let (_, value) = handle("GET", "/v1/preflight", &[], true);
        assert!(
            value["services"]
                .as_object()
                .unwrap()
                .values()
                .all(|probe| probe["status"] == "not_probed" && probe.get("payload").is_none())
        );
        assert_eq!(value["result"], "blocked");
    }

    #[test]
    fn audit_events_are_reference_only_and_do_not_claim_state_writes() {
        let (status, value) = handle("GET", "/v1/audit-events", &[], true);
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

    #[test]
    fn bundle_query_is_reference_only_and_contains_no_payload() {
        let (status, value) = handle("GET", "/v1/bundles", &[], true);
        assert_eq!(status, "200 OK");
        assert_eq!(value["meta"]["authority"], "reference-only");
        let bundles = value["bundles"].as_array().expect("bundle projection");
        assert_eq!(bundles.len(), 1);
        assert_eq!(bundles[0]["provider_type"], "deepinfer");
        assert_eq!(bundles[0]["authority"], "reference-only");
        let encoded = serde_json::to_string(&value).unwrap();
        for forbidden in ["weights", "private_key", "gpu_pointer", "cuda_ipc"] {
            assert!(!encoded.contains(forbidden));
        }
    }
}
