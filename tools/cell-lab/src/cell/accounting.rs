use super::*;
use tachy_infer_contracts::usage::{
    Attempt, Counts, RankReceipt, ReferenceCache, ReferenceOutput, Usage, measure,
};

const KEY: Attempt<'static> = Attempt {
    cell: "C1",
    group: "G1",
    generation: 1,
    tenant: "alpha",
    project: "alpha-one",
    run: "T001",
    epoch: 1,
    attempt: 1,
    stage: 1,
    revision: 2,
    model: MODEL,
    tokenizer: TOKENIZER,
    instance: "host-cell-1",
    ranks: 4,
};

/// Only the saved reference prefix exists before handoff. The executor
/// must recover the current prompt from all original Host readers.
pub(super) struct Reference {
    cache: ReferenceCache<'static>,
}

impl Reference {
    pub fn before(case: Case) -> Checked<Self> {
        let n = match case {
            Case::Prefix => 32,
            Case::Full => 45,
            _ => 0,
        };
        let prefix: Vec<u8> = (0..n).collect();
        let cache = ReferenceCache::prepare(&KEY, &prefix).map_err(|_| "cache")?;
        Ok(Self { cache })
    }
    pub fn execute(self, prompt: &[u8; TOKENS as usize]) -> Checked<ReferenceOutput> {
        let output = self
            .cache
            .execute(&KEY, prompt, 3)
            .map_err(|_| "reference")?;
        require(output.tokens == [87, 131, 218], "output")?;
        Ok(output)
    }
}

pub(super) fn reconcile(s: &Session, result: Option<&ReferenceOutput>) -> Checked<Usage> {
    let empty = Counts {
        logical_input: 0,
        exact_reuse: Some(0),
        prefill: Some(0),
        output: 0,
    };
    if !s.checks.ready {
        // A group that never admitted the request has no inference instance.
        // Never manufacture a fourth rank receipt after losing that process.
        require(s.starts == 0 && result.is_none(), "closed_group")?;
        return Ok(Usage {
            counts: empty,
            copied_bytes: 0,
            unread_bytes: 0,
        });
    }
    require(s.starts == u32::from(result.is_some()), "start_count")?;
    let counts = result.map(|out| out.counts).unwrap_or(empty);
    let mut rows = Vec::new();
    for m in &s.members {
        require(
            m.released && m.active && m.readers == if result.is_some() { 3 } else { 0 },
            "missing_rank",
        )?;
        let counts = if s.case == Case::Unmetered && m.node == 4 {
            Counts {
                exact_reuse: None,
                prefill: None,
                ..counts
            }
        } else {
            counts
        };
        rows.push(RankReceipt {
            attempt: KEY,
            rank: m.node - 1,
            counts,
            copied_bytes: m.copied_bytes,
            unread_bytes: m.unread_bytes,
        });
    }
    rows.push(rows[2]); // at-least-once reporting cannot inflate either unit
    measure(&KEY, &rows).map_err(|_| "usage")
}
