//! C39. One live, reviewed Run, never aggregate Factory or Cell balances.
//! The host supplies Loom's in-process sources. This is not a client API.
use super::{AccessError, Console, PreviewForReview, QualityContext, QualityLedger, Scope};
use loom_core::quota::{GpuProgress, GpuWindow};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerStatus {
    Incomplete,
    Disconnected,
    Expired,
    Draining,
    Open,
    AwaitingRecord,
    Recorded,
}

/// Milliseconds count registered timers only. A missing registration is
/// explicit and can never make the known subset look like the whole Run.
/// Cancellation, expiry and disconnection can overlap on one open timer.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct GpuView {
    pub scope: Scope,
    pub generation: u64,
    pub status: TimerStatus,
    pub observed_at_ms: u64,
    pub valid_until_ms: u64,
    pub unregistered: usize,
    pub open: usize,
    pub disconnected: usize,
    pub expired: usize,
    pub cancel_pending: usize,
    pub finalized: usize,
    pub recorded: usize,
    pub reserved_ms: u64,
    pub observed_ms: u64,
    pub held_ms: u64,
    pub returned_ms: u64,
    pub recorded_ms: u64,
    pub execution_allowed: bool,
}

fn status(p: &GpuProgress) -> TimerStatus {
    if p.unregistered > 0 {
        TimerStatus::Incomplete
    } else if p.disconnected > 0 {
        TimerStatus::Disconnected
    } else if p.expired > 0 {
        TimerStatus::Expired
    } else if p.cancel_pending > 0 {
        TimerStatus::Draining
    } else if p.open > 0 {
        TimerStatus::Open
    } else if p.recorded < p.finalized {
        TimerStatus::AwaitingRecord
    } else {
        TimerStatus::Recorded
    }
}

impl Console {
    /// A live rollout authorizes audit reading even when a recipient is
    /// disconnected. It does not make the rollout effective or settle a cost.
    pub fn gpu_progress(
        &mut self,
        request: PreviewForReview<'_>,
        account: &mut QualityLedger,
        window: &GpuWindow,
        ctx: &QualityContext<'_>,
        now_ms: u64,
    ) -> Result<GpuView, AccessError> {
        if ctx.now_ms != now_ms {
            return Err(AccessError::Denied);
        }
        let rollout = self.rollout_status(request, now_ms)?;
        let (scope, stored) = self.reviewed_run(request, account, ctx, now_ms)?;
        let p = account
            .gpu_progress(ctx, window)
            .map_err(|_| AccessError::Denied)?;
        stored.ledger_source = Some(account.source());
        Ok(GpuView {
            scope: scope.clone(),
            generation: request.generation,
            status: status(&p),
            observed_at_ms: now_ms,
            valid_until_ms: rollout.valid_until_ms.min(p.valid_until_ms),
            unregistered: p.unregistered,
            open: p.open,
            disconnected: p.disconnected,
            expired: p.expired,
            cancel_pending: p.cancel_pending,
            finalized: p.finalized,
            recorded: p.recorded,
            reserved_ms: p.reserved_ms,
            observed_ms: p.observed_ms,
            held_ms: p.held_ms,
            returned_ms: p.returned_ms,
            recorded_ms: p.recorded_ms,
            execution_allowed: false,
        })
    }
}
