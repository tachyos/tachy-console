use crate::input::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use warp_core::provider::{
    budget::channels,
    supervision::{Heartbeat, State},
};

#[derive(Debug, Deserialize, Serialize, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Online,
    Busy,
    Offline,
    Unknown,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub index: usize,
    pub weight: u16,
    pub owner: String,
    pub epoch: u64,
    pub environment: Option<u64>,
    pub process: Option<u64>,
    pub ring: u64,
    pub state: Service,
    pub ports: Vec<Port>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub port: u16,
    pub shards: Vec<Shard>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shard {
    pub shard: u16,
    pub limit: Option<u32>,
    pub serving: Option<u32>,
    pub queued: Option<u32>,
}

impl Member {
    pub fn valid(&self) -> bool {
        positive(self.epoch)
            && self.process.is_none_or(positive)
            && self.environment.is_none_or(positive)
            && positive(self.ring)
            && self.index < 64
            && self.weight <= 16
            && tachy_contract_ref::is_sha256(&self.owner)
            && self.ports.len() <= 32
            && unique(self.ports.iter().map(|p| p.port))
            && self.ports.iter().all(|p| {
                p.port > 0
                    && p.shards.len() <= 64
                    && unique(p.shards.iter().map(|s| s.shard))
                    && p.shards.iter().all(|s| {
                        s.limit
                            .zip(s.serving)
                            .is_none_or(|(limit, count)| count <= limit)
                    })
            })
    }

    pub fn shard(&self, port: u16, shard: u16) -> Option<&Shard> {
        self.ports
            .iter()
            .find(|p| p.port == port)?
            .shards
            .iter()
            .find(|s| s.shard == shard)
    }

    pub fn has_shard(&self, port: u16, shard: u16) -> bool {
        self.shard(port, shard).is_some()
    }
}

impl Inputs {
    pub fn heartbeat(&self, node: &str) -> Result<&Heartbeat, &'static str> {
        let agent = self.agents.get(node).ok_or("agent_missing")?;
        if !self.clock.before(agent.data.expires_ms) {
            return Err("agent_expired");
        }
        let placements_valid = agent.data.processes.iter().all(|p| {
            p.instance.as_ref().is_none_or(|id| {
                self.plan.instances.iter().any(|i| {
                    &i.id == id
                        && i.allocations
                            .iter()
                            .any(|a| a.node == node && a.cards == p.cards)
                })
            })
        });
        if !placements_valid {
            return Err("process_binding");
        }
        Ok(&agent.data)
    }

    fn budget(&self, node: &Node, cards: &[u16], schedulers: usize) -> Value {
        if node.role == "kvbox" {
            return Value::Null;
        }
        let Some(sample) = self.budgets.get(&node.id) else {
            return json!({"state":"budget_missing"});
        };
        if !self
            .heartbeat(&node.id)
            .is_ok_and(|p| p.environment == sample.data.environment)
        {
            return json!({"state":"budget_epoch"});
        }
        let result = sample.data.budget.inspect(
            self.plan.nodes.len() as u16,
            cards,
            schedulers,
            node.pool_gib.map(|g| g << 30),
        );
        let absent = Default::default();
        let hardware = self.physical.get(&node.id).unwrap_or(&absent);
        let limits = sample.data.budget.physical_limits(hardware);
        match (result, limits) {
            (Err(e), _) | (_, Err(e)) => {
                json!({"state":"budget_invalid","reason":e,"at":sample.at})
            }
            (Ok(r), Ok(limits)) => {
                let location = self.locations.get(&node.id);
                let current = location.filter(|v| v.data.environment == sample.data.environment);
                let topology = current.map(|v| v.data.inspect(&sample.data.budget));
                let status = if limits.iter().any(|row| row.fits == Some(false)) {
                    "physical_exceeded"
                } else if !r.fits {
                    "over_budget"
                } else if limits.iter().any(|row| row.fits.is_none()) {
                    "physical_unknown"
                } else if location.is_none() {
                    "topology_missing"
                } else if topology.is_none() {
                    "topology_changed"
                } else if topology.as_ref().is_some_and(|v| !v.matches) {
                    "topology_conflict"
                } else {
                    "fits"
                };
                json!({"state":status,"at":sample.at,"report":r,"valid_until_ms":sample.data.valid_until_ms,"limits":limits,"topology":topology,"topology_at":current.map(|v|v.at)})
            }
        }
    }

    pub fn member(&self, index: usize, node: &Node) -> Result<&Member, &'static str> {
        let m = &self.members.get(&node.id).ok_or("member_unavailable")?.data;
        if m.index != index || m.weight != node.weight {
            return Err("ring_order");
        }
        if self
            .members
            .values()
            .filter(|s| s.data.owner == m.owner)
            .count()
            != 1
        {
            return Err("duplicate_owner");
        }
        if m.state != Service::Online {
            return Err(match m.state {
                Service::Busy => "member_busy",
                Service::Offline => "member_offline",
                _ => "member_unknown",
            });
        }
        if node.role == "nodev" {
            let agent = self.heartbeat(&node.id)?;
            if Some(agent.environment) != m.environment {
                return Err("nodev_changed");
            }
            let local = agent.process(None).ok_or("nodev_missing")?;
            if local.state != State::Running {
                return Err("nodev_down");
            }
            if Some(local.epoch) != m.process {
                return Err("nodev_changed");
            }
        } else if m.process.is_some() || m.environment.is_some() {
            return Err("role_mismatch");
        }
        Ok(m)
    }

    pub fn node_report(&self, index: usize, node: &Node) -> Value {
        let member = self.members.get(&node.id);
        let check = self.member(index, node);
        let pulse = self.heartbeat(&node.id);
        let assigned: Vec<_> = self
            .plan
            .instances
            .iter()
            .flat_map(Instance::placements)
            .filter_map(|(n, c)| (n == node.id).then_some(c))
            .collect();
        let schedulers = self
            .plan
            .instances
            .iter()
            .filter(|i| i.node == node.id)
            .count();
        let budget = self.budget(node, &assigned, schedulers);
        let agent = if node.role == "kvbox" {
            Value::Null
        } else {
            match pulse {
                Ok(data) => {
                    json!({"state":"current","at":self.agents[&node.id].at,"heartbeat":data})
                }
                Err(e) => json!({"state":e}),
            }
        };
        // The default ring footprint is a planning estimate, independent of measured limits.
        let c = channels(self.plan.nodes.len() as u16, 63).unwrap();
        let budget_plan = (node.role == "nodev").then(|| {
            json!({
                "scheduler_count":schedulers,"worker_count":assigned.len(),
                "scheduler_host_bytes":schedulers as u64*c.scheduler_host,
                "worker_device_bytes":assigned.len() as u64*c.worker_device,
                "aux_host_bytes":assigned.len() as u64*c.worker_host
            })
        });
        json!({"node":node.id,"expected_cards":node.gpu_count,"reason":check.err(),
        "agent":agent,"budget":budget,"plan":budget_plan,
        "member":member.map(|s|json!({
            "at":s.at,"epoch":s.data.epoch,"ring":s.data.ring,"state":s.data.state,
            "ports":self.report_ports(&node.id,&s.data),"weight":s.data.weight,"index":s.data.index
        }))})
    }
}
