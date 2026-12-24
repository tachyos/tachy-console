//! Internal, bounded stdin from the management reader. It already matched
//! filenames, plan generation, roles, model and source. Nothing is forwarded
//! verbatim from a raw observation.
use crate::{access::Runtime, members::Member, trace::Window};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::Cell, collections::BTreeMap};
use tachy_infer_contracts::preparation::launch::Requirements;
use tachy_infer_contracts::preparation::model::{Model, Precision};
use warp_core::provider::{
    budget::{Budget, Physical},
    supervision::Heartbeat,
    topology::Topology,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub now_ms: u64,
    pub plan: Plan,
    pub ring: bool,
    pub physical: BTreeMap<String, Physical>,
    pub operations: Option<Scope>,
    pub frames: BTreeMap<String, Raw>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Raw {
    pub at: u64,
    pub kind: String,
    pub target: String,
    pub body: Value,
}

// Only public fields of the independently validated Console plan.
#[derive(Deserialize)]
pub struct Plan {
    pub cluster: String,
    pub domain: String,
    pub generation: u64,
    pub nodes: Vec<Node>,
    pub models: Vec<Template>,
    pub instances: Vec<Instance>,
}
#[derive(Deserialize)]
pub struct Node {
    pub id: String,
    pub role: String,
    pub weight: u16,
    pub gpu_count: u16,
    pub pool_gib: Option<u64>,
}
#[derive(Deserialize)]
pub struct Template {
    pub id: String,
    pub precision: Option<String>,
}
impl Template {
    pub fn model(&self) -> Option<Model> {
        serde_json::from_value(Value::String(self.id.clone())).ok()
    }
    pub fn precision(&self) -> Result<Option<Precision>, ()> {
        self.precision
            .as_ref()
            .map(|v| serde_json::from_value(Value::String(v.to_ascii_lowercase())).map_err(|_| ()))
            .transpose()
    }
}
#[derive(Deserialize)]
pub struct Instance {
    pub id: String,
    pub model: String,
    pub node: String,
    pub tp: u16,
    pub pp: u16,
    pub allocations: Vec<Allocation>,
}
#[derive(Deserialize)]
pub struct Allocation {
    pub node: String,
    pub cards: Vec<u16>,
}
impl Instance {
    pub fn placements(&self) -> impl Iterator<Item = (&str, u16)> {
        self.allocations
            .iter()
            .flat_map(|a| a.cards.iter().map(|&card| (a.node.as_str(), card)))
    }
}

#[derive(Deserialize)]
pub struct Scope {
    pub issuer: String,
    pub revision: u64,
    pub observed_at_ms: u64,
    pub runs: Vec<Run>,
}
#[derive(Deserialize)]
pub struct Run {
    pub id: String,
    pub project: String,
    pub tenant: String,
    pub kind: String,
    pub instance: Option<String>,
    pub model: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub delivered_tokens: Option<u64>,
    pub qualified_tokens: Option<u64>,
    pub submitted_ms: u64,
    pub first_token_ms: Option<u64>,
    pub finished_ms: Option<u64>,
    pub state: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capacity {
    pub environment: u64,
    pub valid_until_ms: Option<u64>,
    pub budget: Budget,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Reserved,
    Prepared,
    Active,
    Fenced,
    Released,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Participant {
    pub node: String,
    pub environment: u64,
    pub process: Option<u64>,
    pub phase: Phase,
    pub observed_at_ms: u64,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Pending,
    Commit,
    Abort,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deployment {
    pub term: u64,
    pub deployment: u64,
    pub attempt: u64,
    pub decision: Decision,
    pub expires_ms: u64,
    pub grant_until_ms: Option<u64>,
    pub slots_free: Option<u32>,
    pub layout: String,
    pub participants: Vec<Participant>,
}

pub struct Sample<T> {
    pub at: u64,
    pub data: T,
}
pub struct Inputs {
    pub plan: Plan,
    pub clock: Clock,
    pub ring: bool,
    pub physical: BTreeMap<String, Physical>,
    pub operations: Option<Scope>,
    pub agents: BTreeMap<String, Sample<Heartbeat>>,
    pub locations: BTreeMap<String, Sample<Topology>>,
    pub budgets: BTreeMap<String, Sample<Capacity>>,
    pub members: BTreeMap<String, Sample<Member>>,
    pub claims: crate::sessions::Counts,
    pub deployments: BTreeMap<String, Sample<Deployment>>,
    pub requirements: BTreeMap<String, Sample<Requirements>>,
    pub engines: BTreeMap<String, Sample<Runtime>>,
    pub trace: Option<Sample<Window>>,
    pub rejected: Vec<String>,
}

pub struct Clock {
    pub now: u64,
    pub next: Cell<Option<u64>>,
}
impl Clock {
    pub fn before(&self, exclusive: u64) -> bool {
        if exclusive <= self.now {
            return false;
        }
        self.next.set(Some(
            self.next
                .get()
                .map_or(exclusive, |existing| existing.min(exclusive)),
        ));
        true
    }
    pub fn current(&self, stamp: u64, parent: u64) -> bool {
        stamp > 0
            && stamp <= parent
            && parent <= self.now
            && self.before(stamp.saturating_add(60_001))
    }
}

impl Inputs {
    pub fn read(i: Input) -> Self {
        let mut state = Self {
            plan: i.plan,
            clock: Clock {
                now: i.now_ms,
                next: Cell::new(None),
            },
            ring: i.ring,
            physical: i.physical,
            operations: i.operations,
            agents: Default::default(),
            locations: Default::default(),
            budgets: Default::default(),
            members: Default::default(),
            claims: Default::default(),
            deployments: Default::default(),
            requirements: Default::default(),
            engines: Default::default(),
            trace: None,
            rejected: vec![],
        };
        for (
            name,
            Raw {
                at,
                kind,
                target,
                body,
            },
        ) in i.frames
        {
            if !stamp(at, i.now_ms)
                || (!matches!(kind.as_str(), "requirements" | "budget")
                    && !state.clock.current(at, i.now_ms))
            {
                state.rejected.push(name);
                continue;
            }
            macro_rules! load {
                ($t:ty,$field:ident,$valid:expr) => {
                    if let Ok(value) = serde_json::from_value::<$t>(body)
                        && ($valid)(&value)
                    {
                        state.$field.insert(target, Sample { at, data: value });
                        continue;
                    }
                };
            }
            match kind.as_str() {
                "agent" => {
                    load!(Heartbeat, agents, |v: &Heartbeat| v.check(at, at).is_ok());
                }
                "topology" => {
                    load!(Topology, locations, |v: &Topology| v.valid(at)
                        && state.clock.before(v.until_ms));
                }
                "budget" => {
                    load!(Capacity, budgets, |v: &Capacity| v.environment > 0
                        && match v.valid_until_ms {
                            Some(until) => positive(until) && state.clock.before(until),
                            None => state.clock.current(at, i.now_ms),
                        });
                }
                "member" => {
                    load!(Member, members, Member::valid);
                }
                "deployment" => {
                    load!(Deployment, deployments, |v: &Deployment| v.valid(at));
                }
                "requirements" => {
                    load!(Requirements, requirements, |v: &Requirements| positive(
                        v.deployment
                    ) && positive(
                        v.valid_until_ms
                    ) && state
                        .clock
                        .before(v.valid_until_ms)
                        && state.plan.instances.iter().any(|instance| instance.id
                            == target
                            && state.plan.models.iter().any(|m| m.id
                                == instance.model
                                && m.model() == Some(v.layout.model))));
                }
                "runtime" => {
                    load!(Runtime, engines, |v: &Runtime| v.valid(at, &state.plan));
                }
                "traces" => {
                    if let Ok(data) = serde_json::from_value::<Window>(body)
                        && data.valid(at, &state.plan)
                    {
                        state.trace = Some(Sample { at, data });
                        continue;
                    }
                }
                _ => (),
            }
            state.rejected.push(name);
        }
        state.claims = state.count_links();
        state
    }
}

pub fn stamp(at: u64, parent: u64) -> bool {
    at != 0 && at <= parent
}
pub fn positive(v: u64) -> bool {
    v > 0 && v < (1 << 53)
}
pub fn unique<T: Ord>(values: impl Iterator<Item = T>) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    values.into_iter().all(|v| seen.insert(v))
}
impl Deployment {
    fn valid(&self, at: u64) -> bool {
        [self.term, self.deployment, self.attempt, self.expires_ms]
            .into_iter()
            .all(positive)
            && self.grant_until_ms.is_none_or(positive)
            && self.participants.len() <= 32
            && tachy_contract_ref::is_sha256(&self.layout)
            && unique(self.participants.iter().map(|p| &p.node))
            && self.participants.iter().all(|p| {
                stamp(p.observed_at_ms, at)
                    && positive(p.environment)
                    && p.process.is_none_or(positive)
            })
    }
}
