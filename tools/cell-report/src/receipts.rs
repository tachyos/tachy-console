//! Every receipt describes one disjoint physical contribution. Streams use
//! [start,end), a restore point uses start=end. No ordering assumption.
use crate::{
    access::{Channel, Runtime},
    input::{Inputs, Plan, positive},
    trace::Attempt,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tachy_infer_contracts::{
    preparation::model::{Group, Plan as Layout},
    usage::consumption::{self, Boundary, State},
};
use warp_core::member::stage::receive::audit::{
    Assessment, Excess, Hold, Reservation, Transfer, WindowError, excesses,
};
pub type Overlaps = BTreeMap<u64, Excess>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub id: u64,
    rank: u16,
    group: Group,
    start: u64,
    end: u64,
    node: String,
    owner: String,
    epoch: u64,
    ring: u64,
    port: u16,
    shard: u16,
    pub transfer: Transfer,
}
impl Receipt {
    pub fn valid(&self, a: &Attempt, p: &Plan, at: u64) -> bool {
        let x = a.prefix;
        positive(self.id)
            && positive(self.epoch)
            && positive(self.ring)
            && tachy_contract_ref::is_sha256(&self.owner)
            && p.nodes.iter().any(|n| n.id == self.node)
            && self.port > 0
            && self.rank < 32
            && self.transfer.binding.valid()
            && positive(self.transfer.bytes_expected)
            && self.transfer.reserved_ms <= at
            && self.start >= x.local_end
            && self.end <= x.candidate_end
            && self.end > x.local_end
            && self.end.is_multiple_of(x.block)
            && self.start.is_multiple_of(x.block)
            && if self.group.checkpoint() {
                self.start == self.end
            } else {
                self.start < self.end
            }
    }

    fn reconcile(
        &self,
        c: &Inputs,
        r: &Runtime,
        a: &Attempt,
        at: u64,
    ) -> Result<Assessment, &'static str> {
        let w = r.worker(self.rank).ok_or("rank_missing")?;
        let t = w.target(self.group).ok_or("group_missing")?;
        let v = &self.transfer;
        let observed = w.binding(self.group);
        let result = v
            .assess(observed, a.opened_ms, a.cancelled_ms, at)
            .map_err(|_| "receipt_invalid")?;
        // For a late completion of an old registration we retain the original
        // byte cost and release information. It cannot extend the prefix.
        if result.hold == Some(Hold::Rebound) {
            return Ok(result);
        }
        let index = c
            .plan
            .nodes
            .iter()
            .position(|n| n.id == self.node)
            .ok_or("member_unavailable")?;
        let member = c.member(index, &c.plan.nodes[index])?;
        if member.owner != self.owner || member.epoch != self.epoch {
            return Err("owner_changed");
        }
        if member.ring != self.ring || r.ring != self.ring {
            return Err("ring_epoch");
        }
        if !w.peer.links.iter().any(|l| {
            l.node == self.node
                && l.owner == self.owner
                && l.epoch == self.epoch
                && l.ring == self.ring
                && (l.port, l.shard) == (self.port, self.shard)
                && l.state == Channel::Serving
                && member.has_shard(self.port, self.shard)
                && c.clock.current(l.observed_at_ms, w.peer.observed_at_ms)
        }) {
            return Err("link_missing");
        }
        if v.expires_ms > t.expires_ms || !t.capacity.is_some_and(|n| v.bytes_expected <= n) {
            return Err("extent_unknown");
        }
        Ok(result)
    }
}

// Transfer waste and bytes actually read but not used are different counters.
// Do not prorate a partially useful compressed physical unit by token count.
pub fn unused_reads(a: &Attempt, consumed: u64) -> Option<u64> {
    let end = a.prefix.local_end.checked_add(consumed)?;
    let mut bytes = 0_u64;
    for row in &a.receipts {
        if row.transfer.read_ms.is_none() {
            continue;
        }
        let unused = if row.group.checkpoint() {
            row.end != end
        } else if row.start >= end {
            true
        } else if row.end <= end {
            false
        } else {
            return None;
        };
        if unused {
            bytes = bytes.checked_add(row.transfer.bytes_received?)?;
        }
    }
    Some(bytes)
}

#[derive(Default)]
struct Pieces {
    stream: Vec<(u64, u64)>,
    checkpoints: Vec<u64>,
}
impl Pieces {
    fn state(mut self, rank: u16, group: Group, local: u64) -> Result<State, &'static str> {
        let mut end = local;
        self.stream.sort_unstable();
        let mut prev = local;
        for (start, stop) in self.stream {
            if start < prev {
                return Err("range_overlap");
            }
            if start == end {
                end = stop;
            }
            prev = stop;
        }
        self.checkpoints.sort_unstable();
        Ok(State {
            rank,
            group,
            stream_end: (!group.checkpoint()).then_some(end),
            checkpoints: self.checkpoints,
        })
    }
}

pub struct Review {
    pub boundary: Option<Boundary>,
    pub details: Value,
    pub last_read: BTreeMap<u16, u64>,
    pub conflict: bool,
}
impl Inputs {
    /// Charge the one physical extent across all authorized attempts, including
    /// retries. Never let an unrelated tenant or obsolete registration affect it.
    pub fn overlaps<'a>(
        &self,
        attempts: impl Iterator<Item = &'a Attempt>,
        at: u64,
    ) -> Result<Overlaps, WindowError> {
        let mut extents = BTreeMap::new();
        for a in attempts {
            let (instance, deployment, layout) = a.runtime_key();
            let Some(r) = self
                .engines
                .get(instance)
                .map(|s| &s.data)
                .filter(|r| r.deployment == deployment && r.layout.layout == layout)
            else {
                continue;
            };
            for t in &a.receipts {
                let binding = t.transfer.binding;
                let Some(capacity) = r
                    .worker(t.rank)
                    .filter(|w| w.binding(t.group) == Some(binding))
                    .and_then(|w| w.target(t.group)?.capacity)
                else {
                    continue;
                };
                let entry = extents
                    .entry((instance, t.rank, t.group))
                    .or_insert_with(|| (binding, capacity, vec![]));
                entry.2.push(Reservation {
                    id: t.id,
                    transfer: &t.transfer,
                    opened_ms: a.opened_ms,
                    cancelled_ms: a.cancelled_ms,
                });
            }
        }
        let mut result = Overlaps::new();
        for (binding, capacity, items) in extents.into_values() {
            if items.len() > 1 {
                result.extend(excesses(binding, capacity, at, &items)?);
            }
        }
        Ok(result)
    }

    pub fn review(
        &self,
        r: &Runtime,
        plan: &Layout,
        a: &Attempt,
        at: u64,
        overlaps: &Overlaps,
    ) -> Review {
        let mut fragments: BTreeMap<_, Pieces> =
            plan.targets().map(|k| (k, Pieces::default())).collect();
        let mut rows = vec![];
        let mut released = 0;
        let mut visible = 0;
        let mut received = 0;
        let mut read = 0;
        let mut last_read = BTreeMap::<u16, u64>::new();
        let mut discard = Some(0_u64);
        // An empty list on an external attempt says nothing about physical bytes.
        let mut bytes = (a.local() || !a.receipts.is_empty()).then_some(0_u64);
        if bytes.is_none() {
            discard = None;
        }
        let mut conflict = false;
        for t in &a.receipts {
            let v = &t.transfer;
            let result = t.reconcile(self, r, a, at);
            let assessment = result.as_ref().ok();
            let excess = overlaps.get(&t.id);
            let error = result
                .as_ref()
                .err()
                .copied()
                .or(excess.map(|_| "reservation_overlap"));
            let use_ok = error.is_none() && assessment.is_some_and(|n| n.hold.is_none());
            released += usize::from(assessment.is_some_and(|n| n.released));
            visible += usize::from(result.is_ok() && v.visible_ms.is_some());
            received += usize::from(result.is_ok() && v.bytes_received == Some(v.bytes_expected));
            bytes = bytes.and_then(|n| n.checked_add(v.bytes_received?));
            discard = discard.and_then(|n| n.checked_add(assessment?.discarded_bytes?));
            conflict |= error.is_some();
            if use_ok {
                read += 1;
                let entry = last_read.entry(t.rank).or_default();
                *entry = (*entry).max(v.read_ms.unwrap());
                if let Some(p) = fragments.get_mut(&(t.rank, t.group)) {
                    if t.group.checkpoint() {
                        p.checkpoints.push(t.end);
                    } else {
                        p.stream.push((t.start, t.end));
                    }
                } else {
                    conflict = true;
                }
            }
            let worker = r.worker(t.rank);
            let binding = worker.and_then(|w| w.binding(t.group));
            let capacity = worker.and_then(|w| w.target(t.group)?.capacity);
            rows.push(json!({"binding":v.binding,"current_binding":binding,"capacity":capacity,
                "excess":excess,"expires":v.expires_ms,"ring":t.ring,
                "id":t.id,"rank":t.rank,"group":t.group,"node":t.node,"epoch":t.epoch,
                "port":t.port,"shard":t.shard,"start":t.start,"end":t.end,"bytes":v.bytes_received,
                "expected":v.bytes_expected,"reserved":v.reserved_ms,"received":v.received_ms,
                "visible":v.visible_ms,"read":v.read_ms,"last":v.last_reader_ms,"terminal":v.terminal_ms,
                "stopped":v.stopped_ms,"release":v.release.map(|s|s.at_ms),"assessment":assessment,"error":error}));
        }
        let states: Result<Vec<_>, _> = fragments
            .into_iter()
            .map(|((rank, group), p)| p.state(rank, group, a.prefix.local_end))
            .collect();
        let boundary = if conflict || rows.is_empty() {
            None
        } else {
            let b = states
                .ok()
                .and_then(|v| consumption::assess(plan, a.prefix, &v).ok());
            conflict |= b.is_none();
            b
        };
        let measured = a.local() || !rows.is_empty();
        let details = json!({"rows":rows,"reserved":measured.then_some(rows.len()),
            "received":measured.then_some(received),"visible":measured.then_some(visible),
            "read":measured.then_some(read),"released":measured.then_some(released),"bytes":bytes,"discarded":discard,
            "contiguous_end":boundary.as_ref().map(Boundary::end),"conflict":conflict});
        Review {
            boundary,
            details,
            last_read,
            conflict,
        }
    }
}
