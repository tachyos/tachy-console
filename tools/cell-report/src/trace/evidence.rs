//! Independently compare the optional prefix consultation, Warp's actual
//! reads and the framework's final counters. Never manufacture a missing rank.
use super::{Attempt, Final, Identity, Inputs, Layout, Prefix, RankUse, Review, Runtime};
use serde::Deserialize;
use serde_json::{Value, json};
use tachy_infer_contracts::usage::consumption::{Boundary, Evaluated, State, explain};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lookup {
    source: String,
    scope: Identity,
    prefix: Prefix,
    observed_at_ms: u64,
    states: Vec<State>,
}

impl Lookup {
    pub(super) fn valid(&self, a: &Attempt, at: u64) -> bool {
        self.source == "connector_exact_prefix"
            && self.scope == a.scope
            && self.prefix == a.prefix
            && (a.opened_ms..=at).contains(&self.observed_at_ms)
            && self.states.len() <= 320
            && self
                .states
                .iter()
                .map(|s| s.checkpoints.len())
                .sum::<usize>()
                <= 65_536
    }
}

pub(super) struct Evidence {
    pub proof: Value,
    pub ranks: Vec<Value>,
    pub permitted: Option<Boundary>,
    pub counts: Result<Vec<RankUse>, &'static str>,
}

impl Attempt {
    fn rank_result(
        &self,
        rank: u16,
        c: &Inputs,
        at: u64,
        r: &Runtime,
        review: &Review,
    ) -> Result<(&Final, Option<Evaluated>), &'static str> {
        let f = self
            .callback
            .as_ref()
            .and_then(|v| v.ranks.iter().find(|f| f.counts.rank == rank))
            .ok_or("usage_missing")?;
        let w = r.worker(rank).ok_or("rank_missing")?;
        if !c.clock.current(f.observed_at_ms, at)
            || w.peer.environment != f.environment
            || w.peer.process != f.process
        {
            return Err("callback_stale");
        }
        if f.counts.external_consumed > 0
            && (self.cancelled_ms.is_some_and(|v| v <= f.observed_at_ms)
                || !review
                    .last_read
                    .get(&rank)
                    .is_some_and(|&t| t <= f.observed_at_ms))
        {
            return Err("usage_order");
        }
        let n = f.counts;
        if n.external_consumed > self.prefix.input - self.prefix.local_end
            || n.external_skipped.is_some_and(|v| v > n.external_consumed)
            || n.prefill
                .is_some_and(|v| v > self.prefix.input - self.prefix.local_end)
        {
            return Err("usage_invalid");
        }
        let intervals = f
            .forward
            .as_ref()
            .map(|v| v.check(self.prefix, n))
            .transpose()
            .map_err(|_| "forward_invalid")?;
        Ok((f, intervals))
    }

    pub(super) fn evidence(
        &self,
        c: &Inputs,
        at: u64,
        r: &Runtime,
        plan: &Layout,
        review: &Review,
    ) -> Evidence {
        let mut permitted = None;
        let mut proof = Value::Null;
        if let Some(lookup) = &self.lookup {
            let seen = lookup.observed_at_ms;
            if !c.clock.current(seen, at)
                || self
                    .receipts
                    .iter()
                    .any(|tx| tx.transfer.read_ms.is_some_and(|read| read < seen))
            {
                proof = json!({"at":seen,"error":"lookup_window"});
            } else if let Ok((b, summary)) = explain(plan, self.prefix, &lookup.states) {
                proof = json!({"at":seen,"summary":summary,"targets":lookup.states.len()});
                permitted = Some(b);
            } else {
                proof = json!({"at":seen,"error":"lookup_invalid"});
            }
        }
        let mut ranks = vec![];
        let mut verified = Vec::new();
        for worker in &plan.ranks {
            let rank = worker.rank;
            let row = self.rank_result(rank, c, at, r, review);
            let value = row.as_ref().ok();
            ranks.push(json!({"rank":rank,"error":row.as_ref().err(),
                "at":value.map(|(s,_)|s.observed_at_ms),
                "forward":value.and_then(|(_,v)|v.as_ref()),
                "last_read":review.last_read.get(&rank),
                "observed":value.map(|(s,_)|s.counts)}));
            verified.push(row.map(|(f, _)| f.counts));
        }
        let counts = if self
            .callback
            .as_ref()
            .is_some_and(|v| v.ranks.len() > plan.ranks.len())
        {
            Err("usage_invalid")
        } else {
            verified.into_iter().collect()
        };
        Evidence {
            proof,
            permitted,
            ranks,
            counts,
        }
    }
}
