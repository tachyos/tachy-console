//! Explicit local samples. Run identities, process-owned ledgers and usages
//! are independent per project. This path has no import, edit or write API.
use super::{AccessError, Console, QualityView, Scope, Session, render};
use loom_core::{
    Admission, Cell, ProfileRef, ResourceUsage, RootBudget, Run, RunKind, RunState,
    facts::quality::{
        AttemptOutcome, AttemptUsage, Publication, QualityContext, QualityLedger, QualityResult,
        QualityVerdict,
    },
};
use std::collections::HashMap;
use tachy_contract_ref::canonical_digest;

const SESSION_MS: u64 = 900_000;
const OWNER: &str = "service:synthetic-quality";
const REVOCATION: u64 = 1;
const RULE: &str = "fixture:quality-rule-r1";

pub(in crate::tenancy) struct Examples {
    domains: HashMap<Scope, [Example; 2]>,
    since: u64,
}
struct Example {
    cell: Cell,
    run_id: &'static str,
    intent: String,
    ledger: QualityLedger,
}

fn admission<'a>(scope: &'a Scope, intent: &'a str, since: u64) -> Admission<'a> {
    Admission {
        scope: scope.as_ref(),
        principal: OWNER,
        intent_digest: intent,
        not_before_ms: since,
        expires_at_ms: since.saturating_add(SESSION_MS),
        revocation_epoch: REVOCATION,
    }
}

#[derive(Clone, Copy)]
enum Evaluation {
    Pending,
    Qualified,
    Withdrawn,
}
impl Example {
    fn new(
        scope: &Scope,
        kind: RunKind,
        evaluation: Evaluation,
        now: u64,
    ) -> Result<Self, AccessError> {
        let run_id = if kind == RunKind::Inference {
            "sample-token"
        } else {
            "sample-agent"
        };
        let scope_digest = scope.digest().map_err(|_| AccessError::Denied)?;
        let digest = |label: &[u8]| {
            canonical_digest(
                "console/quality-fixture/v1",
                &[scope_digest.as_bytes(), run_id.as_bytes(), label],
            )
            .map_err(|_| AccessError::Denied)
        };
        let intent = digest(b"read-only")?;
        let auth = admission(scope, &intent, now);
        let mut cell = Cell::new("synthetic-loom");
        let run = Run::new(
            run_id,
            kind.clone(),
            scope.tenant_id.as_str(),
            ProfileRef {
                id: "fixture:profile".into(),
                revision: "r1".into(),
            },
            run_id,
            RootBudget {
                gpu_seconds: 1.0,
                max_children: 0,
                max_inflight_tools: 1,
                max_event_bytes: 4096,
                max_state_bytes: 4096,
            },
        );
        let denied = |_| AccessError::Denied;
        cell.submit_scoped(run, &auth, REVOCATION, now)
            .map_err(denied)?;
        for state in [RunState::Queued, RunState::Active] {
            cell.transition_scoped(run_id, 0, state, &auth, REVOCATION, now)
                .map_err(denied)?;
        }
        let ctx = QualityContext {
            cell: &cell,
            auth: &auth,
            current_revocation_epoch: REVOCATION,
            now_ms: now,
            run_id,
        };
        let mut ledger = QualityLedger::new(4).map_err(denied)?;
        let attempt =
            |number, completion_id, execution_digest, resource_usage, outcome| AttemptUsage {
                scope: auth.scope,
                run_id,
                run_epoch: 0,
                revocation_epoch: REVOCATION,
                attempt: number,
                completion_id,
                execution_digest,
                resource_usage,
                outcome,
            };
        let previous = digest(b"previous-attempt")?;
        let failed = attempt(
            1,
            "first",
            &previous,
            ResourceUsage {
                cpu_millis: 4,
                gpu_millis: 3,
                network_bytes: 1024,
                ..Default::default()
            },
            if kind == RunKind::Inference {
                AttemptOutcome::Rejected
            } else {
                AttemptOutcome::Canceled
            },
        );
        ledger.record(&ctx, &failed).map_err(denied)?;
        let execution = digest(b"execution")?;
        let output = digest(b"output")?;
        let verification = canonical_digest(
            "infer/result/v1",
            &[execution.as_bytes(), output.as_bytes()],
        )
        .map_err(|_| AccessError::Denied)?;
        let publication = Publication {
            output_digest: &output,
            verification_digest: &verification,
            draft_digest: None,
            rule_revision: RULE,
            accepted_output_units: if kind == RunKind::Inference { 24 } else { 0 },
        };
        let usage = ResourceUsage {
            cpu_millis: 12,
            gpu_millis: if kind == RunKind::Inference { 15 } else { 7 },
            hbm_bytes: 4096,
            dram_bytes: 8192,
            network_bytes: 2048,
            nvme_bytes: 512,
        };
        let published = attempt(
            2,
            "final",
            &execution,
            usage,
            AttemptOutcome::Published(publication),
        );
        ledger.record(&ctx, &published).map_err(denied)?;
        if !matches!(evaluation, Evaluation::Pending) {
            let subject = published.subject_digest().map_err(denied)?;
            let result = QualityResult {
                run_epoch: 0,
                attempt: 2,
                subject_digest: &subject,
                output_digest: &output,
                draft_digest: None,
                rule_revision: RULE,
                revision: 1,
                verdict: QualityVerdict::Qualified,
            };
            ledger.evaluate(&ctx, &result).map_err(denied)?;
            if matches!(evaluation, Evaluation::Withdrawn) {
                ledger
                    .evaluate(
                        &ctx,
                        &QualityResult {
                            revision: 2,
                            verdict: QualityVerdict::Withdrawn,
                            ..result
                        },
                    )
                    .map_err(denied)?;
            }
        }
        for state in [RunState::Completing, RunState::Succeeded] {
            cell.transition_scoped(run_id, 0, state, &auth, REVOCATION, now)
                .map_err(denied)?;
        }
        Ok(Self {
            cell,
            run_id,
            intent,
            ledger,
        })
    }
}

impl Console {
    /// Called once at explicit local-preview bootstrap. This only creates
    /// deterministic in-memory examples; it grants no read or run authority.
    pub fn install_quality_examples(&mut self, now: u64) -> Result<(), AccessError> {
        if self.examples.is_some() || now != self.views.observed_at_ms {
            return Err(AccessError::Denied);
        }
        use Evaluation::*;
        let mut domains = HashMap::new();
        for scope in self.directory.scope_catalog() {
            let (token, agent) = match (
                scope.tenant_id.as_str(),
                scope.project_id.as_str(),
                scope.isolation_domain.as_str(),
                scope.policy_revision.as_str(),
            ) {
                ("tenant-a", "campus", "campus-retrieval", "policy-17") => (Qualified, Pending),
                ("tenant-a", "archive", "archive-private", "policy-17") => (Withdrawn, Qualified),
                ("tenant-b", "campus", "campus-retrieval", "policy-17") => (Pending, Withdrawn),
                _ => return Err(AccessError::Denied),
            };
            domains.insert(
                scope.clone(),
                [
                    Example::new(scope, RunKind::Inference, token, now)?,
                    Example::new(scope, RunKind::Agent, agent, now)?,
                ],
            );
        }
        self.examples = Some(Examples {
            domains,
            since: now,
        });
        Ok(())
    }

    pub fn quality_overview(
        &mut self,
        s: &Session,
        generation: u64,
        now: u64,
    ) -> Result<Vec<QualityView>, AccessError> {
        let (scope, end) = self.quality_scope(s, generation, now)?;
        let examples = self.examples.as_mut().ok_or(AccessError::Denied)?;
        let partition = examples.domains.get_mut(scope).ok_or(AccessError::Denied)?;
        partition
            .iter_mut()
            .map(|example| {
                let auth = admission(scope, &example.intent, examples.since);
                let ctx = QualityContext {
                    cell: &example.cell,
                    auth: &auth,
                    current_revocation_epoch: REVOCATION,
                    now_ms: now,
                    run_id: example.run_id,
                };
                let snapshot = example
                    .ledger
                    .project(&ctx)
                    .map_err(|_| AccessError::Denied)?;
                render(
                    scope,
                    generation,
                    &ctx,
                    &snapshot,
                    end.min(auth.expires_at_ms),
                )
            })
            .collect()
    }
}
