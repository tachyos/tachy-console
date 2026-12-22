//! Explicit loopback-only preview. Never create tenants or sessions from a
//! caller's subject, tenant, headers, or supposed authentication flags.
use super::HttpRequest;
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
    time::Instant,
};
use subtle::ConstantTimeEq;
use tachy_console_api::tenancy::quality::QualityRequest;
use tachy_console_api::tenancy::{AccessError, Console, PrincipalType, Session};
use tachy_console_contracts::tenancy::{PreviewRequest, QueryRequest, SelectRequest};

// Only the server clock can advance the preview. Keep absolute expiries in
// epoch milliseconds, but charge elapsed time even after a wall-clock rollback.
// A forward correction starts a new anchor and cannot extend a grant later.
struct LocalClock {
    epoch_ms: u64,
    anchor: Instant,
}

impl LocalClock {
    fn new(epoch_ms: u64, anchor: Instant) -> Self {
        Self { epoch_ms, anchor }
    }

    fn at(&mut self, wall_ms: u64, instant: Instant) -> u64 {
        let elapsed = instant.saturating_duration_since(self.anchor).as_millis();
        let floor = self
            .epoch_ms
            .saturating_add(u64::try_from(elapsed).unwrap_or(u64::MAX));
        if wall_ms > floor {
            *self = Self::new(wall_ms, instant);
            wall_ms
        } else {
            floor
        }
    }
}

pub struct LocalPreview {
    clock: LocalClock,
    console: Console,
    session: Session,
    credential_digest: String,
    host: String,
}

pub fn unavailable() -> (String, Value) {
    (
        "403 Forbidden".into(),
        json!({"ok":false,"error":"scoped preview unavailable"}),
    )
}

fn invalid() -> (String, Value) {
    (
        "400 Bad Request".into(),
        json!({"ok":false,"error":"invalid preview request"}),
    )
}

pub fn disabled_on_invalid_configuration() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "synthetic preview requires an explicit new absolute session file and 127.0.0.1",
    )
}

impl LocalPreview {
    #[cfg(unix)]
    pub fn bootstrap(path: &Path, host: &str, now: u64) -> io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let clock = LocalClock::new(now, Instant::now());
        if !path.is_absolute() {
            return Err(disabled_on_invalid_configuration());
        }
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|_| io::Error::other("random source unavailable"))?;
        let token = super::request_digest(&random);
        let secret = token.strip_prefix("sha256:").expect("local digest");
        let mut console = Console::synthetic(now);
        console
            .install_quality_examples(now)
            .map_err(|_| io::Error::other("quality samples unavailable"))?;
        let session = console
            .session_for(PrincipalType::Human, now)
            .map_err(|_| io::Error::other("preview unavailable"))?;
        let credential = json!({"url":format!("http://{host}"),"session_token":secret});
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        writeln!(file, "{credential}")?;
        Ok(Self {
            clock,
            console,
            session,
            host: host.into(),
            credential_digest: super::request_digest(secret.as_bytes()),
        })
    }

    #[cfg(not(unix))]
    pub fn bootstrap(_: &Path, _: &str, _: u64) -> io::Result<Self> {
        Err(disabled_on_invalid_configuration())
    }

    fn authorized(&self, req: &HttpRequest, now: u64) -> bool {
        req.host == self.host
            && req
                .origin
                .as_ref()
                .is_none_or(|origin| origin == &format!("http://{}", self.host))
            && req
                .authorization
                .as_deref()
                .and_then(|v| v.strip_prefix("Bearer "))
                .is_some_and(|key| {
                    key.len() == 64
                        && bool::from(
                            super::request_digest(key.as_bytes())
                                .as_bytes()
                                .ct_eq(self.credential_digest.as_bytes()),
                        )
                })
            && self.console.scopes(&self.session, now).is_ok()
    }

    pub fn handle(&mut self, req: &HttpRequest, wall_ms: u64) -> (String, Value) {
        let now = self.clock.at(wall_ms, Instant::now());
        if !self.authorized(req, now) {
            return unavailable();
        }
        if req.method == "POST" && !req.is_json {
            return invalid();
        }
        let result = match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v1/scoped/session") if req.body.is_empty() => {
                let Ok(scopes) = self.console.scopes(&self.session, now) else {
                    return unavailable();
                };
                let choices:Vec<_>=scopes.iter().map(|scope|json!({
                    "scope":scope,"scope_digest":scope.digest().expect("server-owned valid scope"),
                })).collect();
                Ok(
                    json!({"subject":self.session.subject(),"scopes":choices,"active":self.session.active()}),
                )
            }
            ("POST", "/v1/scoped/select") => {
                let Ok(choice) = tachy_console_contracts::json_object::<SelectRequest>(&req.body)
                else {
                    return invalid();
                };
                self.console
                    .select(
                        &mut self.session,
                        choice.generation,
                        &choice.scope_digest,
                        now,
                    )
                    .map(|_| json!({"active":self.session.active()}))
            }
            ("POST", "/v1/scoped/quality") => {
                let Ok(input) = tachy_console_contracts::json_object::<QualityRequest>(&req.body)
                else {
                    return invalid();
                };
                self.console
                    .quality_overview(&self.session, input.generation, now)
                    .map(|rows| json!({"source":"loom-quality-ledger-synthetic","rows":rows}))
            }
            ("POST", "/v1/scoped/query") => {
                let Ok(input) = tachy_console_contracts::json_object::<QueryRequest>(&req.body)
                else {
                    return invalid();
                };
                self.console
                    .query(
                        &mut self.session,
                        input.generation,
                        input.query,
                        input.limit,
                        input.cursor.as_deref(),
                        now,
                    )
                    .map(|page| json!({"page":page}))
            }
            ("POST", "/v1/scoped/plan/preview") => {
                let Ok(request) = tachy_console_contracts::json_object::<PreviewRequest>(&req.body)
                else {
                    return invalid();
                };
                self.console
                    .preview(&self.session, request.generation, &request.draft, now)
                    .map(|plan| json!({"plan":plan}))
            }
            _ => return unavailable(),
        };
        match result {
            Ok(mut value) => {
                value["ok"] = json!(true);
                value["mode"] = json!("synthetic-preview");
                value["authority"] = json!("reference-only");
                value["resource_lease"] = json!(false);
                value["execution_allowed"] = json!(false);
                value["generation"] = json!(self.session.generation());
                value["session_expires_at_ms"] = json!(self.session.expires_at_ms());
                ("200 OK".into(), value)
            }
            Err(AccessError::Denied) => unavailable(),
            Err(AccessError::Invalid) => invalid(),
            Err(AccessError::Conflict) => (
                "409 Conflict".into(),
                json!({"ok":false,"error":"preview intent conflict"}),
            ),
            Err(AccessError::Capacity) => (
                "429 Too Many Requests".into(),
                json!({"ok":false,"error":"preview capacity reached"}),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn scoped_deadlines_use_elapsed_time_even_if_wall_time_rolls_back() {
        let start = Instant::now();
        let mut clock = LocalClock::new(1000, start);
        assert_eq!(clock.at(1000, start), 1000);
        assert_eq!(clock.at(990, start + Duration::from_millis(10)), 1010);
        // A forward correction cannot later be spent again. Sub-millisecond
        // samples must not round away the remaining lifetime on every request.
        assert_eq!(clock.at(2000, start + Duration::from_millis(12)), 2000);
        for us in [12_200, 12_600, 12_900] {
            assert_eq!(clock.at(1000, start + Duration::from_micros(us)), 2000);
        }
        assert_eq!(clock.at(1000, start + Duration::from_millis(13)), 2001);
        assert_eq!(
            clock.at(1000, start + Duration::from_millis(60_012)),
            62_000
        );
        let mut near_end = LocalClock::new(u64::MAX - 1, start);
        assert_eq!(
            near_end.at(1000, start + Duration::from_millis(2)),
            u64::MAX
        );
    }
}
