//! Charge the entire trace to one serial wire, including every fallback.
//! A reported start always comes from the guarded Host dispatch.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Request {
    TokenBatch(Batch),
    TokenExpand(Batch),
}

#[derive(Default, Serialize)]
pub(super) struct Expansion {
    pub(super) groups: usize,
    pub(super) planned_shards: usize,
    pub(super) reference_shards: usize,
    pub(super) matched: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Batch {
    case: Case,
    gap_ms: u64,
    lead_ms: u64,
    wire_kib_ms: u64,
    held_kib: u64,
    root_kib: u64,
    target_ms: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Strategy {
    Demand,
    Once,
    Queued,
}

impl Request {
    pub(crate) fn run(self) -> Checked<Value> {
        let (b, expand) = match self {
            Self::TokenBatch(b) => (b, false),
            Self::TokenExpand(b) => (b, true),
        };
        if matches!(b.case, Case::Gap | Case::Cut)
            || !(1..=120).contains(&b.gap_ms)
            || !(1..=160).contains(&b.lead_ms)
            || !(1..=4).contains(&b.wire_kib_ms)
            || b.held_kib > 112
            || b.root_kib > 384
            || !(1..=1600).contains(&b.target_ms)
        {
            return Err("input");
        }
        let p = Inputs {
            case: b.case,
            gap_ms: b.gap_ms,
            lead_ms: b.lead_ms,
            net_kib_ms: b.wire_kib_ms,
            held_kib: b.held_kib,
            root_kib: b.root_kib,
            price_fen_gib: None,
        };
        let path = |s| run(&p, Mode::Batch(s, b.target_ms, expand));
        let demand = path(Strategy::Demand)?;
        let once = path(Strategy::Once)?;
        let queued = path(Strategy::Queued)?;
        let comparable = (0..N).all(|j| {
            let expected = &demand["rows"][j]["handoff"];
            [&demand, &once, &queued].iter().all(|report| {
                let h = &report["rows"][j]["handoff"];
                h["start_ms"].is_u64()
                    && h["input_tokens"] == expected["input_tokens"]
                    && h["tokens"] == expected["tokens"]
            })
        });
        Ok(json!({
            "schema":if expand{"tachy.token.expand.v1"}else{"tachy.token.batch.v1"},
            "source":if expand{"host-expand"}else{"host-batch"},"inputs":b,
            "synthetic":true,"resource_lease":false,"execution_allowed":false,
            "comparable":comparable,"demand":demand,"once":once,"queued":queued
        }))
    }
}

impl Run<'_> {
    pub(super) fn wire_ms(&self) -> u64 {
        FILL.div_ceil(self.p.net_kib_ms * KIB)
    }

    pub(super) fn batch_result(&self, hands: &[&Handoff], target: u64) -> Checked<Value> {
        require(hands.len() == N, "missing_phase")?;
        let mut rows = Vec::with_capacity(N);
        let mut times = Vec::with_capacity(N);
        let mut spans = Vec::with_capacity(N);
        let mut prepaid = 0;
        for (r, h) in self.rows.iter().zip(hands) {
            let gate = r.arrival_ms + self.p.lead_ms;
            let route = if h.admit_ms < gate {
                prepaid += 1;
                "prefetch"
            } else {
                "demand"
            };
            let end = h.admit_ms + self.wire_ms();
            require(
                h.admit_ms >= r.arrival_ms
                    && h.slot_ms == gate.max(h.admit_ms)
                    && h.release_ms >= end
                    && h.release_ms >= h.predicted_ms,
                "wire",
            )?;
            spans.push((h.admit_ms, end));
            if let Some(at) = h.start_ms {
                require(at >= end.max(gate), "early_start")?;
                times.push(at - r.arrival_ms);
            }
            rows.push(json!({
                "phase":r.phase,"arrival_ms":r.arrival_ms,"gate_ms":gate,"wire_end_ms":end,
                "outcome":r.outcome,"route":route,"handoff":h
            }));
        }
        spans.sort_unstable();
        require(spans.windows(2).all(|p| p[0].1 <= p[1].0), "wire_overlap")?;
        let complete = times.len() == N;
        let worst = times.iter().max().filter(|_| complete);
        let last = hands
            .iter()
            .filter_map(|h| h.start_ms)
            .max()
            .filter(|_| complete);
        Ok(json!({"rows":rows,"totals":{
            "starts":times.len(),"met":times.iter().filter(|&&v|v<=target).count(),
            "prefetch":prepaid,"demand":N-prepaid,"charged_kib":self.groups.prefetched_bytes(ALPHA)/KIB,
            "copy_kib":hands.iter().map(|h| h.copy_kib).sum::<u64>(),
            "unread_kib":hands.iter().map(|h| h.unread_kib).sum::<u64>(),
            "readers":hands.iter().map(|h| h.readers).sum::<usize>(),
            "input_tokens":hands.iter().map(|h| h.input_tokens).sum::<u64>(),
            "output_tokens":hands.iter().map(|h| h.tokens.len()).sum::<usize>(),
            "worst_start_ms":worst,"last_start_ms":last,"end_ms":self.now,
            "wire_ms":spans.iter().map(|(a,b)|b-a).sum::<u64>(),
            "peak_held_kib":self.peak/KIB,"final_held_kib":self.link.held_bytes()/KIB
        }}))
    }
}
