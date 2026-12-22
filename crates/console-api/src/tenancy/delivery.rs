//! CT-T09. Bounded, in-process delivery of one frozen synthetic snapshot.
//! A subscription reads its finite sequence of observations in order. It has
//! no push path, transport, download URL or client-supplied event ingestion.
//! The embedding control plane supplies the current clock on every operation.
use super::{AccessError, Action, Console, MAX_ROWS, Query, Scope, Session};
use serde::Serialize;
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Weak, atomic::AtomicU64},
};
use tachy_contract_ref::{canonical_digest, is_sha256, valid_identifier};

const LEASE_MS: u64 = 10_000;
const MAX_LIFETIME_MS: u64 = 30_000;
const MAX_OPEN: usize = 4;
const MAX_KEYS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryKind {
    Export,
    Subscription,
}

#[derive(Clone, Copy)]
pub struct DeliveryRequest<'a> {
    pub kind: DeliveryKind,
    pub generation: u64,
    pub query: Query,
    pub limit: usize,
    pub idempotency_key: &'a str,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeliveryLease {
    pub cursor: String,
    pub expires_at_ms: u64,
}
impl fmt::Debug for DeliveryLease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeliveryLease")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct DeliveryRow {
    pub ordinal: u64,
    pub status: &'static str,
}

#[derive(PartialEq, Eq, Serialize)]
pub struct DeliveryPage {
    pub scope: Scope,
    pub generation: u64,
    pub kind: DeliveryKind,
    pub query: Query,
    pub rows: Vec<DeliveryRow>,
    pub observed_at_ms: u64,
    pub expires_at_ms: u64,
    // A local continuation belongs to the caller, never to the report.
    #[serde(skip_serializing)]
    pub next_cursor: Option<String>,
    pub execution_allowed: bool,
}
impl fmt::Debug for DeliveryPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeliveryPage")
            .field("kind", &self.kind)
            .field("query", &self.query)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

struct Snapshot {
    digest: String,
    statuses: Vec<&'static str>,
    observed_at_ms: u64,
}

impl super::SyntheticViews {
    fn snapshot(&self, scope: &Scope, query: Query, now: u64) -> Result<Snapshot, AccessError> {
        let expected = match query {
            Query::Providers => "unobserved",
            Query::Completions => "unverified",
            Query::Audit => "synthetic",
            _ => return Err(AccessError::Denied),
        };
        let (source, total) = self.page(scope, query, 0, MAX_ROWS)?;
        if total == 0 || total != source.len() || self.observed_at_ms > now {
            return Err(AccessError::Denied);
        }
        let digest = scope.digest().map_err(|_| AccessError::Denied)?;
        let revision = self.observed_at_ms.to_be_bytes();
        let mut fields = vec![digest.as_bytes(), &revision];
        let mut statuses = Vec::with_capacity(total);
        for row in source {
            if &row.scope != scope
                || row.status != expected
                || !valid_identifier(row.object_id)
                || !valid_identifier(row.cell)
            {
                return Err(AccessError::Denied);
            }
            fields.extend([
                row.object_id.as_bytes(),
                row.cell.as_bytes(),
                row.status.as_bytes(),
            ]);
            statuses.push(row.status);
        }
        Ok(Snapshot {
            digest: canonical_digest("console/delivery-source/v1", &fields)
                .map_err(|_| AccessError::Denied)?,
            statuses,
            observed_at_ms: self.observed_at_ms,
        })
    }
}

struct Grant {
    digest: String,
    expires_at_ms: u64,
    scope: Scope,
}
struct Replay {
    cursor: String,
    offset: usize,
}
struct Job {
    view: Weak<AtomicU64>,
    generation: u64,
    kind: DeliveryKind,
    query: Query,
    limit: usize,
    grant: String,
    source: String,
    deadline: u64,
    lease: DeliveryLease,
    offset: usize,
    replay: Option<Replay>,
    renewed_from: Option<DeliveryLease>,
    reclaimed: bool,
}
impl Job {
    fn verify(
        &self,
        s: &Session,
        r: DeliveryRequest<'_>,
        grant: &Grant,
        source: &Snapshot,
        now: u64,
    ) -> Result<(), AccessError> {
        if self.reclaimed
            || !Weak::ptr_eq(&self.view, &Arc::downgrade(&s.view))
            || self.generation != r.generation
            || self.kind != r.kind
            || self.query != r.query
            || self.limit != r.limit
            || self.grant != grant.digest
            || self.source != source.digest
            || self.deadline > grant.expires_at_ms
            || self.lease.expires_at_ms > self.deadline
            || now >= self.lease.expires_at_ms
        {
            return Err(AccessError::Denied);
        }
        Ok(())
    }
    fn pending(&self) -> bool {
        !self.lease.cursor.is_empty()
    }
}

// Stored only in this bounded, short-lived synthetic directory. Completed
// and expired keys remain reserved, preventing resurrection by an old retry.
// No cross-partition counts or object identifiers are kept for delivery.
type Partition = HashMap<String, Job>;
#[derive(Default)]
pub(super) struct Book {
    by_owner: HashMap<(Scope, &'static str), Partition>,
}

fn cursor() -> Result<String, AccessError> {
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(|_| AccessError::Capacity)?;
    canonical_digest("console/delivery-cursor/v1", &[&nonce]).map_err(|_| AccessError::Denied)
}

impl Console {
    fn delivery_grant(
        &mut self,
        s: &Session,
        r: DeliveryRequest<'_>,
        now: u64,
    ) -> Result<(Grant, Snapshot), AccessError> {
        let scope = self.active_scope(s, r.generation, now)?;
        let action = match r.kind {
            DeliveryKind::Export => Action::Export(r.query),
            DeliveryKind::Subscription => Action::Subscribe(r.query),
        };
        let grant = self.directory.authorize(&s.subject, scope, action, now)?;
        let read = self
            .directory
            .authorize(&s.subject, scope, Action::Read(r.query), now)?;
        if !valid_identifier(r.idempotency_key) || !(1..=MAX_ROWS).contains(&r.limit) {
            return Err(AccessError::Invalid);
        }
        let digest = canonical_digest(
            "console/delivery-authorization/v1",
            &[
                grant.authorization_digest.as_bytes(),
                read.authorization_digest.as_bytes(),
            ],
        )
        .map_err(|_| AccessError::Denied)?;
        let source = self.views.snapshot(scope, r.query, now)?;
        Ok((
            Grant {
                scope: scope.clone(),
                digest,
                expires_at_ms: grant.expires_at_ms.min(read.expires_at_ms),
            },
            source,
        ))
    }

    /// Opens one cursor per authorized intent. Retrying the initial open
    /// cannot reset the view, page offset, expiry or any consumed allowance.
    pub fn open_delivery(
        &mut self,
        s: &Session,
        r: DeliveryRequest<'_>,
        now: u64,
    ) -> Result<DeliveryLease, AccessError> {
        let (grant, source) = self.delivery_grant(s, r, now)?;
        let partition = self
            .deliveries
            .by_owner
            .entry((grant.scope.clone(), s.subject.id()))
            .or_default();
        if let Some(job) = partition.get(r.idempotency_key) {
            job.verify(s, r, &grant, &source, now)?;
            if job.offset != 0 || job.renewed_from.is_some() {
                return Err(AccessError::Denied);
            }
            return Ok(job.lease.clone());
        }
        // Bounded scan inside this scope and principal only. Independent
        // operation quotas prevent full exports from starving subscriptions.
        let mut opened = 0;
        let mut keys = 0;
        for job in partition.values().filter(|j| j.kind == r.kind) {
            keys += 1;
            if !job.reclaimed
                && job.pending()
                && now < job.lease.expires_at_ms
                && job.view.strong_count() > 0
            {
                opened += 1;
            }
        }
        if opened >= MAX_OPEN || keys >= MAX_KEYS {
            return Err(AccessError::Capacity);
        }
        let deadline = now.saturating_add(MAX_LIFETIME_MS).min(grant.expires_at_ms);
        let lease = DeliveryLease {
            cursor: cursor()?,
            expires_at_ms: now.saturating_add(LEASE_MS).min(deadline),
        };
        // Another live session of this principal may have reclaimed a slot.
        // Never restore the old lease under an earlier clock, or evict its key.
        // Mark only on successful admission, after all fallible checks.
        for job in partition.values_mut().filter(|j| j.kind == r.kind) {
            if now >= job.lease.expires_at_ms {
                job.reclaimed = true;
            }
        }
        partition.insert(
            r.idempotency_key.into(),
            Job {
                view: Arc::downgrade(&s.view),
                generation: r.generation,
                query: r.query,
                kind: r.kind,
                limit: r.limit,
                grant: grant.digest,
                source: source.digest,
                deadline,
                lease: lease.clone(),
                offset: 0,
                replay: None,
                renewed_from: None,
                reclaimed: false,
            },
        );
        Ok(lease)
    }

    fn active_job(
        &mut self,
        s: &Session,
        r: DeliveryRequest<'_>,
        token: &str,
        now: u64,
    ) -> Result<(&mut Job, Snapshot), AccessError> {
        let (grant, source) = self.delivery_grant(s, r, now)?;
        if !is_sha256(token) {
            return Err(AccessError::Denied);
        }
        let job = self
            .deliveries
            .by_owner
            .get_mut(&(grant.scope.clone(), s.subject.id()))
            .and_then(|partition| partition.get_mut(r.idempotency_key))
            .ok_or(AccessError::Denied)?;
        job.verify(s, r, &grant, &source, now)?;
        Ok((job, source))
    }

    /// Return a single redacted batch, or replay that exact batch
    /// while it is the latest observed batch and the original grant is valid.
    pub fn deliver(
        &mut self,
        s: &Session,
        r: DeliveryRequest<'_>,
        token: &str,
        now: u64,
    ) -> Result<DeliveryPage, AccessError> {
        let (job, snapshot) = self.active_job(s, r, token, now)?;
        let scope = s.current(r.generation)?.clone();
        let offset = if job.lease.cursor == token {
            let offset = job.offset;
            let end = (offset + job.limit).min(snapshot.statuses.len());
            if end <= offset {
                return Err(AccessError::Denied);
            }
            let next = if end < snapshot.statuses.len() {
                cursor()?
            } else {
                String::new()
            };
            job.replay = Some(Replay {
                cursor: std::mem::replace(&mut job.lease.cursor, next),
                offset,
            });
            job.offset = end;
            job.renewed_from = None;
            offset
        } else {
            job.replay
                .as_ref()
                .filter(|old| old.cursor == token)
                .ok_or(AccessError::Denied)?
                .offset
        };
        let rows = snapshot.statuses[offset..job.offset]
            .iter()
            .enumerate()
            .map(|(i, &status)| DeliveryRow {
                ordinal: (offset + i + 1) as u64,
                status,
            })
            .collect();
        Ok(DeliveryPage {
            scope,
            generation: r.generation,
            kind: r.kind,
            query: r.query,
            rows,
            observed_at_ms: snapshot.observed_at_ms,
            expires_at_ms: job.lease.expires_at_ms,
            next_cursor: job.pending().then(|| job.lease.cursor.clone()),
            execution_allowed: false,
        })
    }

    /// Only an unconsumed subscription position can renew. Dropped renewal
    /// responses can be recovered under the still-live previous cursor.
    pub fn renew_delivery(
        &mut self,
        s: &Session,
        r: DeliveryRequest<'_>,
        token: &str,
        now: u64,
    ) -> Result<DeliveryLease, AccessError> {
        let (job, _) = self.active_job(s, r, token, now)?;
        if job.kind != DeliveryKind::Subscription || !job.pending() {
            return Err(AccessError::Denied);
        }
        if job
            .renewed_from
            .as_ref()
            .is_some_and(|old| old.cursor == token && now < old.expires_at_ms)
        {
            return Ok(job.lease.clone());
        }
        let expires_at_ms = now.saturating_add(LEASE_MS).min(job.deadline);
        if job.lease.cursor != token || expires_at_ms <= job.lease.expires_at_ms {
            return Err(AccessError::Denied);
        }
        let next = DeliveryLease {
            cursor: cursor()?,
            expires_at_ms,
        };
        job.renewed_from = Some(std::mem::replace(&mut job.lease, next.clone()));
        job.replay = None;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tenancy::{PrincipalType, SyntheticViews};

    #[test]
    fn absent_future_or_changed_snapshot_cannot_deliver_or_renew() {
        let mut c = Console::synthetic(10);
        let mut s = c.session_for(PrincipalType::Human, 10).unwrap();
        let scope = c.scopes(&s, 10).unwrap()[0].clone();
        let generation = c.select(&mut s, 0, &scope.digest().unwrap(), 10).unwrap();
        let req = DeliveryRequest {
            kind: DeliveryKind::Subscription,
            query: Query::Providers,
            limit: 1,
            generation,
            idempotency_key: "read",
        };
        let lease = c.open_delivery(&s, req, 10).unwrap();
        for snapshot in [
            SyntheticViews::new(&[], 10),
            SyntheticViews::new(std::slice::from_ref(&scope), 12),
            SyntheticViews::new(std::slice::from_ref(&scope), 11),
        ] {
            c.views = snapshot;
            assert_eq!(
                c.deliver(&s, req, &lease.cursor, 11),
                Err(AccessError::Denied)
            );
            assert_eq!(
                c.renew_delivery(&s, req, &lease.cursor, 11),
                Err(AccessError::Denied)
            );
            assert_eq!(c.open_delivery(&s, req, 11), Err(AccessError::Denied));
        }
    }
}
