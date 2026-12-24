//! Only a replay of the bounded offer set from an authorized window.
//! A local estimate must have no wait for external state.
use crate::{
    access::Diagnosis,
    input::{Inputs, positive, stamp},
};
use loom_core::deployment::replicas::{Comparison, Estimate, Excluded, Offer, Path, compare};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nomination {
    pub instance: String,
    deployment: u64,
    authorized: bool,
    observed_at_ms: u64,
    valid_until_ms: u64,
    path: Path,
    visible: bool,
    estimate: Estimate,
    local: Option<Estimate>,
}
impl Nomination {
    pub fn valid(&self, opened: u64) -> bool {
        let bounded = |e: &Estimate| {
            e.prefill_ms <= 86_400_000
                && e.visible_ms <= 86_400_000
                && e.decode.is_none_or(|d| {
                    d.decode_ms <= 86_400_000 && d.work_ms <= 86_400_000 && d.tail_ms <= 86_400_000
                })
        };
        positive(self.deployment)
            && stamp(self.observed_at_ms, opened)
            && positive(self.valid_until_ms)
            && bounded(&self.estimate)
            && self
                .local
                .as_ref()
                .is_none_or(|e| bounded(e) && e.visible_ms == 0)
            && (self.path != Path::Local || self.estimate.visible_ms == 0)
    }
}
impl Inputs {
    pub fn route(&self, offers: &[Nomination], diag: &[Diagnosis], model: &str) -> Value {
        if offers.is_empty() {
            return Value::Null;
        }
        let mut names = vec![];
        let mut candidates = vec![];
        for n in offers {
            let known = self
                .plan
                .instances
                .iter()
                .position(|i| i.id == n.instance && i.model == model);
            let auth = n.authorized && known.is_some();
            let deploy = self.deployments.get(&n.instance);
            let ready = known.map(|i| &diag[i]);
            let excluded = if !auth {
                Some(Excluded::Authorization)
            } else if !self.clock.current(n.observed_at_ms, self.clock.now) {
                Some(Excluded::Stale)
            } else if !self.clock.before(n.valid_until_ms) {
                Some(Excluded::Expired)
            } else if !ready.is_some_and(|r| r.local_ready)
                || !deploy.is_some_and(|d| d.data.deployment == n.deployment)
            {
                Some(Excluded::Inactive)
            } else if !deploy.is_some_and(|d| d.data.slots_free.is_some_and(|s| s > 0)) {
                Some(Excluded::NoSlot)
            } else {
                None
            };
            names.push(auth.then_some(&n.instance));
            candidates.push(Offer {
                path: n.path,
                visible: n.visible && ready.is_some_and(|r| r.targets_ready),
                estimate: n.estimate,
                local: n.local,
                excluded,
            });
        }
        let Ok(report) = compare(&candidates) else {
            return Value::Null;
        };
        projection(&names, &candidates, &report)
    }

    /// Validate the *historical* decision against the stage observer's
    /// original eligibility reasons. Current slots belong only to route().
    pub fn replay(
        &self,
        offers: &[Nomination],
        before: &[Option<Excluded>],
        report: &Comparison,
        target: (&str, &str, u64, Path),
        opened: u64,
    ) -> Option<Value> {
        let (model, key, generation, path) = target;
        if offers.len() != before.len() {
            return None;
        }
        let mut names = vec![];
        let mut candidates = vec![];
        for (n, &excluded) in offers.iter().zip(before) {
            let allowed = n.authorized
                && self
                    .plan
                    .instances
                    .iter()
                    .any(|i| i.id == n.instance && i.model == model);
            let expected = if !allowed {
                Some(Excluded::Authorization)
            } else if opened.saturating_sub(n.observed_at_ms) > 60_000 {
                Some(Excluded::Stale)
            } else if n.valid_until_ms <= opened {
                Some(Excluded::Expired)
            } else {
                None
            };
            if expected.is_some() && expected != excluded {
                return None;
            }
            names.push(allowed.then_some(&n.instance));
            candidates.push(Offer {
                path: n.path,
                visible: n.visible,
                estimate: n.estimate,
                local: n.local,
                excluded,
            });
        }
        report.recheck(&candidates).ok()?;
        let pick = report.selected?;
        let chosen = offers.get(pick)?;
        if chosen.instance != key || chosen.deployment != generation || !chosen.authorized {
            return None;
        }
        let row = report.rows.get(pick)?;
        if path
            != if row.fallback {
                Path::Local
            } else {
                chosen.path
            }
        {
            return None;
        }
        let mut out = projection(&names, &candidates, report);
        out["at"] = json!(opened);
        out["predicted_ms"] = json!(row.first_ms);
        let shadow = report
            .shadow
            .and_then(|i| report.rows.get(i))
            .and_then(|r| r.first_ms);
        out["shadow_gap_ms"] = json!(row.first_ms.zip(shadow).and_then(|(p, s)| p.checked_sub(s)));
        Some(out)
    }
}

fn projection(names: &[Option<&String>], candidates: &[Offer], report: &Comparison) -> Value {
    let rows:Vec<_>=report.rows.iter().map(|r|{
            let offer=&candidates[r.index];
            let estimate=if r.excluded.is_some(){None}else if r.fallback{offer.local}else{Some(offer.estimate)};
            json!({"instance":names[r.index],"excluded":r.excluded,"fallback":r.fallback,"estimate":estimate,
                "start_ms":r.start_ms,"first_ms":r.first_ms})
        }).collect();
    json!({"rows":rows,"by_start":report.selected.and_then(|i|names[i]),
            "by_first":report.shadow.and_then(|i|names[i]),"eligible":report.eligible,"shadow_only":true})
}
