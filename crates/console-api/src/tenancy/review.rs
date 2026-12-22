//! Local, non-executable review of an already recorded preview. A vote borrows
//! the lifetime of its view, so neither switching scope nor reissuing a session
//! can revive an earlier vote. No external principal or decision is accepted.
use super::{AccessError, BoundPlan, Console, Intent, PlanDraft, Reviewer, Session, Subject};
use serde::Serialize;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicU64, Ordering},
};
use tachy_console_policy::RiskLevel;
use tachy_contract_ref::canonical_digest;

const REVIEW_WINDOW_MS: u64 = 120_000;

#[derive(Clone, Copy)]
pub struct PreviewForReview<'a> {
    pub proposer: &'a Session,
    pub generation: u64,
    pub draft: &'a PlanDraft,
    pub plan: &'a BoundPlan,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ApprovalStatus {
    pub intent_digest: String,
    pub review_digest: String,
    pub valid_approvals: usize,
    pub required_approvals: usize,
    pub review_complete: bool,
    pub expires_at_ms: u64,
    pub execution_allowed: bool,
}

pub(super) struct Vote {
    actor: Weak<Subject>,
    view: Weak<AtomicU64>,
    generation: u64,
    at_ms: u64,
    digest: String,
}

impl Console {
    pub fn reviewer_session(&self, reviewer: Reviewer, now: u64) -> Result<Session, AccessError> {
        self.directory
            .issue_reviewer(reviewer, now)
            .map(|subject| Session::issued(subject, &self.clock_domain, now))
    }

    pub fn revoke_reviewer(&mut self, reviewer: Reviewer) {
        self.directory.revoke_reviewer(reviewer);
    }

    pub fn retire_policy_revision(&mut self, revision: &str) -> Result<(), AccessError> {
        self.directory.retire_policy_revision(revision)
    }

    fn review_intent(
        &self,
        request: PreviewForReview<'_>,
        now: u64,
    ) -> Result<&Intent, AccessError> {
        let PreviewForReview {
            proposer,
            generation,
            draft,
            plan,
        } = request;
        self.verify_plan(proposer, generation, draft, plan, now)?;
        let stored = self
            .intents
            .get(&plan.scope.tenant_id)
            .and_then(|ledger| ledger.get(&draft.idempotency_key))
            .ok_or(AccessError::Denied)?;
        if !Weak::ptr_eq(&stored.proposer_view, &Arc::downgrade(&proposer.view)) {
            return Err(AccessError::Denied);
        }
        Ok(stored)
    }

    fn vote_digest(
        &self,
        request: PreviewForReview<'_>,
        reviewer: &Subject,
        generation: u64,
        voted_at: u64,
        now: u64,
    ) -> Result<(String, u64), AccessError> {
        let plan = request.plan;
        let grant =
            self.directory
                .review_grant(&request.proposer.subject, reviewer, &plan.scope, now)?;
        let expires = grant
            .expires_at_ms
            .min(plan.expires_at_ms)
            .min(voted_at.saturating_add(REVIEW_WINDOW_MS));
        if now < voted_at || now >= expires {
            return Err(AccessError::Denied);
        }
        let digest = canonical_digest(
            "console/review-vote/v1",
            &[
                plan.intent_digest.as_bytes(),
                plan.scope_digest.as_bytes(),
                plan.scope.policy_revision.as_bytes(),
                request.proposer.subject().as_bytes(),
                &request.generation.to_be_bytes(),
                reviewer.id().as_bytes(),
                &generation.to_be_bytes(),
                grant.authorization_digest.as_bytes(),
                &voted_at.to_be_bytes(),
                &expires.to_be_bytes(),
            ],
        )
        .map_err(|_| AccessError::Invalid)?;
        Ok((digest, expires))
    }

    fn checked_status(
        &self,
        request: PreviewForReview<'_>,
        stored: &Intent,
        new_vote: Option<&Vote>,
        now: u64,
    ) -> Result<ApprovalStatus, AccessError> {
        let mut reviewers = Vec::new();
        let mut digests = Vec::new();
        let mut expires = request.plan.expires_at_ms;
        // Reauthorize every prior voter as well as the new one. A failed check
        // invalidates the review and never silently starts a fresh quorum.
        for vote in stored.votes.iter().chain(new_vote) {
            let actor = vote.actor.upgrade().ok_or(AccessError::Denied)?;
            // A read by the proposer must not advance another session's clock.
            let live = vote.view.upgrade().ok_or(AccessError::Denied)?;
            if live.load(Ordering::Relaxed) > now {
                return Err(AccessError::Denied);
            }
            let (digest, deadline) =
                self.vote_digest(request, &actor, vote.generation, vote.at_ms, now)?;
            if digest != vote.digest {
                return Err(AccessError::Denied);
            }
            if reviewers.contains(&actor.id()) {
                return Err(AccessError::Conflict);
            }
            reviewers.push(actor.id());
            digests.push(digest);
            expires = expires.min(deadline);
        }
        digests.sort_unstable();
        let required = RiskLevel::High.required_approvals();
        let required_bytes = (required as u64).to_be_bytes();
        let mut fields: Vec<&[u8]> = vec![stored.intent_digest.as_bytes(), &required_bytes];
        fields.extend(digests.iter().map(|d| d.as_bytes()));
        let review_digest = canonical_digest("console/review-status/v1", &fields)
            .map_err(|_| AccessError::Invalid)?;
        Ok(ApprovalStatus {
            intent_digest: stored.intent_digest.clone(),
            review_digest,
            valid_approvals: reviewers.len(),
            required_approvals: required,
            review_complete: reviewers.len() == required,
            expires_at_ms: expires,
            execution_allowed: false,
        })
    }

    pub fn approval_status(
        &self,
        request: PreviewForReview<'_>,
        now: u64,
    ) -> Result<ApprovalStatus, AccessError> {
        let stored = self.review_intent(request, now)?;
        self.checked_status(request, stored, None, now)
    }

    pub fn approve_preview(
        &mut self,
        reviewer: &Session,
        generation: u64,
        request: PreviewForReview<'_>,
        now: u64,
    ) -> Result<ApprovalStatus, AccessError> {
        if self.active_scope(reviewer, generation, now)? != &request.plan.scope {
            return Err(AccessError::Denied);
        }
        let (digest, _) = self.vote_digest(request, &reviewer.subject, generation, now, now)?;
        let stored = self.review_intent(request, now)?;
        if stored.votes.len() >= RiskLevel::High.required_approvals() {
            // A completed review still requires current authorization.
            self.checked_status(request, stored, None, now)?;
            return Err(AccessError::Conflict);
        }
        let vote = Vote {
            actor: Arc::downgrade(&reviewer.subject),
            view: Arc::downgrade(&reviewer.view),
            generation,
            at_ms: now,
            digest,
        };
        let status = self.checked_status(request, stored, Some(&vote), now)?;
        self.intents
            .get_mut(&request.plan.scope.tenant_id)
            .and_then(|ledger| ledger.get_mut(&request.draft.idempotency_key))
            .ok_or(AccessError::Denied)?
            .votes
            .push(vote);
        Ok(status)
    }
}
