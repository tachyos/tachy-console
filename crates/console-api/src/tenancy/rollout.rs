//! C38. One current, reviewed desired deployment per synthetic scope.
//! Receipt sources are provisioned separately at bootstrap. The embedding
//! host reports independent execution-point facts, never a browser payload.
//! This process-local projection sends no command and grants no execution.
use super::{
    AccessError, Action, ApprovalStatus, Console, PlanDraft, PreviewForReview, Query, Scope,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tachy_contract_ref::canonical_digest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient<'a> {
    Loom,
    Data,
    Warp(&'a str),
}

// The resource mapping in Console::bind already checked each node, duplicate
// and scope. The bounded list belongs to the reviewed draft, not the sender.
fn recipients(draft: &PlanDraft) -> impl Iterator<Item = Recipient<'_>> {
    [Recipient::Loom, Recipient::Data]
        .into_iter()
        .chain(draft.target_nodes.iter().map(|n| Recipient::Warp(n)))
}

pub struct ReceiptSources(Arc<()>);
pub struct Source<'a> {
    owner: &'a ReceiptSources,
    recipient: Recipient<'a>,
}
impl ReceiptSources {
    /// Give each local adapter only its own Source. The host must resolve
    /// the authenticated receiver independently of the event it reports.
    pub fn source<'a>(&'a self, recipient: Recipient<'a>) -> Source<'a> {
        Source {
            owner: self,
            recipient,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptState {
    Received,
    Applied,
    /// Rejecting or draining the desired revision ends its eligibility.
    Rejected,
    Draining,
    Disconnected,
}

/// Observation from one pre-authenticated in-process adapter. The digest
/// identifies the rollout. The plan and policy revisions must come from the
/// receiver's own observation. A receipt stream starts at 1 per recipient
/// and revision. Timestamps use the trusted host's millisecond clock.
#[derive(Clone, Copy)]
pub struct Receipt<'a> {
    pub recipient: Recipient<'a>,
    pub rollout_digest: &'a str,
    pub plan_revision: &'a str,
    pub policy_revision: &'a str,
    pub sequence: u64,
    pub observed_at_ms: u64,
    pub expires_at_ms: u64,
    pub state: ReceiptState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    Missing,
    Current,
    Expired,
    Disconnected,
    Uncertain,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TargetView<'a> {
    pub recipient: Recipient<'a>,
    pub coverage: Coverage,
    /// Last accepted report, which may have since expired or lost coverage.
    pub state: Option<ReceiptState>,
    pub sequence: Option<u64>,
    pub observed_at_ms: Option<u64>,
    pub expires_at_ms: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RolloutView<'a> {
    pub scope: Scope,
    pub generation: u64,
    pub revision: u64,
    pub plan_revision: String,
    pub rollout_digest: String,
    pub issued_at_ms: u64,
    pub observed_at_ms: u64,
    /// Exclusive upper bound. Recheck authorization and coverage on each read.
    pub valid_until_ms: u64,
    pub targets: Vec<TargetView<'a>>,
    /// All required receivers currently report this revision applied.
    /// This says nothing about GPU cleanup, output quality or permissions.
    pub effective: bool,
    pub execution_allowed: bool,
}

// Only retain bounded status and timing facts. Scope, both revisions,
// target, issuer and intent have to match before duplicate comparison.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Event {
    state: ReceiptState,
    sequence: u64,
    observed_at_ms: u64,
    expires_at_ms: u64,
}

#[derive(Default)]
struct Slot {
    last: Option<Event>,
    uncertain: bool,
}

impl Slot {
    fn observe(&mut self, next: Event, now: u64) -> Result<(), AccessError> {
        if self.uncertain {
            return Err(AccessError::Conflict);
        }
        let mut expected = Some(1);
        if let Some(old) = self.last {
            if next == old {
                return Ok(());
            }
            if next.sequence < old.sequence {
                return Err(AccessError::Denied);
            }
            if matches!(old.state, ReceiptState::Rejected | ReceiptState::Draining) {
                // Reversal needs a new review and a higher revision.
                return Err(AccessError::Conflict);
            }
            if next.observed_at_ms < old.observed_at_ms
                || (old.state == ReceiptState::Disconnected
                    && next.observed_at_ms == old.observed_at_ms)
                || (now >= old.expires_at_ms && next.observed_at_ms < old.expires_at_ms)
            {
                self.uncertain = true;
                return Err(AccessError::Conflict);
            }
            expected = old.sequence.checked_add(1);
        }
        if Some(next.sequence) != expected {
            // No snapshot recovery protocol in this slice. A conflicting
            // duplicate or a gap blocks this revision even after reconnect.
            self.uncertain = true;
            return Err(AccessError::Conflict);
        }
        self.last = Some(next);
        Ok(())
    }

    fn view<'a>(&self, recipient: Recipient<'a>, now: u64, end: u64) -> TargetView<'a> {
        let coverage = match self.last {
            _ if self.uncertain => Coverage::Uncertain,
            None => Coverage::Missing,
            Some(e) if e.state == ReceiptState::Disconnected => Coverage::Disconnected,
            Some(e) if now >= e.expires_at_ms => Coverage::Expired,
            Some(_) => Coverage::Current,
        };
        TargetView {
            recipient,
            coverage,
            state: self.last.map(|e| e.state),
            sequence: self.last.map(|e| e.sequence),
            observed_at_ms: self.last.map(|e| e.observed_at_ms),
            expires_at_ms: self.last.map(|e| e.expires_at_ms.min(end)),
        }
    }
}

pub(super) struct Head {
    revision: u64,
    digest: String,
    review: String,
    issued: u64,
    expires: u64,
    // A new proposal may come from a different live session.
    observed: AtomicU64,
    slots: Vec<Slot>,
}

impl Head {
    fn check(&self, review: &ApprovalStatus, now: u64) -> Result<(), AccessError> {
        if self.review != review.review_digest
            || self.expires != review.expires_at_ms
            || self.observed.fetch_max(now, Ordering::Relaxed) > now
        {
            return Err(AccessError::Denied);
        }
        Ok(())
    }

    fn view<'a>(&self, r: PreviewForReview<'a>, now: u64) -> RolloutView<'a> {
        let targets: Vec<_> = recipients(r.draft)
            .zip(&self.slots)
            .map(|(recipient, slot)| slot.view(recipient, now, self.expires))
            .collect();
        let effective = targets.len() == r.draft.target_nodes.len() + 2
            && targets
                .iter()
                .all(|t| t.coverage == Coverage::Current && t.state == Some(ReceiptState::Applied));
        let valid_until_ms = targets
            .iter()
            .filter_map(|t| t.expires_at_ms.filter(|&end| end > now))
            .fold(self.expires, u64::min);
        RolloutView {
            scope: r.plan.scope.clone(),
            generation: r.generation,
            revision: self.revision,
            plan_revision: r.plan.plan_revision.clone(),
            rollout_digest: self.digest.clone(),
            issued_at_ms: self.issued,
            observed_at_ms: now,
            valid_until_ms,
            targets,
            effective,
            execution_allowed: false,
        }
    }
}

impl Console {
    /// Explicit host-only exercise. Ordinary synthetic previews have no
    /// receipt sources, no desired deployment and no new wire surface.
    pub fn synthetic_with_receipts(now_ms: u64) -> (Self, ReceiptSources) {
        let mut c = Self::synthetic(now_ms);
        c.rollouts = Some(Default::default());
        let sources = ReceiptSources(Arc::clone(&c.clock_domain));
        (c, sources)
    }

    pub(super) fn rollout_revision(&self, scope: &Scope) -> u64 {
        self.rollouts
            .as_ref()
            .and_then(|m| m.get(scope))
            .map_or(0, |h| h.revision)
    }

    /// Bind the expected revision before voting. An idempotent preview must
    /// keep its original base even if a competing review has since completed.
    pub(super) fn reviewed_mapping(
        &self,
        scope: &Scope,
        key: &str,
        mapping: String,
        now: u64,
    ) -> Result<String, AccessError> {
        let Some(book) = &self.rollouts else {
            return Ok(mapping);
        };
        // A second proposer session has its own clock floor. It must not
        // review a future revision, even if it will begin after installation.
        if book
            .get(scope)
            .is_some_and(|h| now < h.observed.load(Ordering::Relaxed))
        {
            return Err(AccessError::Denied);
        }
        let base = self
            .intents
            .get(&scope.tenant_id)
            .and_then(|m| m.get(key))
            .map_or_else(|| self.rollout_revision(scope), |i| i.rollout_base);
        canonical_digest(
            "console/rollout-base/v1",
            &[mapping.as_bytes(), &base.to_be_bytes()],
        )
        .map_err(|_| AccessError::Invalid)
    }

    fn rollout_review(
        &self,
        r: PreviewForReview<'_>,
        now: u64,
    ) -> Result<ApprovalStatus, AccessError> {
        let review = self.approval_status(r, now)?;
        self.directory.authorize(
            &r.proposer.subject,
            &r.plan.scope,
            Action::Read(Query::Audit),
            now,
        )?;
        if !review.review_complete
            || review.valid_approvals != 2
            || r.plan.inference_plan_ref.is_none()
            || r.plan.backend_variant_ref.is_none()
        {
            return Err(AccessError::Denied);
        }
        Ok(review)
    }

    /// Record only the desired revision. A rollback is a fresh preview on
    /// the current base, with its own votes and an empty set of observations.
    pub fn begin_rollout<'a>(
        &mut self,
        r: PreviewForReview<'a>,
        now: u64,
    ) -> Result<RolloutView<'a>, AccessError> {
        let review = self.rollout_review(r, now)?;
        let scope = &r.plan.scope;
        let base = self
            .intents
            .get(&scope.tenant_id)
            .and_then(|m| m.get(&r.draft.idempotency_key))
            .ok_or(AccessError::Denied)?
            .rollout_base;
        let rollouts = self.rollouts.as_mut().ok_or(AccessError::Denied)?;
        let previous = rollouts.get(scope);
        if let Some(active) = previous.filter(|h| h.review == review.review_digest) {
            active.check(&review, now)?;
            return Ok(active.view(r, now));
        }
        if previous.map_or(0, |h| h.revision) != base {
            return Err(AccessError::Conflict);
        }
        let revision = base.checked_add(1).ok_or(AccessError::Capacity)?;
        // A restarted receiver may replay its old report over a new, valid
        // channel. Root the revision chain in a fresh per-scope incarnation,
        // even if the synthetic clock and reviewed plan are identical.
        let mut incarnation = [0u8; 32];
        let predecessor = if let Some(head) = previous {
            head.digest.as_bytes()
        } else {
            getrandom::fill(&mut incarnation).map_err(|_| AccessError::Capacity)?;
            &incarnation
        };
        let digest = canonical_digest(
            "console/rollout/v1",
            &[
                r.plan.scope_digest.as_bytes(),
                r.plan.plan_revision.as_bytes(),
                r.plan.intent_digest.as_bytes(),
                review.review_digest.as_bytes(),
                predecessor,
                &revision.to_be_bytes(),
                &now.to_be_bytes(),
                &review.expires_at_ms.to_be_bytes(),
            ],
        )
        .map_err(|_| AccessError::Invalid)?;
        let head = Head {
            revision,
            digest,
            review: review.review_digest,
            issued: now,
            expires: review.expires_at_ms,
            observed: AtomicU64::new(now),
            slots: recipients(r.draft).map(|_| Slot::default()).collect(),
        };
        let view = head.view(r, now);
        rollouts.insert(scope.clone(), head);
        Ok(view)
    }

    pub fn rollout_status<'a>(
        &self,
        r: PreviewForReview<'a>,
        now: u64,
    ) -> Result<RolloutView<'a>, AccessError> {
        let review = self.rollout_review(r, now)?;
        let head = self
            .rollouts
            .as_ref()
            .and_then(|m| m.get(&r.plan.scope))
            .ok_or(AccessError::Denied)?;
        head.check(&review, now)?;
        Ok(head.view(r, now))
    }

    /// Replaying an identical live receipt preserves its original deadline.
    /// Gaps and conflicts require a newly reviewed revision to restore coverage.
    pub fn observe_rollout(
        &mut self,
        r: PreviewForReview<'_>,
        source: &Source<'_>,
        receipt: &Receipt<'_>,
        now: u64,
    ) -> Result<(), AccessError> {
        if !Arc::ptr_eq(&source.owner.0, &self.clock_domain)
            || source.recipient != receipt.recipient
        {
            return Err(AccessError::Denied);
        }
        let review = self.rollout_review(r, now)?;
        let head = self
            .rollouts
            .as_mut()
            .and_then(|m| m.get_mut(&r.plan.scope))
            .ok_or(AccessError::Denied)?;
        head.check(&review, now)?;
        if receipt.rollout_digest != head.digest || receipt.sequence == 0 {
            return Err(AccessError::Denied);
        }
        let slot = recipients(r.draft)
            .position(|target| target == source.recipient)
            .and_then(|i| head.slots.get_mut(i))
            .ok_or(AccessError::Denied)?;
        let event = Event {
            sequence: receipt.sequence,
            state: receipt.state,
            observed_at_ms: receipt.observed_at_ms,
            expires_at_ms: receipt.expires_at_ms,
        };
        let drift = receipt.plan_revision != r.plan.plan_revision
            || receipt.policy_revision != r.plan.scope.policy_revision;
        if drift
            || event.observed_at_ms < head.issued
            || event.observed_at_ms > now
            || now >= event.expires_at_ms
        {
            // Conflicting evidence at the same sequence is also a coverage
            // loss. An exact but expired replay must stay expired.
            if slot
                .last
                .is_some_and(|old| event.sequence >= old.sequence && (drift || event != old))
            {
                slot.uncertain = true;
            }
            return Err(AccessError::Denied);
        }
        slot.observe(event, now)
    }
}
