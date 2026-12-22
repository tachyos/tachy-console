//! CT0: a server-owned, synthetic, single-process directory and preview ledger.
//! No persisted session, execution command, quota reservation or live data.
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicU64, Ordering},
};

pub mod delivery;
mod proposal;
pub mod quality;
mod review;
pub mod rollout;
pub use proposal::{OverviewHistory, ProposalContext};
pub use review::{ApprovalStatus, PreviewForReview};
use tachy_console_contracts::PlanDraft;
pub use tachy_console_policy::tenancy::Reviewer;
use tachy_console_policy::tenancy::{Action, Directory, Subject};
use tachy_contract_ref::{ContractRef, canonical_digest};

pub use tachy_console_contracts::tenancy::{BoundPlan, Query, Scope};
pub use tachy_console_policy::{PrincipalType, tenancy::AccessError};

use crate::read_model::{ScopedRow, SyntheticViews};

const MAX_INTENTS_PER_TENANT: usize = 256;
const MAX_ROWS: usize = 32;
const MAX_CURSORS: usize = 16;
const CURSOR_TTL_MS: u64 = 60_000;

struct Cursor {
    query: Query,
    limit: usize,
    offset: usize,
    generation: u64,
    authorization_digest: String,
    expires_at_ms: u64,
}

/// Opaque and neither cloneable nor deserializable. Switching invalidates
/// outstanding requests as well as all cursors in this particular session.
pub struct Session {
    subject: Arc<Subject>,
    // One monotone server clock per session. A new view inherits its floor
    // and drops all weak links to the old view, including votes and leases.
    clock_domain: Arc<()>,
    view: Arc<AtomicU64>,
    active: Option<Scope>,
    generation: u64,
    cursors: HashMap<String, Cursor>,
    history: Vec<proposal::Entry>,
}

impl Session {
    fn issued(subject: Subject, domain: &Arc<()>, now: u64) -> Self {
        Self {
            subject: Arc::new(subject),
            clock_domain: Arc::clone(domain),
            view: Arc::new(AtomicU64::new(now)),
            active: None,
            generation: 0,
            cursors: HashMap::new(),
            history: Vec::new(),
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn subject(&self) -> &str {
        self.subject.id()
    }
    pub fn expires_at_ms(&self) -> u64 {
        self.subject.expires_at_ms()
    }
    pub fn active(&self) -> Option<&Scope> {
        self.active.as_ref()
    }

    fn current(&self, generation: u64) -> Result<&Scope, AccessError> {
        if self.generation != generation {
            return Err(AccessError::Denied);
        }
        self.active().ok_or(AccessError::Denied)
    }
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub scope: Scope,
    pub generation: u64,
    pub query: Query,
    pub rows: Vec<ScopedRow>,
    pub total: usize,
    pub next_cursor: Option<String>,
    pub observed_at_ms: u64,
}

struct Intent {
    scope_digest: String,
    subject: &'static str,
    intent_digest: String,
    proposer_view: Weak<AtomicU64>,
    votes: Vec<review::Vote>,
    quality: Option<quality::Watermark>,
    ledger_source: Option<loom_core::facts::quality::LedgerSource>,
    rollout_base: u64,
}

pub struct Console {
    directory: Directory,
    clock_domain: Arc<()>,
    // A trusted catalog supplies the exact pair for the single synthetic
    // model/profile mapping in each project. No caller-provided plan IDs.
    inference: HashMap<Scope, (String, String)>,
    intents: HashMap<String, HashMap<String, Intent>>,
    views: SyntheticViews,
    examples: Option<quality::Examples>,
    deliveries: delivery::Book,
    rollouts: Option<HashMap<Scope, rollout::Head>>,
}

impl Console {
    pub fn synthetic(now_ms: u64) -> Self {
        let directory = Directory::synthetic(now_ms);
        let views = SyntheticViews::new(directory.scope_catalog(), now_ms);
        Self {
            directory,
            clock_domain: Arc::new(()),
            views,
            examples: None,
            deliveries: delivery::Book::default(),
            rollouts: None,
            inference: HashMap::new(),
            intents: HashMap::new(),
        }
    }

    // The embedding server supplies current time. Never call this with an
    // event timestamp or a field from a client. Check directory ownership and
    // generation before touching the floor, even when recording an expiry.
    fn observe(&self, s: &Session, now: u64) -> Result<(), AccessError> {
        if !Arc::ptr_eq(&s.clock_domain, &self.clock_domain)
            || s.view.fetch_max(now, Ordering::Relaxed) > now
        {
            return Err(AccessError::Denied);
        }
        Ok(())
    }

    fn active_scope<'a>(
        &self,
        s: &'a Session,
        generation: u64,
        now: u64,
    ) -> Result<&'a Scope, AccessError> {
        let scope = s.current(generation)?;
        self.observe(s, now)?;
        Ok(scope)
    }

    /// Trusted in-process bootstrap only. A network request never selects its role.
    pub fn session_for(&self, kind: PrincipalType, now_ms: u64) -> Result<Session, AccessError> {
        self.directory
            .issue(kind, now_ms)
            .map(|subject| Session::issued(subject, &self.clock_domain, now_ms))
    }

    pub fn revoke(&mut self, kind: PrincipalType) {
        self.directory.revoke(kind);
    }

    pub fn scopes(&self, s: &Session, now_ms: u64) -> Result<&[Scope], AccessError> {
        self.observe(s, now_ms)?;
        self.directory.memberships(&s.subject, now_ms)
    }

    pub fn select(
        &self,
        s: &mut Session,
        expected_generation: u64,
        scope_digest: &str,
        now_ms: u64,
    ) -> Result<u64, AccessError> {
        if s.generation != expected_generation {
            return Err(AccessError::Denied);
        }
        let scope = self
            .scopes(s, now_ms)?
            .iter()
            .find(|v| v.digest().is_ok_and(|d| d == scope_digest))
            .ok_or(AccessError::Denied)?;
        self.directory
            .authorize(&s.subject, scope, Action::Select, now_ms)?;
        let generation = s.generation.checked_add(1).ok_or(AccessError::Denied)?;
        s.view = Arc::new(AtomicU64::new(now_ms));
        s.active = Some(scope.clone());
        s.generation = generation;
        s.cursors.clear();
        s.history.clear();
        Ok(generation)
    }

    /// Only the trusted composition harness can install a pair. These two
    /// versioned references are bound together before the first proposal.
    pub fn confirm_inference(
        &mut self,
        scope: &Scope,
        plan: &str,
        backend: &str,
    ) -> Result<(), AccessError> {
        if !self.directory.scope_catalog().contains(scope) {
            return Err(AccessError::Denied);
        }
        ContractRef::parse_versioned(plan, "tachy-infer", "infer-plan", "v1")
            .map_err(|_| AccessError::Invalid)?;
        ContractRef::parse_versioned(backend, "tachy-infer", "backend-variant", "v1")
            .map_err(|_| AccessError::Invalid)?;
        if let Some((p, b)) = self.inference.get(scope) {
            return if p == plan && b == backend {
                Ok(())
            } else {
                Err(AccessError::Conflict)
            };
        }
        let digest = scope.digest().map_err(|_| AccessError::Invalid)?;
        if self
            .intents
            .get(&scope.tenant_id)
            .is_some_and(|map| map.values().any(|i| i.scope_digest == digest))
        {
            return Err(AccessError::Conflict);
        }
        self.inference
            .insert(scope.clone(), (plan.into(), backend.into()));
        Ok(())
    }

    fn bind(
        &self,
        s: &Session,
        generation: u64,
        draft: &PlanDraft,
        now_ms: u64,
    ) -> Result<BoundPlan, AccessError> {
        let scope = self.active_scope(s, generation, now_ms)?;
        let grant = self
            .directory
            .authorize(&s.subject, scope, Action::Propose, now_ms)?;
        if draft.tenant_id != scope.tenant_id
            || draft.policy_revision != scope.policy_revision
            || draft.author != s.subject()
        {
            return Err(AccessError::Denied);
        }
        draft.validate(now_ms).map_err(|_| AccessError::Invalid)?;
        let draft_digest = draft.preview_digest().map_err(|_| AccessError::Invalid)?;
        let scope_digest = scope.digest().map_err(|_| AccessError::Invalid)?;
        let mapping = self.views.resolve(scope, draft, grant.restricted_target)?;
        let mapping = self.reviewed_mapping(scope, &draft.idempotency_key, mapping, now_ms)?;
        let expires_at_ms = draft.expires_at_ms.min(grant.expires_at_ms);
        let pair = self.inference.get(scope);
        let pair_digest = match pair {
            Some((p, b)) => {
                canonical_digest("console/inference-pair/v1", &[p.as_bytes(), b.as_bytes()])
                    .map_err(|_| AccessError::Invalid)?
            }
            None => "no-inference".to_owned(),
        };
        let plan_revision = canonical_digest(
            "console/plan-revision/v1",
            &[
                scope_digest.as_bytes(),
                draft_digest.as_bytes(),
                mapping.as_bytes(),
                pair_digest.as_bytes(),
            ],
        )
        .map_err(|_| AccessError::Invalid)?;
        let intent_digest = canonical_digest(
            "console/intent/v1",
            &[
                b"preview",
                scope_digest.as_bytes(),
                grant.authorization_digest.as_bytes(),
                plan_revision.as_bytes(),
                &expires_at_ms.to_be_bytes(),
            ],
        )
        .map_err(|_| AccessError::Invalid)?;
        Ok(BoundPlan {
            scope: scope.clone(),
            scope_digest,
            authorization_digest: grant.authorization_digest,
            plan_id: format!("preview:v1:{intent_digest}"),
            plan_revision,
            intent_digest,
            expires_at_ms,
            inference_plan_ref: pair.map(|(p, _)| p.clone()),
            backend_variant_ref: pair.map(|(_, b)| b.clone()),
        })
    }

    /// Admission is serialized by &mut self. No result is read before the
    /// caller, scope, deadline, resource grant and full intent are rechecked.
    pub fn preview(
        &mut self,
        s: &Session,
        generation: u64,
        draft: &PlanDraft,
        now_ms: u64,
    ) -> Result<BoundPlan, AccessError> {
        let plan = self.bind(s, generation, draft, now_ms)?;
        let rollout_base = self.rollout_revision(&plan.scope);
        let tenant = self
            .intents
            .entry(plan.scope.tenant_id.clone())
            .or_default();
        if let Some(stored) = tenant.get(&draft.idempotency_key) {
            if stored.subject != s.subject() || stored.scope_digest != plan.scope_digest {
                return Err(AccessError::Denied);
            }
            if stored.intent_digest != plan.intent_digest {
                return Err(AccessError::Conflict);
            }
            return Ok(plan);
        }
        if tenant.len() >= MAX_INTENTS_PER_TENANT {
            return Err(AccessError::Capacity);
        }
        tenant.insert(
            draft.idempotency_key.clone(),
            Intent {
                scope_digest: plan.scope_digest.clone(),
                subject: s.subject.id(),
                intent_digest: plan.intent_digest.clone(),
                proposer_view: Arc::downgrade(&s.view),
                votes: Vec::new(),
                quality: None,
                ledger_source: None,
                rollout_base,
            },
        );
        Ok(plan)
    }

    /// Verify the entire projection, including both top-level inference refs.
    pub fn verify_plan(
        &self,
        s: &Session,
        generation: u64,
        draft: &PlanDraft,
        plan: &BoundPlan,
        now_ms: u64,
    ) -> Result<(), AccessError> {
        let expected = self.bind(s, generation, draft, now_ms)?;
        if &expected != plan {
            return Err(AccessError::Denied);
        }
        let stored = self
            .intents
            .get(&expected.scope.tenant_id)
            .and_then(|ledger| ledger.get(&draft.idempotency_key))
            .ok_or(AccessError::Denied)?;
        if stored.intent_digest != expected.intent_digest {
            return Err(AccessError::Denied);
        }
        Ok(())
    }

    pub fn query(
        &self,
        s: &mut Session,
        generation: u64,
        query: Query,
        limit: usize,
        cursor: Option<&str>,
        now_ms: u64,
    ) -> Result<Page, AccessError> {
        let scope = self.active_scope(s, generation, now_ms)?.clone();
        let grant = self
            .directory
            .authorize(&s.subject, &scope, Action::Read(query), now_ms)?;
        if !(1..=MAX_ROWS).contains(&limit) {
            return Err(AccessError::Invalid);
        }
        let offset = match cursor {
            None => 0,
            Some(key) => {
                let position = s.cursors.get(key).ok_or(AccessError::Denied)?;
                if position.generation != generation
                    || position.query != query
                    || position.authorization_digest != grant.authorization_digest
                    || position.limit != limit
                    || now_ms >= position.expires_at_ms
                {
                    return Err(AccessError::Denied);
                }
                position.offset
            }
        };
        let (rows, total) = self.views.page(&scope, query, offset, limit)?;
        let next = offset + rows.len();
        let next_cursor = if next < total {
            let mut random = [0u8; 32];
            getrandom::fill(&mut random).map_err(|_| AccessError::Capacity)?;
            let key = canonical_digest("console/cursor/v1", &[&random])
                .map_err(|_| AccessError::Invalid)?;
            s.cursors.retain(|_, pos| pos.expires_at_ms > now_ms);
            if s.cursors.len() >= MAX_CURSORS && cursor.is_none() {
                return Err(AccessError::Capacity);
            }
            s.cursors.insert(
                key.clone(),
                Cursor {
                    query,
                    limit,
                    offset: next,
                    generation,
                    authorization_digest: grant.authorization_digest,
                    expires_at_ms: grant
                        .expires_at_ms
                        .min(now_ms.saturating_add(CURSOR_TTL_MS)),
                },
            );
            Some(key)
        } else {
            None
        };
        if let Some(key) = cursor {
            s.cursors.remove(key);
        }
        Ok(Page {
            scope,
            generation,
            query,
            rows,
            total,
            next_cursor,
            observed_at_ms: self.views.observed_at_ms,
        })
    }
}
