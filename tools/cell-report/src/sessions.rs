//! Count only independently bound local claims, once per scheduler/worker
//! and endpoint. Other clients can increase a shard count. A smaller number
//! at an asynchronous sample is a discrepancy, not evidence of disconnection.
use crate::{
    access::{Channel, Link, Peer},
    input::Inputs,
    members::{Member, Shard},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub type Counts = BTreeMap<String, BTreeMap<(u16, u16), u32>>;

impl Inputs {
    pub fn count_links(&self) -> Counts {
        let mut counts = Counts::new();
        for i in &self.plan.instances {
            let Some(frame) = self.engines.get(&i.id) else {
                continue;
            };
            let r = &frame.data;
            if !self.deployments.get(&i.id).is_some_and(|d| {
                d.data.deployment == r.deployment && d.data.layout == r.layout.layout
            }) {
                continue;
            }
            let mut record = |node: &str, peer: &Peer| {
                if self.peer(i, node, Some(peer)).is_err() {
                    return;
                }
                for link in &peer.links {
                    let Some(member) = self.members.get(&link.node).map(|s| &s.data) else {
                        continue;
                    };
                    if link.state == Channel::Serving
                        && (member.ring, member.epoch, &member.owner)
                            == (link.ring, link.epoch, &link.owner)
                        && r.ring == link.ring
                        && self.clock.current(link.observed_at_ms, peer.observed_at_ms)
                    {
                        *counts
                            .entry(link.node.clone())
                            .or_default()
                            .entry((link.port, link.shard))
                            .or_default() += 1;
                    }
                }
            };
            if let Some(peer) = r.scheduler.as_ref() {
                record(&i.node, peer);
            }
            for (index, (name, card)) in i.placements().enumerate() {
                if let Some(w) = r.worker(index as u16)
                    && w.card == card
                {
                    record(name, &w.peer);
                }
            }
        }
        counts
    }

    fn reported_session<'m>(
        &self,
        m: &'m Member,
        peer: &Peer,
        link: Option<&Link>,
        ring: u64,
    ) -> Result<(u16, &'m Shard), &'static str> {
        let link = link.ok_or("link_missing")?;
        if !self.clock.current(link.observed_at_ms, peer.observed_at_ms) {
            return Err("link_stale");
        }
        if link.owner != m.owner || link.epoch != m.epoch {
            return Err("owner_changed");
        }
        if link.ring != m.ring || ring != m.ring {
            return Err("ring_epoch");
        }
        let shard = m.shard(link.port, link.shard).ok_or("shard_missing")?;
        match link.state {
            Channel::Serving => Ok((link.port, shard)),
            Channel::Handshake => Err("handshake"),
            Channel::Queued => Err("queued"),
            Channel::Failed => Err("link_failed"),
            Channel::Unknown => Err("link_unknown"),
        }
    }

    /// Validate client reports independently of the service's sampled counts.
    /// Keep them visible if the service count is absent or falls short.
    pub(crate) fn links(
        &self,
        peer: Option<&Peer>,
        valid: Result<(), &'static str>,
        ring: u64,
    ) -> Vec<Value> {
        self.plan
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| {
                let seen = peer.and_then(|p| p.links.iter().find(|l| l.node == node.id));
                let report = valid.and_then(|()| self.member(index, node)).and_then(|m| {
                    self.reported_session(m, peer.ok_or("process_missing")?, seen, ring)
                });
                let checked =
                    report.and_then(|(port, shard)| self.verify_claim(&node.id, port, shard));
                let info = seen.filter(|l| {
                    valid.is_ok() && self.clock.current(l.observed_at_ms, self.clock.now)
                });
                json!({
                    "node": node.id, "reported": report.is_ok(), "reason": checked.err(),
                    "at": seen.map(|l| l.observed_at_ms),
                    "state": info.map(|l| l.state),
                    "port": info.map(|l| l.port),
                    "shard": info.map(|l| l.shard)
                })
            })
            .collect()
    }

    pub fn verify_claim(&self, node: &str, port: u16, s: &Shard) -> Result<(), &'static str> {
        let Some(count) = self.claims.get(node).and_then(|m| m.get(&(port, s.shard))) else {
            return Err("session_unbound");
        };
        let observed = s.serving.ok_or("shard_unknown")?;
        if *count > observed {
            return Err("shard_short");
        }
        Ok(())
    }

    pub fn report_ports(&self, node: &str, m: &Member) -> Vec<Value> {
        m.ports
            .iter()
            .map(|p| {
                let shards:Vec<_>=p.shards.iter().map(|s|{
                let claims=self.claims.get(node).and_then(|v|v.get(&(p.port,s.shard)));
                json!({"shard":s.shard,"limit":s.limit,"queued":s.queued,"serving":s.serving,
                    "claims":claims,"reason":self.verify_claim(node,p.port,s).err()})
            }).collect();
                json!({"port":p.port,"shards":shards})
            })
            .collect()
    }
}
