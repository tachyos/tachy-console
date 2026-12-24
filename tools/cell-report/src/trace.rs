//! Attempt-level observations are visible only inside the operator's exact
//! authorized revision. Nothing here is added to public metrics.
mod evidence;
use crate::{
    access::{Diagnosis, Runtime},
    input::*,
    receipts::{Overlaps, Receipt, Review},
    routing::Nomination,
};
use loom_core::deployment::replicas::{Comparison, Excluded, Path};
use serde::Deserialize;
use serde_json::{Value, json};
use tachy_infer_contracts::{
    preparation::model::Plan as Layout,
    usage::consumption::{Forward, Prefix, RankUse, ResultCounts, confirm_local},
};

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Identity {
    cluster: String,
    domain: String,
    generation: u64,
    tenant: String,
    project: String,
    run: String,
    attempt: u64,
    instance: String,
    deployment: u64,
    layout: String,
    model: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Final {
    observed_at_ms: u64,
    environment: u64,
    process: u64,
    counts: RankUse,
    forward: Option<Forward>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Callback {
    source: String,
    scope: Identity,
    prefix: Prefix,
    ranks: Vec<Final>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Client {
    source: String,
    sent_ms: u64,
    first_generated_ms: u64,
    last_generated_ms: u64,
    delivered: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Origin {
    instance: String,
    deployment: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptAtDispatch {
    source: String,
    scope: Identity,
    observed_at_ms: u64,
    before: Vec<Option<Excluded>>,
    result: Comparison,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    scope: Identity,
    pub opened_ms: u64,
    pub cancelled_ms: Option<u64>,
    origin: Option<Origin>,
    path: Path,
    pub prefix: Prefix,
    pub receipts: Vec<Receipt>,
    lookup: Option<evidence::Lookup>,
    callback: Option<Callback>,
    client: Option<Client>,
    offers: Vec<Nomination>,
    dispatch: Option<ReceiptAtDispatch>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    issuer: String,
    revision: u64,
    operations_at_ms: u64,
    attempts: Vec<Attempt>,
}

impl Window {
    pub fn valid(&self, at: u64, p: &Plan) -> bool {
        positive(self.revision)
            && stamp(self.operations_at_ms, at)
            && self.attempts.len() <= 128
            && unique(
                self.attempts
                    .iter()
                    .map(|a| (&a.scope.run, a.scope.attempt)),
            )
            && unique(
                self.attempts
                    .iter()
                    .filter(|a| a.client.is_some())
                    .map(|a| &a.scope.run),
            )
            && unique(
                self.attempts
                    .iter()
                    .flat_map(|a| a.receipts.iter().map(|r| r.id)),
            )
            && self
                .attempts
                .iter()
                .map(|a| a.receipts.len())
                .sum::<usize>()
                <= 4096
            && self
                .attempts
                .iter()
                .flat_map(|a| &a.receipts)
                .try_fold(0_u64, |n, t| n.checked_add(t.transfer.bytes_expected))
                .is_some_and(|n| n < (1 << 53))
            && self.attempts.iter().all(|a| a.valid(at, p))
    }
}

impl Attempt {
    pub(crate) fn runtime_key(&self) -> (&str, u64, &str) {
        (
            &self.scope.instance,
            self.scope.deployment,
            &self.scope.layout,
        )
    }

    pub(crate) fn local(&self) -> bool {
        self.path == Path::Local
    }

    fn valid(&self, at: u64, p: &Plan) -> bool {
        let s = &self.scope;
        let x = self.prefix;
        let matches = |id: &str| p.instances.iter().any(|i| i.id == id && i.model == s.model);
        s.cluster == p.cluster
            && s.domain == p.domain
            && s.generation == p.generation
            && positive(s.attempt)
            && positive(s.deployment)
            && matches(&s.instance)
            && tachy_contract_ref::is_sha256(&s.layout)
            && stamp(self.opened_ms, at)
            && self
                .cancelled_ms
                .is_none_or(|v| v >= self.opened_ms && v <= at)
            && self.origin.as_ref().is_none_or(|o| {
                positive(o.deployment) && matches(&o.instance) && o.instance != s.instance
            })
            && (self.path != Path::Local || (self.origin.is_none() && self.receipts.is_empty()))
            && (1..=1_048_576).contains(&x.input)
            && (1..=1_048_576).contains(&x.block)
            && x.local_end < x.input
            && x.local_end.is_multiple_of(x.block)
            && (x.local_end..=x.input).contains(&x.private_from)
            && (x.local_end..=x.input).contains(&x.candidate_end)
            && self.receipts.iter().all(|r| r.valid(self, p, at))
            && self.dispatch.as_ref().is_none_or(|d| {
                d.source == "loom_dispatch"
                    && d.scope == *s
                    && d.observed_at_ms == self.opened_ms
                    && d.before.len() <= 8
                    && d.result.rows.len() <= 8
            })
            && self.offers.len() <= 8
            && unique(self.offers.iter().map(|o| &o.instance))
            && self.offers.iter().all(|o| o.valid(self.opened_ms))
            && self
                .lookup
                .as_ref()
                .is_none_or(|l| self.path != Path::Local && l.valid(self, at))
            && self.callback.as_ref().is_none_or(|v| {
                v.source == "infer_rank_final"
                    && v.scope == *s
                    && v.prefix == x
                    && v.ranks.len() <= 32
                    && unique(v.ranks.iter().map(|f| f.counts.rank))
                    && v.ranks.iter().all(|f| {
                        f.forward.as_ref().is_none_or(|v| v.chunks.len() <= 2048)
                            && f.observed_at_ms >= self.opened_ms
                            && f.observed_at_ms <= at
                            && positive(f.environment)
                            && positive(f.process)
                    })
            })
            && self.client.as_ref().is_none_or(|c| {
                self.cancelled_ms.is_none()
                    && c.source == "client_generated"
                    && stamp(c.sent_ms, self.opened_ms)
                    && c.first_generated_ms >= self.opened_ms
                    && c.last_generated_ms >= c.first_generated_ms
                    && c.last_generated_ms <= at
                    && positive(c.delivered)
                    && (c.delivered > 1 || c.first_generated_ms == c.last_generated_ms)
            })
    }

    fn client(&self, run: &Run) -> Option<Value> {
        let c = self.client.as_ref()?;
        if run.state != "succeeded"
            || run.instance.as_ref() != Some(&self.scope.instance)
            || run.delivered_tokens != Some(c.delivered)
            || c.sent_ms > run.submitted_ms
            || run.first_token_ms.is_some_and(|v| v > c.first_generated_ms)
            // Final protocol metadata can arrive after the last generated token.
            || run.finished_ms.is_none()
        {
            return None;
        }
        let span = c.last_generated_ms - c.first_generated_ms;
        let tpot = (c.delivered > 1).then(|| span as f64 / (c.delivered - 1) as f64);
        let tps =
            (c.delivered > 1 && span > 0).then(|| (c.delivered - 1) as f64 * 1000.0 / span as f64);
        Some(
            json!({"ttft_ms":c.first_generated_ms-c.sent_ms,"tpot_ms":tpot,"decode_tps":tps,
            "output":run.output_tokens,"delivered":c.delivered,"qualified":run.qualified_tokens}),
        )
    }

    fn confirm(
        &self,
        evidence: &evidence::Evidence,
        layout: &Layout,
        review: &Review,
        targets_ready: bool,
    ) -> Result<ResultCounts, &'static str> {
        let rows = evidence.counts.as_deref().map_err(|&err| err)?;
        let positive = rows.iter().any(|u| u.external_consumed > 0);
        if !positive && self.path != Path::Handoff {
            return confirm_local(layout, self.prefix, rows).map_err(|_| "usage_invalid");
        }
        if !targets_ready || review.conflict {
            return Err("target_unverified");
        }
        if self.path == Path::Handoff
            && (!positive
                || self.origin.is_none()
                || rows.iter().any(|row| {
                    row.external_consumed != self.prefix.candidate_end - self.prefix.local_end
                }))
        {
            return Err("handoff_missing");
        }
        evidence
            .permitted
            .as_ref()
            .ok_or("lookup_unknown")?
            .confirm(rows)
            .map_err(|_| "lookup_conflict")?;
        review
            .boundary
            .as_ref()
            .ok_or("receipt_missing")?
            .confirm(rows)
            .map_err(|_| "usage_invalid")
    }
}

impl Inputs {
    fn attempt(
        &self,
        at: u64,
        a: &Attempt,
        run: &Run,
        diag: &[Diagnosis],
        overlaps: &Overlaps,
    ) -> Result<Value, &'static str> {
        let s = &a.scope;
        let index = self
            .plan
            .instances
            .iter()
            .position(|i| i.id == s.instance)
            .ok_or("instance_missing")?;
        let current = &diag[index];
        let r = &self.engines.get(&s.instance).ok_or("runtime_missing")?.data;
        if r.deployment != s.deployment
            || r.layout.layout != s.layout
            || r.layout.page_tokens as u64 != a.prefix.block
        {
            return Err("deployment_mismatch");
        }
        let plan = r.layout.plan().map_err(|_| "model_layout")?;
        let source_ok = a.origin.as_ref().is_none_or(|o| {
            self.engines
                .get(&o.instance)
                .is_some_and(|v| v.data.deployment == o.deployment && v.data.layout == r.layout)
                && self
                    .plan
                    .instances
                    .iter()
                    .position(|i| i.id == o.instance)
                    .is_some_and(|i| diag[i].local_ready)
        });
        let review = self.review(r, &plan, a, at, overlaps);
        let evidence = a.evidence(self, at, r, &plan, &review);
        let result = if !current.local_ready {
            Err("local_unverified")
        } else {
            a.confirm(
                &evidence,
                &plan,
                &review,
                current.targets_ready && source_ok,
            )
        };
        let unused = result
            .as_ref()
            .ok()
            .filter(|_| !review.conflict && (a.local() || !a.receipts.is_empty()))
            .and_then(|counts| crate::receipts::unused_reads(a, counts.external_consumed));
        let client = a.client(run);
        let dispatch = a.dispatch.as_ref().map(|d| {
            let Some(mut row) = self.replay(
                &a.offers,
                &d.before,
                &d.result,
                (&s.model, &s.instance, s.deployment, a.path),
                a.opened_ms,
            ) else {
                return json!({"error":"dispatch_conflict"});
            };
            if let Some(c) = a.client.as_ref().filter(|_| client.is_some()) {
                row["before_ms"] = json!(a.opened_ms - c.sent_ms);
                let after = c.first_generated_ms - a.opened_ms;
                row["after_ms"] = json!(after);
                if let Some(predicted) = row["predicted_ms"].as_u64() {
                    row["delta_ms"] = json!(i128::from(after) - i128::from(predicted));
                }
            }
            row
        });
        let error = if a.client.is_some() && client.is_none() {
            Some("delivery_mismatch")
        } else if !source_ok {
            Some("source_changed")
        } else if review.conflict {
            Some("receipt_invalid")
        } else {
            result.as_ref().err().copied()
        };
        Ok(
            json!({"path":a.path,"from":a.origin.as_ref().map(|o|&o.instance),
            "to":s.instance,"deployment":s.deployment,"opened_ms":a.opened_ms,"cancelled_ms":a.cancelled_ms,
            "lookup":evidence.proof,"ranks":evidence.ranks,
            "prefix":a.prefix,"transfers":review.details,"usage":result.ok(),"client":client,"read_unused_bytes":unused,
            "dispatch":dispatch,"comparison":self.route(&a.offers,diag,&s.model),"error":error}),
        )
    }

    pub fn trace_report(&self, diag: &[Diagnosis]) -> Value {
        let Some(sample) = &self.trace else {
            return json!({"state":"missing","attempts":[]});
        };
        let window = &sample.data;
        let Some(scope) = self.operations.as_ref().filter(|op| {
            op.issuer == window.issuer
                && op.revision == window.revision
                && op.observed_at_ms == window.operations_at_ms
                && self.clock.current(op.observed_at_ms, sample.at)
        }) else {
            return json!({"state":"scope_unknown","attempts":[]});
        };
        let mut authorized = vec![];
        let mut withheld = 0;
        for a in &window.attempts {
            let s = &a.scope;
            let Some(run) = scope.runs.iter().find(|r| {
                r.id == s.run
                    && r.project == s.project
                    && r.tenant == s.tenant
                    && r.kind == "token"
                    && r.model.as_ref() == Some(&s.model)
                    && r.input_tokens == Some(a.prefix.input)
                    && r.submitted_ms <= a.opened_ms
                    && a.opened_ms <= r.finished_ms.unwrap_or(scope.observed_at_ms)
            }) else {
                withheld += 1;
                continue;
            };
            authorized.push((a, run));
        }
        let Ok(overlaps) = self.overlaps(authorized.iter().map(|p| p.0), sample.at) else {
            return json!({"state":"receipt_invalid","attempts":[]});
        };
        let mut attempts = vec![];
        for (a, run) in authorized {
            let s = &a.scope;
            let mut row = if !self.clock.current(a.opened_ms, sample.at) {
                json!({"error":"attempt_stale"})
            } else {
                self.attempt(sample.at, a, run, diag, &overlaps)
                    .unwrap_or_else(|error| json!({"error":error}))
            };
            row["run"] = json!(s.run);
            row["attempt"] = json!(s.attempt);
            row["model"] = json!(s.model);
            attempts.push(row);
        }
        json!({"state":"current","at":sample.at,"attempts":attempts,"withheld":withheld})
    }
}
