//! Show redacted launch evidence separately from the engine report.
use crate::{
    access::{Diagnosis, Runtime},
    input::{Inputs, Instance, Template},
};
use serde_json::{Value, json};
use tachy_infer_contracts::preparation::model::Layout;

pub fn facts(l: &Layout) -> Value {
    let short = |s: &str| tachy_contract_ref::is_sha256(s).then(|| s[..12].to_owned());
    json!({
        "revision":short(&l.revision), "tokenizer":short(&l.tokenizer),
        "layout":short(&l.layout),
        "weights":l.weights, "compute":l.compute, "kv":l.kv, "backend":l.backend,
        "tp":l.tp, "pp":l.pp, "dp":l.dp, "ep":l.ep, "page_tokens":l.page_tokens,
        "index_topk":l.index_topk, "layer_ends":(l.layer_ends.len()<=32).then_some(&l.layer_ends),
        "exact":l.exact
    })
}

impl Inputs {
    pub fn required_layout(
        &self,
        i: &Instance,
        template: &Template,
        observed: Option<&Runtime>,
        diag: &mut Diagnosis,
    ) -> Option<Value> {
        let Some(row) = self.requirements.get(&i.id) else {
            diag.reasons.push("requirements_missing");
            return None;
        };
        let req = &row.data;
        let expected = &req.layout;
        let precision = template.precision();
        let issues = expected.issues(precision.unwrap_or(None));
        if precision.is_err() || !issues.is_empty() || (expected.tp, expected.pp) != (i.tp, i.pp) {
            diag.reasons.push("requirements_invalid");
        }
        if self.deployments.get(&i.id).is_some_and(|d| {
            (d.data.deployment, &d.data.layout) != (req.deployment, &expected.layout)
        }) {
            diag.reasons.push("requirements_deployment");
        }
        let differences = observed.map(|r| {
            req.compare(
                &r.layout,
                r.deployment,
                self.clock.now,
                precision.unwrap_or(None),
            )
        });
        if differences.as_ref().is_some_and(|diff| !diff.is_empty()) {
            diag.reasons.push("requirements_mismatch");
        }
        Some(
            json!({"at":row.at, "deployment":req.deployment, "valid_until_ms":req.valid_until_ms,
            "expected":facts(expected),"issues":issues,"differences":differences}),
        )
    }
}
