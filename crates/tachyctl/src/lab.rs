//! Read-only, loopback-only access to the synthetic factory. A response matches
//! a local display contract, never a production identity or resource grant.

mod package;
mod release;
mod token;

use super::web_port as port;
#[cfg(test)]
use super::{BAD_URL, CONSOLE_WEB_PORT as DEFAULT_PORT, registered_role};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fmt;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

const MAX_RESPONSE: u64 = 1_048_576;
const INVALID: &str = "invalid local factory response or scope";
const SCOPES: [&str; 5] = ["platform", "alpha", "alpha-one", "alpha-two", "beta"];
const BASE: &str = "ok scope source revision synthetic execution_allowed resource_lease";
const RUN: &str = "id tenant project kind state title submitted_ms queue_ms data_ready_ms start_ms
    blocked_ms attempt_offset_ms compute_start_ms compute_ms tool_ms duration_ms tokens device_ms reason prefix_tokens required_tokens
    complete_shards quality attempts";
const DETAILS: &str = "attempt_log candidates data_case group original_group published visible_ms";
const ATTEMPT: &str =
    "attempt group generation revision offset_ms dispatch_ms compute_ms tool_ms elapsed_ms
    device_ms cards outcome published";
const CANDIDATE: &str = "group cell generation eligible selected recommended reason
    queue_ms data_ready_ms estimate_ms";
const PHYSICAL: &str = "layout nodes groups flow observed_ms online_gpus ready_groups pending_gpus";
const EVENT: &str = "action target revision allowed code reason confirmation before_layout after_layout
    before_groups after_groups pending_gpus affected_runs affected_run_ids before_revision preview_id
    idempotency_key at_ms synthetic";

fn valid_key(key: &str) -> bool {
    key.len() <= 128
        && key
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Query<'a> {
    Snapshot(&'a str),
    Receipt(&'a str),
}

impl<'a> Query<'a> {
    fn parse(args: &'a [String]) -> Result<Self, &'static str> {
        let [op, subject] = args else {
            return Err("expected lab snapshot SCOPE or lab receipt IDEMPOTENCY_KEY");
        };
        match op.as_str() {
            "snapshot" if SCOPES.contains(&subject.as_str()) => Ok(Self::Snapshot(subject)),
            "receipt" if valid_key(subject) => Ok(Self::Receipt(subject)),
            _ => Err("unsupported lab query, scope or idempotency key"),
        }
    }

    fn path(self) -> String {
        match self {
            Self::Snapshot(scope) => format!("/api/lab/snapshot?scope={scope}"),
            Self::Receipt(key) => format!("/api/lab/receipt?scope=platform&idempotency_key={key}"),
        }
    }

    fn check(self, value: &Value) -> bool {
        let Some(revision) = value["revision"].as_u64().filter(|n| *n > 0) else {
            return false;
        };
        if value["ok"] != true
            || value["source"] != "tachy.factory.lab.v1"
            || value["synthetic"] != true
            || value["execution_allowed"] != false
            || value["resource_lease"] != false
        {
            return false;
        }
        match self {
            Self::Snapshot(scope) => value["scope"] == scope && snapshot(value, scope, revision),
            Self::Receipt(key) => {
                fields(value, &[BASE, "receipt replayed"])
                    && value["scope"] == "platform"
                    && value["replayed"] == true
                    && value["receipt"]["idempotency_key"] == key
                    && event(&value["receipt"], revision)
            }
        }
    }
}

pub fn run(url: Option<&str>, args: &[String], json: bool) -> Result<(), String> {
    if matches!(
        args.first().map(String::as_str),
        Some(
            "cost"
                | "delivery"
                | "allocation"
                | "billing"
                | "cell"
                | "gravity"
                | "window"
                | "ready"
                | "prepare"
                | "stream"
                | "batch"
        )
    ) {
        return token::run(port(url)?, args, json).map_err(String::from);
    }
    let query = Query::parse(args)?;
    let port = port(url)?;
    let value = fetch(port, &request(port, query))?;
    if !query.check(&value) {
        return Err(INVALID.into());
    }
    if json {
        super::print_value(value, true);
        return Ok(());
    }
    println!(
        "本机合成演练（只读）  范围 {}  修订 {}",
        value["scope"].as_str().unwrap_or_default(),
        value["revision"]
    );
    match query {
        Query::Snapshot(scope) => {
            if scope == "platform" {
                println!(
                    "布局 {}  在线 GPU {}  可接单组 {}  待核销 GPU {}",
                    value["layout"].as_str().ok_or(INVALID)?,
                    value["online_gpus"],
                    value["ready_groups"],
                    value["pending_gpus"]
                );
                if let Some(p) = value.get("package") {
                    println!(
                        "本机测试包  {}  已接收 {} / {} 字节  缓存{}",
                        p["status"].as_str().ok_or(INVALID)?,
                        p["received"],
                        p["total"],
                        if p["intact"] == true {
                            "与记录一致"
                        } else {
                            "异常"
                        }
                    );
                    if p["status"] == "published" && p["intact"] == true {
                        println!("演练引用  {}", p["reference"].as_str().ok_or(INVALID)?);
                    }
                }
                if let Some(r) = value.get("rollout") {
                    println!(
                        "  {} / {}  部署演练 {}  配置 {}  成员代次 {}  灰度通过 {} / {}",
                        r["cell"].as_str().ok_or(INVALID)?,
                        r["group"].as_str().ok_or(INVALID)?,
                        r["phase"].as_str().ok_or(INVALID)?,
                        r["variant"].as_str().ok_or(INVALID)?,
                        r["generation"],
                        r["canary_passed"],
                        r["canary_cases"],
                    );
                }
                for group in value["groups"].as_array().ok_or(INVALID)? {
                    if let Some(free) = group.get("free_slots") {
                        println!(
                            "  {} / {}  剩余演练份额 {free} / {}",
                            group["cell"].as_str().ok_or(INVALID)?,
                            group["id"].as_str().ok_or(INVALID)?,
                            group["slot_limit"]
                        );
                    }
                }
            }
            let runs = value["runs"].as_array().ok_or(INVALID)?;
            let mut counts = std::collections::BTreeMap::new();
            for row in runs {
                *counts
                    .entry(row["state"].as_str().ok_or(INVALID)?)
                    .or_insert(0usize) += 1;
            }
            println!("可见任务 {}", runs.len());
            for (state, total) in counts {
                println!("  {state}  {total}");
            }
        }
        Query::Receipt(key) => {
            let e = &value["receipt"];
            println!(
                "已核对回执 {key}  动作 {}  目标 {}  影响任务 {}",
                e["action"].as_str().ok_or(INVALID)?,
                e["target"].as_str().ok_or(INVALID)?,
                e["affected_runs"]
            );
        }
    }
    Ok(())
}

// Snapshot and receipt queries remain fixed GETs without a body.
fn request(port: u16, query: Query<'_>) -> String {
    format!(
        "GET {} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        query.path()
    )
}

// Local read-only requests share framing and response limits. No credentials,
// user-provided paths, proxy, redirect or DNS resolution.
fn fetch(port: u16, request: &str) -> Result<Value, &'static str> {
    let timeout = Duration::from_secs(5);
    let address = (Ipv4Addr::LOCALHOST, port).into();
    let mut stream =
        TcpStream::connect_timeout(&address, timeout).map_err(|_| "local factory unavailable")?;
    stream
        .set_read_timeout(Some(timeout))
        .and_then(|_| stream.set_write_timeout(Some(timeout)))
        .map_err(|_| "cannot set lab timeout")?;
    stream
        .write_all(request.as_bytes())
        .map_err(|_| "lab query failed")?;
    let mut bytes = Vec::new();
    stream
        .take(MAX_RESPONSE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "lab response unavailable")?;
    if request.starts_with("POST /api/lab/token/billing HTTP/1.1\r\n") {
        decode_response::<true>(&bytes)
    } else {
        response(&bytes)
    }
}

fn response(bytes: &[u8]) -> Result<Value, &'static str> {
    decode_response::<false>(bytes)
}

fn decode_response<const SIGNED: bool>(bytes: &[u8]) -> Result<Value, &'static str> {
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(INVALID);
    }
    let (headers, body) = std::str::from_utf8(bytes)
        .map_err(|_| INVALID)?
        .split_once("\r\n\r\n")
        .ok_or(INVALID)?;
    let mut lines = headers.split("\r\n");
    let status = lines.next().ok_or(INVALID)?;
    if !status.starts_with("HTTP/1.0 200 ") && !status.starts_with("HTTP/1.1 200 ") {
        return Err("lab query not confirmed by the local Console");
    }
    let (mut length, mut json) = (false, false);
    for line in lines {
        let (k, v) = line.split_once(':').ok_or(INVALID)?;
        if k.is_empty() || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(INVALID);
        }
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "content-length" if !length && v == body.len().to_string() => length = true,
            "content-type" if !json && v.split(';').next() == Some("application/json") => {
                json = true
            }
            "content-length" | "content-type" | "transfer-encoding" | "content-encoding" => {
                return Err(INVALID);
            }
            _ => {}
        }
    }
    if !(json && length) {
        return Err(INVALID);
    }
    serde_json::from_str::<Unique<SIGNED>>(body)
        .map(|v| v.0)
        .map_err(|_| INVALID)
}

// A plain Value silently keeps the last of two scope or authority fields.
// Counts are unsigned. Only a billing response may include a signed operating
// margin, verified against each revision before any display or JSON output.
struct Unique<const SIGNED: bool = false>(Value);
impl<'de, const SIGNED: bool> Deserialize<'de> for Unique<SIGNED> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Reader<const S: bool>;
        impl<'de, const S: bool> Visitor<'de> for Reader<S> {
            type Value = Unique<S>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a lab value")
            }
            fn visit_bool<E: Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E: Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E: Error>(self, v: i64) -> Result<Self::Value, E> {
                if S {
                    Ok(Unique(v.into()))
                } else {
                    Err(E::custom(INVALID))
                }
            }
            fn visit_unit<E: Error>(self) -> Result<Self::Value, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_str<E: Error>(self, v: &str) -> Result<Self::Value, E> {
                if v.chars().any(char::is_control) {
                    return Err(E::custom(INVALID));
                }
                Ok(Unique(v.into()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut items = vec![];
                while let Some(value) = seq.next_element::<Unique<S>>()? {
                    items.push(value.0);
                }
                Ok(Unique(Value::Array(items)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut obj = Map::new();
                while let Some((k, v)) = map.next_entry::<String, Unique<S>>()? {
                    if obj.insert(k, v.0).is_some() {
                        return Err(A::Error::custom(INVALID));
                    }
                }
                Ok(Unique(Value::Object(obj)))
            }
        }
        d.deserialize_any(Reader::<SIGNED>)
    }
}

fn fields(v: &Value, sets: &[&str]) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    let mut keys = sets.iter().flat_map(|s| s.split_ascii_whitespace());
    obj.len() == keys.clone().count() && keys.all(|k| obj.contains_key(k))
}

fn flat(v: &Value, keys: &str) -> bool {
    fields(v, &[keys])
        && keys
            .split_ascii_whitespace()
            .all(|k| !v[k].is_array() && !v[k].is_object())
}

fn run_id(v: &Value) -> bool {
    v.as_str()
        .and_then(|id| id.strip_prefix('R'))
        .is_some_and(|s| s.len() == 3 && s.bytes().all(|n| n.is_ascii_digit()) && s != "000")
}

fn attempt(a: &Value) -> bool {
    // Earlier projections have no member index. A history lookup remains
    // possible. Never reinterpret those bindings using today's group.
    let Some(members) = a.get("members") else {
        return flat(a, ATTEMPT);
    };
    if !fields(a, &[ATTEMPT, "members"])
        || !ATTEMPT
            .split_ascii_whitespace()
            .all(|k| !a[k].is_array() && !a[k].is_object())
    {
        return false;
    }
    let (first, len) = match (a["group"].as_str(), a["cards"].as_u64()) {
        (Some("G1"), Some(64)) => (1, 8),
        (Some("G1"), Some(32)) => (1, 4),
        (Some("G2"), Some(32)) => (5, 4),
        (Some("G3"), Some(32)) => (9, 4),
        (Some("G4"), Some(32)) => (13, 4),
        _ => return false,
    };
    members.is_null()
        || members.as_array().is_some_and(|items| {
            items.len() == len && items.iter().enumerate().all(|(i, n)| *n == first + i)
        })
}

fn row(r: &Value, scope: &str) -> bool {
    let platform = scope == "platform";
    if !fields(r, &[RUN, if platform { DETAILS } else { "" }]) || !run_id(&r["id"]) {
        return false;
    }
    let owner = match r["project"].as_str() {
        Some("alpha-one" | "alpha-two") => "alpha",
        Some("beta-one") => "beta",
        _ => return false,
    };
    if r["tenant"] != owner
        || (!platform && scope != owner && r["project"] != scope)
        || !matches!(r["kind"].as_str(), Some("token" | "agent"))
        || !matches!(
            r["state"].as_str(),
            Some(
                "running"
                    | "queued"
                    | "blocked"
                    | "recovering"
                    | "completed"
                    | "cancelled"
                    | "tool_wait"
            )
        )
        || r["attempts"].as_u64().is_none_or(|n| n == 0)
        || !RUN.split_ascii_whitespace().all(|k| {
            if k.ends_with("_ms") {
                r[k].is_null() || r[k].is_u64()
            } else if matches!(
                k,
                "tokens" | "prefix_tokens" | "required_tokens" | "complete_shards" | "attempts"
            ) {
                r[k].is_u64()
            } else {
                r[k].is_string()
            }
        })
    {
        return false;
    }
    if !platform {
        return true;
    }
    r["group"].is_string()
        && r["original_group"].is_string()
        && r["data_case"].is_string()
        && r["published"] == (r["state"] == "completed")
        && r["visible_ms"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_u64))
        && r["attempt_log"]
            .as_array()
            .is_some_and(|a| r["attempts"] == a.len() && a.iter().all(attempt))
        && r["candidates"]
            .as_array()
            .is_some_and(|a| a.iter().all(|x| flat(x, CANDIDATE)))
}

fn event(e: &Value, revision: u64) -> bool {
    fields(e, &[EVENT])
        && revision > 1
        && e["revision"] == revision
        && e["before_revision"] == revision - 1
        && e["allowed"] == true
        && e["synthetic"] == true
        && e["code"] == "allowed"
        && e["at_ms"].is_u64()
        && [
            "affected_runs",
            "before_groups",
            "after_groups",
            "pending_gpus",
        ]
        .iter()
        .all(|k| e[k].is_u64())
        && e["preview_id"]
            .as_str()
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        && e["idempotency_key"].as_str().is_some_and(valid_key)
        && e["affected_run_ids"]
            .as_array()
            .is_some_and(|ids| e["affected_runs"] == ids.len() && ids.iter().all(run_id))
        && e.as_object().is_some_and(|o| {
            o.iter()
                .all(|(k, v)| k == "affected_run_ids" || !(v.is_array() || v.is_object()))
        })
        && match e["action"].as_str() {
            Some("fail" | "drain" | "recover") => e["target"]
                .as_str()
                .and_then(|s| s.strip_prefix('N'))
                .is_some_and(|s| {
                    s.parse::<u8>()
                        .is_ok_and(|n| (1..=16).contains(&n) && n.to_string() == s)
                }),
            Some("cancel" | "start" | "retry" | "finish") => run_id(&e["target"]),
            Some("layout") => matches!(
                e["target"].as_str(),
                Some("dual4" | "single8" | "split4" | "fleet16")
            ),
            Some("rollback") => e["target"] == "previous",
            Some("reset") => e["target"] == "dual4",
            Some("submit") => matches!(e["target"].as_str(), Some("token" | "agent")),
            _ => release::receipt(e) || package::receipt(e),
        }
}

fn group(g: &Value) -> bool {
    // Earlier v1 gateways did not report slots. Accept a complete pair or
    // neither field, never an incomplete or contradictory capacity report.
    let slots = match (g.get("slot_limit"), g.get("free_slots")) {
        (None, None) => "",
        (Some(limit), Some(free)) => {
            let (Some(limit), Some(free)) = (limit.as_u64(), free.as_u64()) else {
                return false;
            };
            if free > limit || (free > 0 && g["ready"] != true) {
                return false;
            }
            "slot_limit free_slots"
        }
        _ => return false,
    };
    fields(
        g,
        &[
            "id cell members ready ready_members generation state pending_gpus",
            slots,
        ],
    ) && g["cell"].is_string()
        && g["id"].is_string()
        && g["members"]
            .as_array()
            .is_some_and(|m| m.iter().all(Value::is_u64))
        && g.as_object().is_some_and(|o| {
            o.iter()
                .all(|(k, v)| k == "members" || !(v.is_array() || v.is_object()))
        })
}

fn snapshot(v: &Value, scope: &str, revision: u64) -> bool {
    let platform = scope == "platform";
    let (Some(runs), Some(events)) = (v["runs"].as_array(), v["events"].as_array()) else {
        return false;
    };
    let mut ids = BTreeSet::new();
    if !fields(
        v,
        &[
            BASE,
            "projected_at_ms runs events",
            if platform { PHYSICAL } else { "" },
            if platform && v.get("package").is_some() {
                "package"
            } else {
                ""
            },
            if platform && v.get("rollout").is_some() {
                "rollout"
            } else {
                ""
            },
        ],
    ) || !v["projected_at_ms"].is_u64()
        || !runs
            .iter()
            .all(|r| row(r, scope) && r["id"].as_str().is_some_and(|id| ids.insert(id)))
    {
        return false;
    }
    if !platform {
        return events.is_empty();
    }
    let expected = match v["layout"].as_str() {
        Some("dual4" | "single8" | "split4") => 8,
        Some("fleet16") => 16,
        _ => return false,
    };
    package::valid(v, revision)
        && (v.get("rollout").is_none() || release::valid(v, revision))
        && events.len() as u64 == (revision - 1).min(50)
        && events
            .iter()
            .enumerate()
            .all(|(i, e)| event(e, revision - i as u64))
        && v["nodes"].as_array().is_some_and(|a| {
            a.len() == expected && a.iter().all(|n| flat(n, "node state generation"))
        })
        && v["groups"]
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(group))
        && flat(
            &v["flow"],
            "required_targets page_bytes block_tokens shared_uplinks",
        )
        && ["online_gpus", "pending_gpus", "ready_groups", "observed_ms"]
            .iter()
            .all(|k| v[k].is_u64())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod release_tests;
