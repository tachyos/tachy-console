#![forbid(unsafe_code)]

//! Read-only cluster CLI for Tachy Console.
//!
//! This binary intentionally has no node shell, Docker/Podman, GPU, Provider,
//! or data-plane access. It talks to the Console Query API and performs local
//! preflight checks. Command writes will only be added after identity,
//! tenant-scope, durable idempotency, approval, Completion, and rollback gates
//! are implemented by the Console service.

mod lab;
mod management;
mod scoped;
use serde_json::Value;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::time::Duration;
use tachy_control_http::{CONSOLE_PORT, CONSOLE_WEB_PORT, CONTROL_PORTS, registered_role};

const DEFAULT_URL: &str = "http://127.0.0.1:7311";
const FORBIDDEN_DIGIT: char = '4';

fn usage() -> &'static str {
    "tachyctl (read-only)\n\nUSAGE:\n  tachyctl [--url URL] [--json] management status     (Console Web 7316)\n  tachyctl [--url URL] [--json] cluster list\n  tachyctl [--url URL] [--json] node list\n  tachyctl [--url URL] [--json] provider list\n  tachyctl [--url URL] [--json] route list\n  tachyctl [--url URL] [--json] completion list\n  tachyctl [--url URL] [--json] --body-file FILE node register-preview\n  tachyctl [--url URL] [--json] --body-file FILE node heartbeat-preview\n  tachyctl [--url URL] [--json] node preview-policy\n  tachyctl [--url URL] [--json] audit list\n  tachyctl [--url URL] [--json] health\n  tachyctl [--url URL] [--json] verify ports\n  tachyctl [--url URL] [--json] verify preflight\n\nSYNTHETIC PREVIEW (loopback only; no production commands):\n  tachyctl --session-file FILE tenant list\n  tachyctl --session-file FILE --generation N tenant select SCOPE_DIGEST\n  tachyctl --session-file FILE --generation N [--limit 1..32] [--cursor ID] cluster|node|provider|route|completion|audit list\n  tachyctl --session-file FILE --generation N quality list\n  tachyctl --session-file FILE --generation N --body-file DRAFT plan preview\n\nLOCAL FACTORY LAB (read-only simulation on 127.0.0.1:7316):\n  tachyctl [--json] [--url URL] lab snapshot platform|alpha|alpha-one|alpha-two|beta\n  tachyctl [--json] [--url URL] lab receipt IDEMPOTENCY_KEY\n  tachyctl [--json] [--url URL] lab cost A|B|owned|inclusive|production|zero|-\n  tachyctl [--json] [--url URL] lab delivery four|retry2|retry3|single8 CASE QUALITY\n  tachyctl [--json] [--url URL] lab allocation|billing demo|-\n  tachyctl [--json] [--url URL] lab gravity demo|-\n  tachyctl [--json] [--url URL] lab window demo|-\n  tachyctl [--json] [--url URL] lab batch demo|expand|normal|late|cancel|corrupt|rebound|-\n  tachyctl [--json] [--url URL] lab stream demo|normal|gap|cancel|corrupt|rebound|late|cut|-\n  tachyctl [--json] [--url URL] lab ready demo|ready|expired|gap|relist|project|revision|destination|registration|revoked|budget|stale|corrupt|rebound|-\n  tachyctl [--json] [--url URL] lab prepare demo|CASE|-\n  Prepare cases include normal, future, omitted_required, fallback_missing,\n  duplicate_member, no_slot, gap, private, missing, old_generation, unsynced,\n  revoked, cancelled, reader, slot_changed, late_grant, misbound, corrupt,\n  wrong_domain and materialize. For stdin, supply one token_prepare object with\n  case, storage (staging|shared), proof (fixed|estimated|filtered|no_candidate|\n  no_supply|prefill), decode_ms (0..300) and hourly_yuan (0..10000, 0 unknown).\n  tachyctl [--json] [--url URL] lab cell SCENARIO\n  SCENARIO is ready, prefix, full, duplicate, stale, corrupt, rebound, cancelled,\n  unused, late_reader, recovered, lost_member or unmetered.\n  Use - for one cost, allocation, billing, gravity, ready, stream, batch, prepare or window request on stdin (maximum 8192 bytes).\n  Delivery CASE is ready. The four dataset also supports missing, duplicate, stale, hole,\n  cancelled, unauthorized and unused. QUALITY is passed, pending, failed, late or timeout.\n  Lab defaults to http://127.0.0.1:7316. This exact URL is also accepted explicitly.\n  Isolated tests may use unregistered 127.0.0.1 ports without the digit 4.\n  Lab queries never use session files or TACHY_CONSOLE_URL.\n\nEnvironment:\n  TACHY_CONSOLE_URL   default http://127.0.0.1:7311\n  verify ports checks the standard registry offline. Local test overrides cannot pass this check.\n\nWrite commands are intentionally unavailable until the Console production\nidentity, tenant, idempotency, approval, Completion, and rollback gates pass."
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tachyctl: {error}");
            ExitCode::from(1)
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    if args.is_empty() || (args.len() == 1 && matches!(args[0].as_str(), "--help" | "-h")) {
        println!("{}", usage());
        return Ok(());
    }
    let mut url = None;
    let mut json = false;
    let mut body_file = None;
    let mut scoped = scoped::Options::default();
    let mut positionals = Vec::new();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let mut param = || {
            iter.next()
                .filter(|value| !value.trim().is_empty() && !value.starts_with('-'))
                .ok_or("missing option value")
        };
        match arg.as_str() {
            "--url" if url.is_none() => url = Some(param()?),
            "--json" if !json => json = true,
            "--body-file" if body_file.is_none() => body_file = Some(param()?),
            "--session-file" if scoped.file.is_none() => scoped.file = Some(param()?),
            "--generation" if scoped.generation.is_none() => {
                scoped.generation = Some(param()?.parse().map_err(|_| "invalid generation")?)
            }
            "--limit" if scoped.limit.is_none() => {
                scoped.limit = Some(param()?.parse().map_err(|_| "invalid limit")?)
            }
            "--cursor" if scoped.cursor.is_none() => scoped.cursor = Some(param()?),
            "-" if positionals == ["lab", "cost"]
                || positionals == ["lab", "allocation"]
                || positionals == ["lab", "billing"]
                || positionals == ["lab", "gravity"]
                || positionals == ["lab", "window"]
                || positionals == ["lab", "ready"]
                || positionals == ["lab", "prepare"]
                || positionals == ["lab", "stream"]
                || positionals == ["lab", "batch"] =>
            {
                positionals.push(arg)
            }
            value if value.starts_with('-') || value.is_empty() => {
                return Err("unknown, repeated or empty option".into());
            }
            value => positionals.push(value.to_owned()),
        }
    }
    let has_scope_options = scoped.file.is_some()
        || scoped.generation.is_some()
        || scoped.limit.is_some()
        || scoped.cursor.is_some();
    if positionals.first().is_some_and(|p| p == "management") {
        if has_scope_options || body_file.is_some() || positionals != ["management", "status"] {
            return Err(
                "expected management status without credentials, paging or --body-file".into(),
            );
        }
        print_value(management::status(web_port(url.as_deref())?)?, json);
        return Ok(());
    }
    if positionals.first().is_some_and(|p| p == "lab") {
        if has_scope_options || body_file.is_some() {
            return Err("lab queries do not accept credentials, paging or --body-file".into());
        }
        return lab::run(url.as_deref(), &positionals[1..], json);
    }
    if has_scope_options {
        return scoped.run(url.as_deref(), &positionals, body_file.as_deref(), json);
    }
    let url = url
        .or_else(|| env::var("TACHY_CONSOLE_URL").ok())
        .unwrap_or_else(|| DEFAULT_URL.to_owned());
    if positionals.is_empty() {
        return Err(usage().to_owned());
    }
    let command = positionals.join(" ");
    if body_file.is_some()
        && !matches!(
            command.as_str(),
            "node register-preview" | "node heartbeat-preview"
        )
    {
        return Err("unexpected --body-file".into());
    }
    match command.as_str() {
        "cluster list" => print_value(get_json(&url, "/v1/cluster")?, json),
        "node list" => {
            let mut list = get_json(&url, "/v1/nodes")?;
            let obj = list.as_object_mut().ok_or("invalid nodes response")?;
            if !obj.get("nodes").is_some_and(Value::is_array) {
                return Err("invalid nodes response".into());
            }
            obj.insert("source".into(), Value::String("/v1/nodes".into()));
            print_value(list, json);
        }
        "health" => print_value(get_json(&url, "/healthz")?, json),
        "provider list" => print_value(get_json(&url, "/v1/providers")?, json),
        "route list" => print_value(get_json(&url, "/v1/routing/decisions")?, json),
        "completion list" => print_value(get_json(&url, "/v1/completions")?, json),
        "node register-preview" => {
            let path = body_file.ok_or("node register-preview requires --body-file FILE")?;
            let body = read_body(&path)?;
            print_value(post_json(&url, "/v1/nodes/register/preview", &body)?, json);
        }
        "node heartbeat-preview" => {
            let path = body_file.ok_or("node heartbeat-preview requires --body-file FILE")?;
            let body = read_body(&path)?;
            print_value(post_json(&url, "/v1/nodes/heartbeat/preview", &body)?, json);
        }
        "node preview-policy" => print_value(get_json(&url, "/v1/nodes/preview-policy")?, json),
        "audit list" => print_value(get_json(&url, "/v1/audit-events")?, json),
        "verify ports" => verify_ports(&url, json)?,
        "verify preflight" => {
            print_value(get_json(&url, "/v1/preflight")?, json);
            return Err("preflight is blocked. performance comparison is not allowed".to_owned());
        }
        _ => return Err(format!("unsupported command\n\n{}", usage())),
    }
    Ok(())
}

// No implicit HTTP port, address resolution, alternate spelling or base path.
// Parsing also serves the offline diagnostic, so keep role validation separate.
fn parse_url(url: &str) -> Result<(&str, u16), String> {
    let error = "expected a loopback HTTP URL with an explicit canonical port";
    let rest = url.strip_prefix("http://").ok_or(error)?;
    let (host, text) = rest
        .strip_suffix('/')
        .unwrap_or(rest)
        .split_once(':')
        .ok_or(error)?;
    let port = text.parse::<u16>().map_err(|_| error)?;
    if !matches!(host, "127.0.0.1" | "localhost") || port == 0 || port.to_string() != text {
        return Err(error.into());
    }
    Ok((host, port))
}

const BAD_URL: &str =
    "expected http://127.0.0.1:7316 or an unregistered loopback test port without digit 4";

fn web_port(url: Option<&str>) -> Result<u16, &'static str> {
    let Some(url) = url else {
        return Ok(CONSOLE_WEB_PORT);
    };
    let (_, port) = parse_url(url).map_err(|_| BAD_URL)?;
    if url != format!("http://127.0.0.1:{port}")
        || port < 1024
        || port.to_string().contains(FORBIDDEN_DIGIT)
        || (port != CONSOLE_WEB_PORT && registered_role(port).is_some())
    {
        return Err(BAD_URL);
    }
    Ok(port)
}

fn preview_target(url: &str) -> Result<(&str, u16), String> {
    let (host, value) = parse_url(url)?;
    tachy_control_http::port(Some(value.to_string().as_ref()), CONSOLE_PORT)
        .map(|port| (host, port))
        .map_err(|_| "not a local Console preview port".to_owned())
}

fn read_body(path: &str) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    fs::File::open(path)
        .map_err(|_| "cannot open preview input")?
        .take(32769)
        .read_to_end(&mut body)
        .map_err(|_| "cannot read preview input")?;
    if body.is_empty() || body.len() > 32768 {
        return Err("invalid preview input length".into());
    }
    Ok(body)
}
fn get_json(base_url: &str, path: &str) -> Result<Value, String> {
    request_json(base_url, path, None, None)
}
fn post_json(base_url: &str, path: &str, body: &[u8]) -> Result<Value, String> {
    request_json(base_url, path, Some(body), None)
}
fn request_json(
    base_url: &str,
    path: &str,
    body: Option<&[u8]>,
    token: Option<&str>,
) -> Result<Value, String> {
    let (host, port) = preview_target(base_url)?;
    send_json(host, port, path, body, token)
}

fn send_json(
    host: &str,
    port: u16,
    path: &str,
    body: Option<&[u8]>,
    token: Option<&str>,
) -> Result<Value, String> {
    let method = if body.is_some() { "POST" } else { "GET" };
    let body = body.unwrap_or_default();
    if body.len() > 32 * 1024 {
        return Err("request body exceeds local preview limit".into());
    }
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|_| "Console unavailable")?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|_| "cannot set timeout")?;
    let auth = token
        .map(|key| format!("Authorization: Bearer {key}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\n{auth}Accept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.write_all(body))
        .map_err(|_| "Console request failed")?;
    let mut bytes = Vec::new();
    stream
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|_| "Console response unavailable")?;
    if bytes.len() > 1_048_576 {
        return Err("Console response too large".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "invalid Console response")?;
    let (headers, body) = text
        .split_once("\r\n\r\n")
        .ok_or("invalid Console response")?;
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("invalid Console status")?;
    let value: Value = serde_json::from_str(body).map_err(|_| "invalid Console JSON")?;
    if !(200..300).contains(&status) {
        // Never print the response body, even if a server embeds a secret in an error string.
        if status == 503 && value["error"] == "read_model_unavailable" {
            return Err(
                "Console read model unavailable. For the local inventory use management status"
                    .into(),
            );
        }
        if status == 404 && path == "/api/management/status" {
            return Err("management status requires the management Web service".into());
        }
        let reason = match (status, value["security_gate"].as_str()) {
            (_, Some("rejected-before-state-write")) => "rejected-before-state-write",
            (409, _) => "intent conflict",
            (403, _) => "access denied or stale scope",
            _ => "request rejected",
        };
        return Err(format!("Console returned HTTP {status}: {reason}"));
    }
    Ok(value)
}

fn print_value(value: Value, as_json: bool) {
    let value = redact_sensitive(value);
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
        );
    } else {
        println!("{}", summarize(&value));
    }
}

fn redact_sensitive(value: Value) -> Value {
    const SENSITIVE_KEYS: [&str; 11] = [
        "session_token",
        "token_proof",
        "bootstrap_token",
        "private_key",
        "secret",
        "credential",
        "credentials",
        "authorization",
        "client_key",
        "csr",
        "api_key",
    ];
    match value {
        Value::Object(mut object) => {
            for key in SENSITIVE_KEYS {
                if object.contains_key(key) {
                    object.insert(key.to_owned(), Value::String("[REDACTED]".into()));
                }
            }
            for nested in object.values_mut() {
                let value = std::mem::replace(nested, Value::Null);
                *nested = redact_sensitive(value);
            }
            Value::Object(object)
        }
        Value::Array(values) => Value::Array(values.into_iter().map(redact_sensitive).collect()),
        other => other,
    }
}

fn summarize(value: &Value) -> String {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| format!("{key}: {}", summarize(value)))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Array(items) => items.iter().map(summarize).collect::<Vec<_>>().join("\n"),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn port_report(console_port: u16) -> Value {
    let valid = console_port == CONSOLE_PORT
        && registered_role(console_port) == Some("tachy-console-api")
        && CONTROL_PORTS
            .iter()
            .all(|(port, _)| !port.to_string().contains(FORBIDDEN_DIGIT));
    let checks: Vec<_> = CONTROL_PORTS
        .iter()
        .map(|&(port, role)| {
            serde_json::json!({
                "port": port,
                "role": role,
                "selected": port == console_port,
                "contains_forbidden_digit": port.to_string().contains(FORBIDDEN_DIGIT),
            })
        })
        .collect();
    serde_json::json!({
        "gate": "ports",
        "result": if valid { "pass" } else { "fail" },
        "configured_port": console_port,
        "registered_role": registered_role(console_port),
        "contains_forbidden_digit": console_port.to_string().contains(FORBIDDEN_DIGIT),
        "forbidden_digit": FORBIDDEN_DIGIT.to_string(),
        "checks": checks,
        "note": "Offline standard port registry only. An override is not a standard port. Identity, TLS and service health are unverified.",
    })
}

fn verify_ports(base_url: &str, as_json: bool) -> Result<(), String> {
    let (_, port) = parse_url(base_url)?;
    let report = port_report(port);
    let passed = report["result"] == "pass";
    print_value(report, as_json);
    if passed {
        Ok(())
    } else {
        Err("port gate failed".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_arguments_never_forward_or_echo_user_input() {
        for args in [
            vec!["--url", ""],
            vec!["--url", "  "],
            vec!["--generation", "--help"],
            vec!["--generation", "1", "--generation", "1"],
            vec![
                "--session-file",
                "sensitive-argument",
                "--session-file",
                "other",
            ],
            vec!["--limit", ""],
            vec!["--body-file"],
            vec!["unknown", "sensitive-argument"],
        ] {
            let reason = run(args.into_iter().map(String::from).collect()).unwrap_err();
            assert!(!reason.contains("sensitive-argument"));
        }
        let bad_url = format!("http://127.0.0.1:17{FORBIDDEN_DIGIT}21");
        assert!(verify_ports(&bad_url, true).is_err());
    }

    #[test]
    fn a_different_service_or_unknown_port_cannot_pass_as_registered_console() {
        for port in [7312, 7313, 7315, 7316, 8520, 8521, 8522, 9999] {
            let url = format!("http://127.0.0.1:{port}");
            if port != 9999 {
                assert!(preview_target(&url).is_err());
            }
            assert!(
                verify_ports(&url, true).is_err(),
                "unexpected registry pass for {port}"
            );
        }
        assert_eq!(port_report(7316)["registered_role"], "tachy-console-web");
        assert_eq!(port_report(8521)["registered_role"], "tachy-control-http");
        assert!(port_report(9999)["registered_role"].is_null());
        assert!(preview_target("http://localhost:7314").is_err());
        for url in [DEFAULT_URL, "http://localhost:7311/"] {
            verify_ports(url, true).unwrap();
        }
    }

    #[test]
    fn only_explicit_canonical_loopback_ports_can_carry_preview_requests() {
        for url in [
            "http://127.0.0.1",
            "http://localhost:+7311",
            "http://localhost:07311",
            "http://127.0.0.1:7311/base",
            "http://localhost:7311//",
            "http://example.org:7311",
            "http://localhost:0",
            "http://localhost:65536",
        ] {
            assert!(parse_url(url).is_err());
        }
        // A custom local test port remains usable. It cannot pass the standard registry gate.
        assert_eq!(preview_target("http://127.0.0.1:17625").unwrap().1, 17625);
    }

    #[test]
    fn parses_local_console_url() {
        assert_eq!(parse_url("http://127.0.0.1:7311").unwrap().1, 7311);
    }

    #[test]
    fn rejects_non_http_until_tls_client_exists() {
        assert!(parse_url("https://127.0.0.1:7311").is_err());
    }

    #[test]
    fn port_registry_has_no_digit_four() {
        assert_eq!(parse_url(DEFAULT_URL).unwrap().1, CONSOLE_PORT);
        let mut seen = std::collections::HashSet::new();
        for (port, role) in CONTROL_PORTS {
            assert!(seen.insert(port));
            assert!(!port.to_string().contains(FORBIDDEN_DIGIT));
            assert_ne!(port, 0);
            assert_eq!(registered_role(port), Some(role));
        }
    }

    #[test]
    fn redacts_nested_credentials_and_token_proofs() {
        let value = serde_json::json!({
            "token_proof": "sha256:secret",
            "nested": {"bootstrap_token": "tachy-bootstrap-secret", "safe": "value"},
            "items": [{"private_key": "key-material"}],
        });
        let redacted = redact_sensitive(value);
        assert_eq!(redacted["token_proof"], "[REDACTED]");
        assert_eq!(redacted["nested"]["bootstrap_token"], "[REDACTED]");
        assert_eq!(redacted["nested"]["safe"], "value");
        assert_eq!(redacted["items"][0]["private_key"], "[REDACTED]");
    }

    #[test]
    fn redaction_does_not_change_non_sensitive_fields() {
        let value = serde_json::json!({"tenant_id":"tenant-a", "state_written":false});
        assert_eq!(redact_sensitive(value.clone()), value);
    }

    #[test]
    fn preview_policy_command_is_read_only_in_usage() {
        assert!(usage().contains("node preview-policy"));
        assert!(usage().contains("register-preview"));
        assert!(usage().contains("heartbeat-preview"));
        assert!(usage().contains("audit list"));
    }
}
