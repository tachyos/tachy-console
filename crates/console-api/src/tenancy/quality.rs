//! C40. A query reauthorizes both the Console view and the live Loom source.
//! No client-supplied projection, proof, role, verdict or usage is accepted.
mod examples;
use super::{AccessError, Action, Console, PreviewForReview, Scope, Session};
pub(super) use examples::Examples;
use loom_core::{
    ResourceUsage, RunKind, RunState,
    facts::quality::{QualityContext, QualityLedger, QualityProjection, QualityVerdict},
};
use serde::{Deserialize, Serialize};
use tachy_contract_ref::{canonical_digest, is_sha256, valid_identifier};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QualityRequest {
    pub generation: u64,
}

/// No underlying digest, execution grant, prompt or output leaves the adapter.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct QualityView {
    pub scope: Scope,
    pub generation: u64,
    pub factory: &'static str,
    pub status: &'static str,
    pub observed_at_ms: u64,
    pub valid_until_ms: u64,
    pub run_epoch: u64,
    pub quality_revision: u64,
    pub attempts: usize,
    /// Old attempts settled by an authenticated GPU-only receipt.
    pub late_attempts: usize,
    /// Non-GPU dimensions are incomplete whenever late receipts exist.
    /// Consumers must show unmeasured totals as unknown, even when zero.
    pub resource_usage_partial: bool,
    pub data_only: usize,
    pub failed: usize,
    pub canceled: usize,
    pub rejected: usize,
    pub uncertain: usize,
    pub pending: u64,
    pub qualified_output_units: u64,
    pub qualified_tasks: u64,
    pub resource_usage: ResourceUsage,
    pub execution_allowed: bool,
}

pub(super) struct Watermark {
    intent: String,
    observed_at_ms: u64,
    latest: QualityProjection,
    // A migration or a paused Run can temporarily hide evaluator details.
    // Neither can undo a previously observed terminal result.
    terminal: bool,
    last_result_digest: Option<String>,
}
impl Watermark {
    fn accepts(&self, intent: &str, p: &QualityProjection, now: u64) -> bool {
        let old = &self.latest;
        let a = &old.resource_usage;
        let b = &p.resource_usage;
        if intent != self.intent
            || now < self.observed_at_ms
            || p.run_id != old.run_id
            || p.run_epoch < old.run_epoch
            || p.revocation_epoch < old.revocation_epoch
            || p.quality_revision < old.quality_revision
            || p.attempts < old.attempts
            || p.late_attempts < old.late_attempts
            || p.late_attempts - old.late_attempts > p.attempts - old.attempts
            || p.data_only < old.data_only
            || p.failed < old.failed
            || p.canceled < old.canceled
            || p.uncertain < old.uncertain
            || p.rejected < old.rejected
            || a.cpu_millis > b.cpu_millis
            || a.gpu_millis > b.gpu_millis
            || a.dram_bytes > b.dram_bytes
            || a.hbm_bytes > b.hbm_bytes
            || a.network_bytes > b.network_bytes
            || a.nvme_bytes > b.nvme_bytes
            || (p.attempts == old.attempts && a != b)
        {
            return false;
        }
        if self.terminal && old.quality_revision != p.quality_revision {
            return false;
        }
        if old.quality_revision == p.quality_revision {
            if p.attempts == old.attempts && p.history_digest != old.history_digest {
                return false;
            }
            if p.quality_result_digest.is_some()
                && self.last_result_digest.is_some()
                && p.quality_result_digest != self.last_result_digest
            {
                return false;
            }
        }
        true
    }
}

impl Console {
    fn quality_scope<'s>(
        &self,
        s: &'s Session,
        generation: u64,
        now: u64,
    ) -> Result<(&'s Scope, u64), AccessError> {
        let scope = self.active_scope(s, generation, now)?;
        let grant = self
            .directory
            .authorize(&s.subject, scope, Action::ReadQuality, now)?;
        Ok((scope, grant.expires_at_ms))
    }

    // Both read models must refer to the same authorized writer. Check
    // the reviewer and Run before looking up its internal identity.
    fn reviewed_run<'s>(
        &mut self,
        request: PreviewForReview<'s>,
        account: &QualityLedger,
        ctx: &QualityContext<'_>,
        now_ms: u64,
    ) -> Result<(&'s Scope, &mut super::Intent), AccessError> {
        let PreviewForReview {
            proposer,
            generation,
            draft,
            plan,
        } = request;
        // A delayed source event is not the observer's clock.
        if ctx.now_ms != now_ms {
            return Err(AccessError::Denied);
        }
        let (scope, grant_end) = self.quality_scope(proposer, generation, now_ms)?;
        let review = self.approval_status(request, now_ms)?;
        let expires = grant_end.min(review.expires_at_ms).min(plan.expires_at_ms);
        if !review.review_complete
            || review.valid_approvals != 2
            || review.intent_digest != plan.intent_digest
            || ctx.auth.scope != scope.as_ref()
            || ctx.auth.principal != proposer.subject()
            || ctx.auth.expires_at_ms > expires
            || ctx.current_revocation_epoch != ctx.auth.revocation_epoch
        {
            return Err(AccessError::Denied);
        }
        let run = ctx
            .cell
            .run_scoped(ctx.run_id, ctx.auth, ctx.current_revocation_epoch, now_ms)
            .map_err(|_| AccessError::Denied)?;
        if run.submission_key != draft.idempotency_key
            || run.profile_ref.id != draft.requested_profile
            || !valid_identifier(&run.profile_ref.revision)
            || run.run_id != ctx.run_id
        {
            return Err(AccessError::Denied);
        }
        let kind: &[u8] = match run.kind {
            RunKind::Inference
                if plan.inference_plan_ref.is_some() && plan.backend_variant_ref.is_some() =>
            {
                b"inference"
            }
            RunKind::Agent => b"agent",
            _ => return Err(AccessError::Denied),
        };
        let intent = canonical_digest(
            "ct0/execute/v1",
            &[
                kind,
                run.run_id.as_bytes(),
                run.submission_key.as_bytes(),
                plan.intent_digest.as_bytes(),
                plan.scope_digest.as_bytes(),
                review.review_digest.as_bytes(),
                proposer.subject().as_bytes(),
                run.profile_ref.id.as_bytes(),
                run.profile_ref.revision.as_bytes(),
            ],
        )
        .map_err(|_| AccessError::Denied)?;
        if ctx.auth.intent_digest != intent {
            return Err(AccessError::Denied);
        }
        let stored = self
            .intents
            .get_mut(&scope.tenant_id)
            .and_then(|t| t.get_mut(&draft.idempotency_key))
            .ok_or(AccessError::Denied)?;
        if stored
            .ledger_source
            .as_ref()
            .is_some_and(|id| *id != account.source())
        {
            return Err(AccessError::Denied);
        }
        Ok((scope, stored))
    }

    /// The embedding server supplies the current trusted admission and the
    /// one authoritative ledger for this Run. Recompute the independent CT0
    /// execution binding from the reviewed proposal before accessing Loom.
    pub fn quality(
        &mut self,
        request: PreviewForReview<'_>,
        account: &mut QualityLedger,
        ctx: &QualityContext<'_>,
        now_ms: u64,
    ) -> Result<QualityView, AccessError> {
        let (scope, stored) = self.reviewed_run(request, account, ctx, now_ms)?;
        let generation = request.generation;
        let intent = ctx.auth.intent_digest;
        let snapshot = account.project(ctx).map_err(|_| AccessError::Denied)?;
        if stored
            .quality
            .as_ref()
            .is_some_and(|w| !w.accepts(intent, &snapshot, now_ms))
        {
            return Err(AccessError::Denied);
        }
        let view = render(scope, generation, ctx, &snapshot, ctx.auth.expires_at_ms)?;
        // Keep the last known result commitment internally for same-version
        // consistency across a pause. Only the live view is ever returned.
        let previous = stored
            .quality
            .as_ref()
            .filter(|w| w.latest.quality_revision == snapshot.quality_revision);
        let last_result_digest = snapshot
            .quality_result_digest
            .clone()
            .or_else(|| previous.and_then(|w| w.last_result_digest.clone()));
        let terminal = previous.is_some_and(|w| w.terminal)
            || matches!(
                snapshot.quality_verdict,
                Some(QualityVerdict::Disabled | QualityVerdict::Withdrawn)
            );
        stored.ledger_source = Some(account.source());
        stored.quality = Some(Watermark {
            intent: intent.into(),
            observed_at_ms: now_ms,
            latest: snapshot,
            terminal,
            last_result_digest,
        });
        Ok(view)
    }
}

fn render(
    scope: &Scope,
    generation: u64,
    ctx: &QualityContext<'_>,
    p: &QualityProjection,
    deadline: u64,
) -> Result<QualityView, AccessError> {
    let run = ctx
        .cell
        .run_scoped(
            ctx.run_id,
            ctx.auth,
            ctx.current_revocation_epoch,
            ctx.now_ms,
        )
        .map_err(|_| AccessError::Denied)?;
    if p.scope_digest != scope.digest().map_err(|_| AccessError::Denied)?
        || p.run_id != ctx.run_id
        || p.run_epoch != run.run_epoch
        || p.revocation_epoch != ctx.current_revocation_epoch
        || p.attempts == 0
        || p.late_attempts > p.attempts
        || p.history_digest.as_deref().is_none_or(|d| !is_sha256(d))
        || p.quality_verdict.is_some() != p.quality_result_digest.is_some()
        || p.quality_result_digest
            .as_deref()
            .is_some_and(|d| !is_sha256(d) || p.quality_revision == 0)
        || ctx.now_ms >= deadline
        || p.pending > 1
    {
        return Err(AccessError::Denied);
    }
    let factory = match run.kind {
        RunKind::Inference if p.qualified_tasks == 0 => "token",
        RunKind::Agent if p.qualified_output_units == 0 => "agent",
        _ => return Err(AccessError::Denied),
    };
    let status = match p.quality_verdict {
        Some(QualityVerdict::Qualified)
            if run.kind == RunKind::Agent && run.state != RunState::Succeeded =>
        {
            "awaiting_completion"
        }
        Some(QualityVerdict::Qualified) => "qualified",
        Some(QualityVerdict::Withdrawn) => "withdrawn",
        Some(QualityVerdict::Disabled) => "disabled",
        Some(QualityVerdict::OutOfBounds) => "out_of_bounds",
        Some(QualityVerdict::Failed) => "failed",
        None if p.pending == 1 => "pending",
        None => "unqualified",
    };
    Ok(QualityView {
        scope: scope.clone(),
        generation,
        factory,
        status,
        observed_at_ms: ctx.now_ms,
        valid_until_ms: deadline,
        run_epoch: p.run_epoch,
        quality_revision: p.quality_revision,
        attempts: p.attempts,
        late_attempts: p.late_attempts,
        resource_usage_partial: p.late_attempts != 0,
        data_only: p.data_only,
        failed: p.failed,
        canceled: p.canceled,
        rejected: p.rejected,
        uncertain: p.uncertain,
        pending: p.pending,
        qualified_output_units: p.qualified_output_units,
        qualified_tasks: p.qualified_tasks,
        resource_usage: p.resource_usage.clone(),
        execution_allowed: false,
    })
}

mod progress;
pub use progress::{GpuView, TimerStatus};
