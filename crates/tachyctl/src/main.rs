#![forbid(unsafe_code)]

//! Read-only cluster CLI for Tachy Console.
//!
//! This binary intentionally has no node shell, Docker/Podman, GPU, Provider,
//! or data-plane access. It talks to the Console Query API and performs local
//! preflight checks. Command writes will only be added after identity,
//! tenant-scope, durable idempotency, approval, Completion, and rollback gates
//! are implemented by the Console service.

use serde_json::Value;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::time::Duration;

const DEFAULT_URL: &str = "http://127.0.0.1:7311";
const CONTROL_PORTS: [u16; 8] = [7311, 7312, 7313, 7315, 7316, 8520, 8521, 8522];
const FORBIDDEN_DIGIT: char = '4';

fn usage() -> &'static str {
    "tachyctl (read-only preview)\n\nUSAGE:\n  tachyctl [--url URL] [--json] cluster list\n  tachyctl [--url URL] [--json] node list\n  tachyctl [--url URL] [--json] provider list\n  tachyctl [--url URL] [--json] route list\n  tachyctl [--url URL] [--json] completion list\n  tachyctl [--url URL] [--json] --body-file FILE node register-preview\n  tachyctl [--url URL] [--json] --body-file FILE node heartbeat-preview\n  tachyctl [--url URL] [--json] node preview-policy\n  tachyctl [--url URL] [--json] audit list\n  tachyctl [--url URL] [--json] health\n  tachyctl [--url URL] [--json] verify ports\n  tachyctl [--url URL] [--json] verify preflight\n\nEnvironment:\n  TACHY_CONSOLE_URL   default http://127.0.0.1:7311\n\nWrite commands are intentionally unavailable until the Console production\nidentity, tenant, idempotency, approval, Completion, and rollback gates pass."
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
    if args.is_empty() || args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", usage());
        return Ok(());
    }
    let mut url = env::var("TACHY_CONSOLE_URL").unwrap_or_else(|_| DEFAULT_URL.to_owned());
    let mut json = false;
    let mut body_file = None;
    let mut positionals = Vec::new();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--url" => url = iter.next().ok_or("--url requires a value")?,
            "--json" => json = true,
            "--body-file" => body_file = Some(iter.next().ok_or("--body-file requires a value")?),
            value if value.starts_with('-') => return Err(format!("unknown option {value}")),
            value => positionals.push(value.to_owned()),
        }
    }
    if positionals.is_empty() {
        return Err(usage().to_owned());
    }
    let command = positionals.join(" ");
    match command.as_str() {
        "cluster list" => print_value(get_json(&url, "/v1/cluster")?, json),
        "node list" => {
            let cluster = get_json(&url, "/v1/cluster")?;
            let nodes = cluster
                .get("nodes")
                .cloned()
                .unwrap_or_else(|| Value::Array(vec![]));
            print_value(
                serde_json::json!({"nodes": nodes, "source": "/v1/cluster"}),
                json,
            );
        }
        "health" => print_value(get_json(&url, "/healthz")?, json),
        "provider list" => print_value(get_json(&url, "/v1/providers")?, json),
        "route list" => print_value(get_json(&url, "/v1/routing/decisions")?, json),
        "completion list" => print_value(get_json(&url, "/v1/completions")?, json),
        "node register-preview" => {
            let path = body_file.ok_or("node register-preview requires --body-file FILE")?;
            let body = fs::read(&path).map_err(|error| format!("read {path}: {error}"))?;
            print_value(post_json(&url, "/v1/nodes/register/preview", &body)?, json);
        }
        "node heartbeat-preview" => {
            let path = body_file.ok_or("node heartbeat-preview requires --body-file FILE")?;
            let body = fs::read(&path).map_err(|error| format!("read {path}: {error}"))?;
            print_value(post_json(&url, "/v1/nodes/heartbeat/preview", &body)?, json);
        }
        "node preview-policy" => print_value(get_json(&url, "/v1/nodes/preview-policy")?, json),
        "audit list" => print_value(get_json(&url, "/v1/audit-events")?, json),
        "verify ports" => verify_ports(&url, json)?,
        "verify preflight" => {
            print_value(get_json(&url, "/v1/preflight")?, json);
            return Err("preflight is blocked. performance comparison is not allowed".to_owned());
        }
        _ => return Err(format!("unsupported command: {command}\n\n{}", usage())),
    }
    Ok(())
}

fn parse_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url.strip_prefix("http://").ok_or_else(|| {
        "only http:// is supported by the local preview; production CLI must use mTLS HTTPS"
            .to_owned()
    })?;
    let (authority, base_path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
    let (host, port) = authority
        .rsplit_once(':')
        .map_or((authority, 80), |(h, p)| (h, p.parse::<u16>().unwrap_or(0)));
    if host.is_empty() || port == 0 {
        return Err(format!("invalid Console URL: {url}"));
    }
    Ok((
        host.to_owned(),
        port,
        format!("/{}", base_path.trim_matches('/')),
    ))
}

fn get_json(base_url: &str, path: &str) -> Result<Value, String> {
    let (host, port, _) = parse_url(base_url)?;
    let mut stream = TcpStream::connect((host.as_str(), port))
        .map_err(|error| format!("Console query connection failed: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| error.to_string())?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("Console query write failed: {error}"))?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Console query read failed: {error}"))?;
    let text = String::from_utf8(bytes).map_err(|_| "Console response is not UTF-8".to_owned())?;
    let (headers, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "Console response has no HTTP header boundary".to_owned())?;
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| "Console response has invalid status".to_owned())?;
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("invalid JSON: {error}"))?;
    if !(200..300).contains(&status) {
        return Err(format!("Console returned HTTP {status}: {value}"));
    }
    Ok(value)
}

fn post_json(base_url: &str, path: &str, body: &[u8]) -> Result<Value, String> {
    let (host, port, _) = parse_url(base_url)?;
    if body.len() > 32 * 1024 {
        return Err("request body exceeds local preview limit".to_owned());
    }
    let mut stream = TcpStream::connect((host.as_str(), port))
        .map_err(|error| format!("Console command connection failed: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| error.to_string())?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .and_then(|_| stream.write_all(body))
        .map_err(|error| format!("Console command write failed: {error}"))?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Console command read failed: {error}"))?;
    let text = String::from_utf8(bytes).map_err(|_| "Console response is not UTF-8".to_owned())?;
    let (headers, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "Console response has no HTTP header boundary".to_owned())?;
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| "Console response has invalid status".to_owned())?;
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("invalid JSON: {error}"))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "Console returned HTTP {status}: {}",
            redact_sensitive(value)
        ));
    }
    Ok(redact_sensitive(value))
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
    const SENSITIVE_KEYS: [&str; 10] = [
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

fn verify_ports(base_url: &str, as_json: bool) -> Result<(), String> {
    let (_, console_port, _) = parse_url(base_url)?;
    let mut checks = Vec::new();
    for port in CONTROL_PORTS {
        let text = port.to_string();
        checks.push(serde_json::json!({
            "port": port,
            "contains_forbidden_digit": text.contains(FORBIDDEN_DIGIT),
            "role": if port == console_port { "configured-console" } else if port == 8520 { "tachy-control-grpc" } else if port == 8521 { "tachy-control-http" } else if port == 8522 { "tachy-control-join" } else { "registered-control-port" },
        }));
    }
    let failed = checks
        .iter()
        .any(|check| check["contains_forbidden_digit"] == true);
    let result = serde_json::json!({
        "gate": "ports",
        "result": if failed { "fail" } else { "pass" },
        "forbidden_digit": FORBIDDEN_DIGIT.to_string(),
        "checks": checks,
        "note": "This local gate checks the port registry only. TLS, bind address and firewall evidence still require service-level checks.",
    });
    print_value(result, as_json);
    if failed {
        Err("port gate failed".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (_, console_port, _) = parse_url("http://127.0.0.1:7311").unwrap();
        assert!(CONTROL_PORTS.iter().all(|port| {
            !port.to_string().contains(FORBIDDEN_DIGIT) && (*port == console_port || *port != 0)
        }));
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
