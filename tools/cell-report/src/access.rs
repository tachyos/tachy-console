use crate::input::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tachy_infer_contracts::preparation::model::{Group, Layout, Requirement};
use warp_core::{member::stage::receive::audit::Binding, provider::supervision::State};

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Serving,
    Handshake,
    Queued,
    Failed,
    Unknown,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub node: String,
    pub owner: String,
    pub epoch: u64,
    pub ring: u64,
    pub port: u16,
    pub shard: u16,
    pub observed_at_ms: u64,
    pub state: Channel,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Peer {
    pub node: String,
    pub environment: u64,
    pub process: u64,
    pub observed_at_ms: u64,
    pub links: Vec<Link>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub group: Group,
    pub allocation: u64,
    pub registration: Option<u64>,
    pub capacity: Option<u64>,
    pub observed_at_ms: u64,
    pub expires_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Worker {
    pub rank: u16,
    pub card: u16,
    pub tp: u16,
    pub pp: u16,
    pub dp: u16,
    pub ep: u16,
    pub peer: Peer,
    pub loaded: Option<bool>,
    pub targets: Vec<Target>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Connector {
    Unchecked,
    Unsupported,
    Diagnostic,
    ColdOnly,
    Observed,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    pub deployment: u64,
    pub layout: Layout,
    pub kernels: Option<bool>,
    pub numerics: Option<bool>,
    pub mapping: Option<bool>,
    pub aliases: Option<bool>,
    pub connector: Connector,
    pub ring: u64,
    pub scheduler: Option<Peer>,
    pub workers: Vec<Worker>,
}

impl Runtime {
    pub fn valid(&self, at: u64, plan: &Plan) -> bool {
        let valid = |p: &Peer| {
            stamp(p.observed_at_ms, at)
                && plan
                    .nodes
                    .iter()
                    .any(|n| n.role == "nodev" && n.id == p.node)
                && positive(p.process)
                && positive(p.environment)
                && p.links.len() <= 64
                && unique(p.links.iter().map(|l| &l.node))
                && p.links.iter().all(|l| {
                    stamp(l.observed_at_ms, p.observed_at_ms)
                        && plan.nodes.iter().any(|n| n.id == l.node)
                        && positive(l.epoch)
                        && positive(l.ring)
                        && l.port > 0
                        && tachy_contract_ref::is_sha256(&l.owner)
                })
        };
        positive(self.deployment)
            && positive(self.ring)
            && self.layout.layer_ends.len() <= 32
            && self.scheduler.as_ref().is_none_or(valid)
            && self.workers.len() <= 32
            && unique(self.workers.iter().map(|w| w.rank))
            && self.workers.iter().all(|w| {
                valid(&w.peer)
                    && w.rank < 32
                    && w.targets.len() <= 10
                    && unique(w.targets.iter().map(|t| t.group))
                    // Allocation and registration epochs are scoped by (rank, group).
                    && w.targets.iter().all(|t| {
                        positive(t.allocation)
                            && t.registration.is_none_or(positive)
                            && t.capacity.is_none_or(positive)
                            && stamp(t.observed_at_ms, w.peer.observed_at_ms)
                            && positive(t.expires_ms)
                    })
            })
    }

    pub fn worker(&self, rank: u16) -> Option<&Worker> {
        self.workers.iter().find(|w| w.rank == rank)
    }
}

impl Worker {
    pub fn target(&self, group: Group) -> Option<&Target> {
        self.targets.iter().find(|t| t.group == group)
    }
    pub fn binding(&self, group: Group) -> Option<Binding> {
        let t = self.target(group)?;
        Some(Binding {
            environment: self.peer.environment,
            process: self.peer.process,
            allocation: t.allocation,
            registration: t.registration?,
        })
    }
}

#[derive(Default, Serialize)]
pub struct Diagnosis {
    pub reasons: Vec<&'static str>,
    pub warnings: Vec<&'static str>,
    pub registered: usize,
    pub local_ready: bool,
    pub all_connected: bool,
    pub targets_ready: bool,
}

impl Inputs {
    fn participant(
        &self,
        i: &Instance,
        d: &Sample<Deployment>,
        name: &str,
    ) -> Result<(), &'static str> {
        let p = d
            .data
            .participants
            .iter()
            .find(|p| p.node == name)
            .ok_or("participant_missing")?;
        if !self.clock.current(p.observed_at_ms, d.at) {
            return Err("participant_stale");
        }
        if p.phase != Phase::Active {
            return Err("participant_inactive");
        }
        let agent = self.heartbeat(name)?;
        let engine = agent.process(Some(&i.id)).ok_or("process_missing")?;
        if p.process.is_none() {
            return Err("process_missing");
        }
        if p.environment != agent.environment || p.process != Some(engine.epoch) {
            return Err("process_changed");
        }
        if engine.state != State::Running {
            return Err("engine_down");
        }
        Ok(())
    }

    pub(crate) fn peer(
        &self,
        i: &Instance,
        name: &str,
        p: Option<&Peer>,
    ) -> Result<(), &'static str> {
        let p = p.ok_or("process_missing")?;
        if p.node != name {
            return Err("process_binding");
        }
        if !self.clock.current(p.observed_at_ms, self.clock.now) {
            return Err("peer_stale");
        }
        let agent = self.heartbeat(name)?;
        let process = agent.process(Some(&i.id)).ok_or("process_missing")?;
        if process.state != State::Running {
            return Err("engine_down");
        }
        if p.process != process.epoch || p.environment != agent.environment {
            return Err("process_changed");
        }
        Ok(())
    }

    fn group_rows(&self, worker: Option<&Worker>, expected: &[Requirement]) -> Vec<Value> {
        expected.iter().map(|req|{
            let t=worker.and_then(|w|w.target(req.group));
            let reason=match t{
                None=>Some("group_missing"),
                Some(t) if !self.clock.current(t.observed_at_ms,self.clock.now)|| !self.clock.before(t.expires_ms)=>Some("target_expired"),
                Some(t) if t.registration.is_none()=>Some("unregistered"),
                Some(t) if t.capacity.is_none()=>Some("extent_unknown"),
                _=>None,
            };
            let value=t.filter(|_|reason!=Some("target_expired"));
            json!({"group":req.group,"reason":reason,"at":t.map(|s|s.observed_at_ms),
                "allocation":value.map(|s|s.allocation),"registration":value.and_then(|s|s.registration),
                "capacity":value.and_then(|s|s.capacity),"expires_ms":value.map(|s|s.expires_ms)})
        }).collect()
    }
}

impl Inputs {
    pub fn diagnose(&self, i: &Instance, nodes: &[Value]) -> (Diagnosis, Value) {
        let mut diag = Diagnosis::default();
        let deployment = self.deployments.get(&i.id);
        let mut participants = Vec::new();
        let decision=deployment.map(|d|{
            let v=&d.data;
            if v.decision!=Decision::Commit {diag.reasons.push("not_committed");}
            if !self.clock.before(v.expires_ms){diag.reasons.push("deployment_expired");}
            if !v.grant_until_ms.is_some_and(|t|self.clock.before(t)){diag.reasons.push("grant_missing");}
            if v.participants.len()!=i.allocations.len(){diag.reasons.push("participant_count");}
            for a in &i.allocations{
                let result=self.participant(i,d,&a.node);
                if let Err(reason)=result{diag.reasons.push(reason);}
                let peer=v.participants.iter().find(|m|m.node==a.node);
                participants.push(json!({"node":a.node,"phase":peer.filter(|p|self.clock.current(p.observed_at_ms,d.at)).map(|p|p.phase),
                    "at":peer.map(|p|p.observed_at_ms),"reason":result.err()}));
            }
            json!({"term":v.term,"deployment":v.deployment,"attempt":v.attempt,"decision":v.decision,
                "expires_ms":v.expires_ms,"grant_until_ms":v.grant_until_ms,"slots_free":v.slots_free,"at":d.at,
                "participants":participants})
        });
        if decision.is_none() {
            diag.reasons.push("deployment_missing");
        }
        if !self.ring {
            diag.warnings.push("ring_unverified");
        }
        if i.allocations.iter().any(|a| {
            !nodes
                .iter()
                .any(|n| n["node"] == a.node && n["budget"]["state"] == "fits")
        }) {
            diag.warnings.push("budget_pending");
        }
        let template = self.plan.models.iter().find(|m| m.id == i.model).unwrap();
        let model = template.model();
        let runtime = self.engines.get(&i.id);
        let observed = runtime.map(|v| &v.data);
        let approved = self.required_layout(i, template, observed, &mut diag);
        let ring = observed.map_or(0, |r| r.ring);
        let shape = observed.and_then(|r| r.layout.plan().ok());
        let proposal = model.and_then(|m| m.proposal(i.tp, i.pp).ok());
        let layout = shape.as_ref().filter(|p| {
            Some(p.model) == model
                && observed.is_some_and(|r| r.layout.tp == i.tp && r.layout.pp == i.pp)
        });
        if model.is_none() {
            diag.reasons.push("model_unknown");
        }
        let details = observed.map(|r| {
            let l = &r.layout;
            let selection = template.precision();
            let issues = l.issues(selection.unwrap_or(None));
            if selection.is_err() || !issues.is_empty() || layout.is_none() {
                diag.reasons.push("model_layout");
            }
            if r.mapping != Some(true) {
                diag.reasons.push("mapping_unconfirmed");
            }
            if r.kernels != Some(true) {
                diag.reasons.push("kernel_unknown");
            }
            if r.numerics != Some(true) {
                diag.reasons.push("numerics_unknown");
            }
            if !l
                .plan()
                .is_ok_and(|p| p.aliases.is_empty() || r.aliases == Some(true))
            {
                diag.warnings.push("alias_unconfirmed");
            }
            if !deployment
                .is_some_and(|d| d.data.deployment == r.deployment && d.data.layout == l.layout)
            {
                diag.reasons.push("deployment_mismatch");
            }
            if r.workers.len() != usize::from(i.tp) * usize::from(i.pp) {
                diag.reasons.push("rank_count");
            }
            match r.connector {
                Connector::ColdOnly => diag.warnings.push("cold_only"),
                Connector::Diagnostic => diag.warnings.push("diagnostic_only"),
                Connector::Unchecked => diag.warnings.push("connector_missing"),
                Connector::Unsupported => diag.warnings.push("unsupported"),
                Connector::Observed => (),
            }
            let mut facts = crate::layouts::facts(l);
            facts["at"] = json!(runtime.unwrap().at);
            facts["deployment"] = json!(r.deployment);
            facts["issues"] = json!(issues);
            facts["connector"] = json!(r.connector);
            facts["ring"] = json!(ring);
            facts
        });
        if observed.is_none() {
            diag.reasons.push("runtime_missing");
        }
        let scheduler = observed.and_then(|r| r.scheduler.as_ref());
        let bound = observed.is_some_and(|r| {
            deployment.is_some_and(|d| {
                d.data.deployment == r.deployment && d.data.layout == r.layout.layout
            })
        });
        let aligned = if !bound && observed.is_some() {
            Err("deployment_mismatch")
        } else {
            Ok(())
        };
        let scheduler_ok = aligned.and_then(|_| self.peer(i, &i.node, scheduler));
        if let Err(e) = scheduler_ok {
            diag.reasons.push(e);
        }
        let scheduler_links = self.links(scheduler, scheduler_ok, ring);
        let declared = self
            .requirements
            .get(&i.id)
            .and_then(|v| v.data.layout.plan().ok())
            .filter(|p| p.ranks.len() == i.placements().count());
        let expected = declared.as_ref().or(layout).or(proposal.as_ref());
        let mut workers = Vec::new();
        for (index, (node, card)) in i.placements().enumerate() {
            let rank = index as u16;
            let worker = observed.and_then(|r| r.worker(rank));
            let peer = worker.map(|r| &r.peer);
            let position = expected.and_then(|p| p.ranks.get(index));
            let process = aligned.and_then(|_| self.peer(i, node, peer));
            let issue = match (worker, position) {
                (None, _) => Some("rank_missing"),
                (Some(_), None) => Some("mapping_unconfirmed"),
                (Some(w), Some(p))
                    if (w.tp, w.pp, w.dp, w.ep, w.card) != (p.tp, p.pp, p.dp, p.ep, card) =>
                {
                    Some("rank_binding")
                }
                (_, _) if process.is_err() => process.err(),
                (_, _)
                    if !self
                        .physical
                        .get(node)
                        .is_some_and(|host| host.devices.contains_key(&card)) =>
                {
                    Some("device_unknown")
                }
                (Some(w), _) if w.loaded != Some(true) => Some("not_loaded"),
                _ => None,
            };
            if let Some(err) = issue {
                diag.reasons.push(err);
            }
            let need = expected.and_then(|p| p.groups(rank)).unwrap_or_default();
            let groups =
                self.group_rows(worker.filter(|_| process.is_ok() && issue.is_none()), need);
            let exact = worker.is_some_and(|w| w.targets.len() == groups.len());
            let registered = issue.is_none()
                && layout.is_some()
                && exact
                && !groups.is_empty()
                && groups.iter().all(|g| g["reason"].is_null());
            diag.registered += usize::from(registered);
            let reason = issue.or_else(|| {
                (!registered).then_some(if exact {
                    "target_missing"
                } else {
                    "group_count"
                })
            });
            let mapped = match issue {
                Some("rank_binding" | "mapping_unconfirmed") => Err("rank_binding"),
                _ => process,
            };
            let links = self.links(peer, mapped, ring);
            workers.push(json!({"rank":rank,"node":node,"card":card,
                "position":position,"registered":registered,"reason":reason,"at":peer.map(|p|p.observed_at_ms),
                "links":links,"groups":groups}));
        }
        let mut columns = vec![];
        for (index, node) in self.plan.nodes.iter().enumerate() {
            let ok = workers
                .iter()
                .filter(|w| w["links"][index]["reason"].is_null())
                .count();
            let reported = workers
                .iter()
                .filter(|w| w["links"][index]["reported"] == true)
                .count();
            columns.push(json!({
                "node":node.id, "workers":ok, "scheduler":scheduler_links[index]["reason"].is_null(),
                "reported_workers":observed.map(|_|reported),
                "reported_scheduler":observed.map(|_|scheduler_links[index]["reported"] == true)
            }));
        }
        diag.all_connected = columns
            .iter()
            .all(|c| c["workers"] == workers.len() && c["scheduler"] == true);
        if !diag.all_connected {
            diag.warnings.push("sessions_incomplete");
        }
        if diag.registered != workers.len() {
            diag.warnings.push("rank_incomplete");
        }
        diag.reasons.sort();
        diag.reasons.dedup();
        diag.local_ready = diag.reasons.is_empty();
        diag.targets_ready = diag.local_ready && diag.warnings.is_empty();
        let value = json!({"instance":i.id,"model":i.model,
            "layout":expected,"layout_source":if declared.is_some(){"approved"}else if layout.is_some(){"runtime"}else{"planned"},
            "decision":decision,"requirements":approved,"runtime":details,"diagnosis":diag,"members":columns,
            "scheduler":{"node":i.node,"reason":scheduler_ok.err(),"at":scheduler.map(|p|p.observed_at_ms),"links":scheduler_links},
            "workers":workers,"external_reuse":false});
        (diag, value)
    }
}
