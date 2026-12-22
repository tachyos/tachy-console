//! Explicit, local synthetic session. Never put the bearer in argv, a URL,
//! output, errors or environment variables.
use super::{parse_url, print_value, request_json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Read,
    time::{SystemTime, UNIX_EPOCH},
};
use tachy_console_contracts::{PlanDraft, tenancy::Scope};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credential {
    url: String,
    session_token: String,
}

fn load(path: &str) -> Result<Credential, String> {
    let invalid = "invalid synthetic preview session file";
    let file = std::fs::File::open(path).map_err(|_| invalid)?;
    let meta = file.metadata().map_err(|_| invalid)?;
    if !meta.is_file() || meta.len() > 512 {
        return Err(invalid.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(invalid.into());
        }
    }
    let mut bytes = Vec::new();
    file.take(513)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    let c: Credential = tachy_console_contracts::json_object(&bytes).map_err(|_| invalid)?;
    let (host, port) = parse_url(&c.url)?;
    if host != "127.0.0.1"
        || c.url != format!("http://127.0.0.1:{port}")
        || c.session_token.len() != 64
        || !c
            .session_token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid.into());
    }
    Ok(c)
}

#[derive(Default)]
pub struct Options {
    pub file: Option<String>,
    pub generation: Option<u64>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

impl Options {
    pub fn run(
        &self,
        url: Option<&str>,
        command: &[String],
        body: Option<&str>,
        as_json: bool,
    ) -> Result<(), String> {
        let credential = load(
            self.file
                .as_deref()
                .ok_or("scoped command requires --session-file")?,
        )?;
        if url.is_some_and(|u| u != credential.url) {
            return Err("URL does not match synthetic session".into());
        }
        let args = command.iter().map(String::as_str).collect::<Vec<_>>();
        let paging = self.limit.is_some() || self.cursor.is_some();
        let generation = || {
            self.generation
                .ok_or("--generation is required, see tenant list")
        };
        let (path, payload) = match args.as_slice() {
            ["tenant", "list"] if !paging && self.generation.is_none() && body.is_none() => {
                (SESSION, None)
            }
            ["tenant", "select", key] if !paging && body.is_none() => (
                SELECT,
                Some(json!({"generation":generation()?,"scope_digest":key})),
            ),
            ["quality", "list"] if !paging && body.is_none() => {
                (QUALITY, Some(json!({"generation":generation()?})))
            }
            ["plan", "preview"] if !paging => {
                let path = body.ok_or("plan preview requires --body-file")?;
                let bytes = super::read_body(path)?;
                // Decode directly to the closed type to reject repeated fields.
                let draft: PlanDraft = tachy_console_contracts::json_object(&bytes)
                    .map_err(|_| "invalid plan draft")?;
                (
                    PREVIEW,
                    Some(json!({"generation":generation()?,"draft":draft})),
                )
            }
            [kind, "list"] if body.is_none() => {
                let query = match *kind {
                    "cluster" => "overview",
                    "node" => "nodes",
                    "provider" => "providers",
                    "route" => "routes",
                    "completion" => "completions",
                    "audit" => "audit",
                    _ => return Err("unknown scoped query".into()),
                };
                (
                    QUERY,
                    Some(
                        json!({"generation":generation()?,"query":query,"limit":self.limit.unwrap_or(32),"cursor":self.cursor}),
                    ),
                )
            }
            _ => return Err("unsupported scoped command or options".into()),
        };
        let result = exchange(
            path,
            payload.as_ref(),
            |path, body| request_json(&credential.url, path, body, Some(&credential.session_token)),
            || {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .and_then(|d| u64::try_from(d.as_millis()).ok())
                    .ok_or(INVALID)
            },
        )?;
        print_value(result, as_json);
        Ok(())
    }
}

const SESSION: &str = "/v1/scoped/session";
const SELECT: &str = "/v1/scoped/select";
const QUALITY: &str = "/v1/scoped/quality";
const PREVIEW: &str = "/v1/scoped/plan/preview";
const QUERY: &str = "/v1/scoped/query";
const INVALID: &str = "unexpected or stale preview response";

// Read back the same session once after the operation. Do not print a result
// if another client switched projects in the meantime. Never retry the POST.
fn exchange(
    path: &str,
    input: Option<&Value>,
    mut request: impl FnMut(&str, Option<&[u8]>) -> Result<Value, String>,
    now: impl FnOnce() -> Result<u64, &'static str>,
) -> Result<Value, String> {
    let body = input.map(Value::to_string);
    let result = request(path, body.as_deref().map(str::as_bytes))?;
    if path == SESSION {
        session(&result, now()?)?;
        return Ok(result);
    }
    let current = request(SESSION, None)?;
    checked_response(path, input.ok_or(INVALID)?, result, &current, now()?)
}

fn fields(v: &Value, expected: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == expected.len() && expected.iter().all(|k| o.contains_key(*k)))
}
fn digest(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn identifier(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        (1..=256).contains(&s.len()) && !s.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}
fn envelope(v: &Value, extra: &[&str], now: u64) -> bool {
    let keys = [
        "ok",
        "mode",
        "authority",
        "resource_lease",
        "execution_allowed",
        "generation",
        "session_expires_at_ms",
    ];
    v.as_object().is_some_and(|o| {
        o.len() == keys.len() + extra.len() && extra.iter().all(|k| o.contains_key(*k))
    }) && v["ok"] == true
        && v["mode"] == "synthetic-preview"
        && v["authority"] == "reference-only"
        && v["resource_lease"] == false
        && v["execution_allowed"] == false
        && v["generation"].is_u64()
        && v["session_expires_at_ms"]
            .as_u64()
            .is_some_and(|end| now < end)
}

// A newly issued operator session has no active scope until explicit selection.
fn session(s: &Value, now: u64) -> Result<Option<&Value>, String> {
    if !envelope(s, &["active", "subject", "scopes"], now) || s["subject"] != "human:operator" {
        return Err(INVALID.into());
    }
    let scopes = s["scopes"]
        .as_array()
        .filter(|rows| (1..=32).contains(&rows.len()))
        .ok_or(INVALID)?;
    let mut active = None;
    for (i, row) in scopes.iter().enumerate() {
        let scope = serde_json::from_value::<Scope>(row["scope"].clone()).map_err(|_| INVALID)?;
        if !fields(row, &["scope", "scope_digest"])
            || !row["scope"].is_object()
            || row["scope_digest"] != scope.digest().map_err(|_| INVALID)?
            || scopes[..i]
                .iter()
                .any(|other| other["scope_digest"] == row["scope_digest"])
        {
            return Err(INVALID.into());
        }
        if row["scope"] == s["active"] {
            active = Some(row);
        }
    }
    if active.is_none() != s["active"].is_null() || active.is_none() != (s["generation"] == 0) {
        return Err(INVALID.into());
    }
    Ok(active)
}

fn checked_response(
    path: &str,
    input: &Value,
    mut result: Value,
    current: &Value,
    now: u64,
) -> Result<Value, String> {
    let active = session(current, now)?.ok_or(INVALID)?;
    let scope = &active["scope"];
    let generation = input["generation"]
        .as_u64()
        .and_then(|g| g.checked_add(u64::from(path == SELECT)))
        .ok_or(INVALID)?;
    let end = current["session_expires_at_ms"].as_u64().ok_or(INVALID)?;
    if result["generation"] != generation
        || current["generation"] != generation
        || result["session_expires_at_ms"] != end
    {
        return Err(INVALID.into());
    }
    let valid = match path {
        SELECT => {
            envelope(&result, &["active"], now)
                && result["active"] == *scope
                && input["scope_digest"] == active["scope_digest"]
        }
        QUERY => {
            envelope(&result, &["page"], now) && valid_page(&result["page"], scope, input, now)
        }
        QUALITY => {
            envelope(&result, &["source", "rows"], now)
                && result["source"] == "loom-quality-ledger-synthetic"
                && valid_quality(&mut result["rows"], scope, generation, end, now)
        }
        PREVIEW => {
            let p = &result["plan"];
            let d = &input["draft"];
            envelope(&result, &["plan"], now)
                && fields(
                    p,
                    &[
                        "scope",
                        "scope_digest",
                        "plan_revision",
                        "authorization_digest",
                        "intent_digest",
                        "plan_id",
                        "expires_at_ms",
                        "inference_plan_ref",
                        "backend_variant_ref",
                    ],
                )
                && p["scope"] == *scope
                && p["scope_digest"] == active["scope_digest"]
                && d["tenant_id"] == scope["tenant_id"]
                && d["policy_revision"] == scope["policy_revision"]
                && d["author"] == current["subject"]
                && ["intent_digest", "authorization_digest", "plan_revision"]
                    .iter()
                    .all(|k| digest(&p[*k]))
                && p["plan_id"]
                    == format!("preview:v1:{}", p["intent_digest"].as_str().ok_or(INVALID)?)
                && p["expires_at_ms"].as_u64().is_some_and(|e| {
                    e > now && e == end.min(d["expires_at_ms"].as_u64().unwrap_or(0))
                })
                && p["inference_plan_ref"].is_null()
                && p["backend_variant_ref"].is_null()
        }
        _ => false,
    };
    valid.then_some(result).ok_or_else(|| INVALID.into())
}

fn valid_page(page: &Value, scope: &Value, input: &Value, now: u64) -> bool {
    let (Some(rows), Some(total), Some(limit)) = (
        page["rows"].as_array(),
        page["total"].as_u64(),
        input["limit"].as_u64(),
    ) else {
        return false;
    };
    let n = rows.len() as u64;
    let next = &page["next_cursor"];
    let cursor = &input["cursor"];
    fields(
        page,
        &[
            "scope",
            "query",
            "rows",
            "total",
            "generation",
            "next_cursor",
            "observed_at_ms",
        ],
    ) && page["generation"] == input["generation"]
        && page["query"] == input["query"]
        && page["scope"] == *scope
        && page["observed_at_ms"]
            .as_u64()
            .is_some_and(|t| t > 0 && t <= now)
        && (1..=32).contains(&limit)
        && (1..=32).contains(&total)
        && (1..=limit.min(total)).contains(&n)
        && if cursor.is_null() {
            n == limit.min(total) && next.is_null() == (n == total)
        } else {
            digest(cursor)
                && total >= limit + n
                && cursor != next
                && if next.is_null() {
                    (total - n).is_multiple_of(limit)
                } else {
                    total > limit + n
                }
        }
        && (next.is_null() || (n == limit && digest(next)))
        && rows.iter().all(|r| {
            fields(r, &["scope", "status", "object_id", "cell"])
                && r["scope"] == *scope
                && ["status", "object_id", "cell"]
                    .iter()
                    .all(|k| identifier(&r[*k]))
        })
}

// A late receipt and each non-published outcome consume one attempt. At
// most one publication may remain. Migration can hide its verdict.
fn valid_attempts(row: &Value, status: &str) -> bool {
    let other = [
        "late_attempts",
        "data_only",
        "failed",
        "canceled",
        "rejected",
        "uncertain",
    ];
    let publications = row["attempts"].as_u64().and_then(|n| {
        other
            .iter()
            .try_fold(n, |left, k| left.checked_sub(row[*k].as_u64()?))
    });
    match status {
        "unqualified" => matches!(publications, Some(0 | 1)),
        "pending" => publications == Some(1) && row["quality_revision"] == 0,
        _ => publications == Some(1) && row["quality_revision"] != 0,
    }
}

fn valid_quality(value: &mut Value, scope: &Value, generation: u64, end: u64, now: u64) -> bool {
    let Some(rows) = value.as_array_mut().filter(|rs| rs.len() == 2) else {
        return false;
    };
    let Some(at) = rows[0]["observed_at_ms"]
        .as_u64()
        .filter(|t| *t > 0 && *t <= now)
    else {
        return false;
    };
    let counters = [
        "run_epoch",
        "quality_revision",
        "attempts",
        "late_attempts",
        "data_only",
        "failed",
        "canceled",
        "rejected",
        "uncertain",
        "pending",
        "qualified_output_units",
        "qualified_tasks",
    ];
    let usage = [
        "gpu_millis",
        "cpu_millis",
        "hbm_bytes",
        "dram_bytes",
        "network_bytes",
        "nvme_bytes",
    ];
    for (row, factory) in rows.iter_mut().zip(["token", "agent"]) {
        let Some(status) = row["status"].as_str() else {
            return false;
        };
        let qualified = status == "qualified";
        let token = factory == "token";
        if row
            .as_object()
            .is_none_or(|o| o.len() != counters.len() + 9)
            || row["scope"] != *scope
            || row["generation"] != generation
            || row["factory"] != factory
            || row["execution_allowed"] != false
            || row["observed_at_ms"] != at
            || !row["valid_until_ms"]
                .as_u64()
                .is_some_and(|t| now < t && t <= end)
            || !matches!(
                status,
                "pending"
                    | "qualified"
                    | "withdrawn"
                    | "awaiting_completion"
                    | "unqualified"
                    | "failed"
                    | "disabled"
                    | "out_of_bounds"
            )
            || counters.iter().any(|k| !row[*k].is_u64())
            || row["attempts"] == 0
            || row["pending"] != u64::from(status == "pending")
            || !valid_attempts(row, status)
            || (token && status == "awaiting_completion")
            || row["qualified_tasks"] != u64::from(qualified && !token)
            || ((!qualified || !token) && row["qualified_output_units"] != 0)
            || row["resource_usage_partial"] != (row["late_attempts"] != 0)
            || !fields(&row["resource_usage"], &usage)
            || usage.iter().any(|k| !row["resource_usage"][*k].is_u64())
        {
            return false;
        }
        // The late receipt measures GPU time only. Missing totals stay unknown.
        if row["resource_usage_partial"] == true {
            for k in &usage[1..] {
                row["resource_usage"][*k] = Value::Null;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests;
