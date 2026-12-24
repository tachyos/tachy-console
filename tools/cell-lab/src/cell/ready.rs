//! One live, already bound G1 load and a separate advisory queue. Only
//! verified rank observations cross the boundary, never leases or readers.
use super::{Case, require};
use crate::{
    Checked,
    scenario::{ALPHA, BYTES, Context, Replica, SCOPE, SLOT, TIMES, manifest, simulated},
};
use loom_core::{
    deployment::{CellGroups, PreparationIntent},
    preparation::{Frame, FrameKind, Hint, IndexState, Policy, ReadinessIndex, Target},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    token_ready: Inputs,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Fault {
    Ready,
    Expired,
    Gap,
    Relist,
    Project,
    Revision,
    Destination,
    Registration,
    Revoked,
    Budget,
    Stale,
    Corrupt,
    Rebound,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    case: Fault,
    groups: usize,
    backup_ms: u64,
    headroom_kib: u64,
}

pub(super) struct Watch<'a> {
    inputs: Inputs,
    ctx: &'a Context,
    groups: CellGroups,
    nominations: Vec<Target<'a>>,
    index: ReadinessIndex<'a>,
    initial: Value,
    pub(super) limit: Option<Value>,
    rows: Vec<Value>,
    first_difference: Option<&'static str>,
}

impl Request {
    pub fn run(self) -> Checked<Value> {
        let inputs = self.token_ready;
        if !(2..=8).contains(&inputs.groups) || inputs.backup_ms > 300 || inputs.headroom_kib > 48 {
            return Err("input");
        }
        let ctx = Context::new()?;
        let plans: Vec<_> = (1..=inputs.groups as u64).map(manifest).collect();
        let inventory: Vec<_> = plans
            .iter()
            .flat_map(|m| m.members.iter().copied())
            .collect();
        let mut groups = CellGroups::new(1, 1, &inventory).map_err(|_| "inventory")?;
        let mut replicas = Vec::new();
        for plan in plans {
            let resident = if plan.group == inputs.groups as u64 {
                4
            } else {
                0
            };
            replicas.push(Replica::new(simulated(&mut groups, plan)?, resident));
        }
        let nominations: Vec<_> = replicas
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let slot = if i == 0 { SLOT } else { inputs.backup_ms };
                r.target(&ctx, slot, 1024, inputs.headroom_kib * 1024, true)
            })
            .collect();
        let index = ReadinessIndex::new(ctx.request(), &nominations).map_err(|_| "index")?;
        let mut watch = Watch {
            inputs,
            ctx: &ctx,
            groups,
            nominations,
            index,
            initial: Value::Null,
            limit: None,
            rows: Vec::new(),
            first_difference: None,
        };
        let token_cell = match inputs.case {
            Fault::Stale => Case::Stale,
            Fault::Corrupt => Case::Corrupt,
            Fault::Rebound => Case::Rebound,
            Fault::Revoked => Case::Revoked,
            Fault::Budget => Case::Budget,
            _ => Case::Ready,
        };
        let actual = super::Request { token_cell }.observe(&ctx, Some(&mut watch))?;
        require(
            watch.rows.len() == 4 && watch.groups.prefetched_bytes(ALPHA) == 0,
            "shadow_write",
        )?;
        let first = watch
            .first_difference
            .or_else(|| actual["totals"]["first_difference"].as_str());
        let mut report = json!({
            "schema":"tachy.token.ready.v1","source":"host-shadow","synthetic":true,
            "resource_lease":false,"execution_allowed":false,
            "inputs":inputs,"initial":watch.initial,"actual":actual,"rows":watch.rows,"first_difference":first
        });
        if inputs.case == Fault::Budget {
            report["limit"] = watch.limit.ok_or("unobserved_limit")?;
        }
        Ok(report)
    }
}

fn original(
    ctx: &Context,
    groups: &mut CellGroups,
    targets: &[Target<'_>],
    policy: Policy,
    now: u64,
) -> Checked<Value> {
    let plan = ctx
        .scheduler
        .plan_data(groups, ctx.request(), targets, policy, now)
        .map_err(|_| "baseline")?;
    let f = plan.forecast();
    // All fixture candidates have four shards; a missing hint stops before
    // any per-shard timing. The advisory index holds no per-shard timings.
    let online = if f.start_ms.is_some() {
        f.evaluated * 4
    } else {
        0
    };
    Ok(
        json!({"group":plan.target(),"slot_ms":f.slot_ms,"start_ms":f.start_ms,
        "extra_ms":f.extra_ms,"copy_kib":f.copy_bytes.map(|b|b/1024),"reason":f.reason,
        "evaluated":f.evaluated,"online_shards":online}),
    )
}

impl Watch<'_> {
    pub(super) fn planned(&mut self, forecast: &loom_core::preparation::Forecast) {
        self.initial = json!({"visible_ms":forecast.visible_ms,"start_ms":forecast.start_ms,
            "extra_ms":forecast.extra_ms,"copy_bytes":forecast.copy_bytes});
    }

    fn publish(
        &mut self,
        hints: &[Hint<'_>],
        kind: FrameKind,
        sequence: u64,
        now: u64,
    ) -> Checked<Value> {
        let state = self
            .index
            .publish(
                Frame {
                    stage: ALPHA,
                    kind,
                    sequence,
                    hints,
                },
                now,
            )
            .map_err(|_| "frame")?;
        let mode = if kind == FrameKind::Full {
            "full"
        } else {
            "next"
        };
        Ok(json!({"kind":mode,"sequence":sequence,"state":state,
            "observed_ms":hints[0].observed_ms,"expires_ms":hints[0].expires_ms}))
    }

    pub(super) fn observe(
        &mut self,
        source: &PreparationIntent<'_>,
        now: u64,
        host: &[bool],
        visible: [bool; 4],
        progress: loom_core::deployment::PreparationProgress,
    ) -> Checked<()> {
        let request = self.ctx.request();
        require(
            TIMES.get(self.rows.len()) == Some(&now)
                && host.len() == 4
                && progress.remaining as usize == visible.iter().filter(|v| !**v).count()
                && progress.ready_ms == (progress.remaining == 0).then_some(now)
                && source.stage == request.stage
                && source.demand == request.demand
                && source.scope_digest == SCOPE.digest().map_err(|_| "scope")?
                && source.environment_epoch == request.operation.environment_epoch
                && source.revision == request.revision
                && source.registration == request.registration
                && source.target == self.nominations[0].lease.manifest()
                && source.required_bytes == [BYTES; 4]
                && now < source.expires_ms
                && host.iter().zip(visible).all(|(h, v)| !v || *h),
            "source_binding",
        )?;
        let step = self.rows.len() as u64 + 1;
        let last = step == 4;
        let fault = self.inputs.case;
        let mut row = json!({"at_ms":now,"host":host,"visible":visible,
            "barrier":{"remaining":progress.remaining,"ready_ms":progress.ready_ms},
            "state":"blocked","sequence":self.index.sequence(),"events":[],
            "prepared_shards":0,"cold":null,"full":null,"adaptive":null,"indexed":null});
        if last && !visible.iter().all(|v| *v) {
            require(matches!(fault, Fault::Corrupt | Fault::Stale), "unverified")?;
            self.rows.push(row);
            return Ok(());
        }
        let mut targets = self.nominations.clone();
        let mut hints = targets
            .iter()
            .map(|t| t.hint.ok_or("hint"))
            .collect::<Checked<Vec<_>>>()?;
        let mut ranks = hints[0].shards.to_vec();
        for (rank, seen) in ranks.iter_mut().zip(visible) {
            rank.resident = seen;
        }
        hints[0].shards = &ranks;
        for h in &mut hints {
            h.observed_ms = now;
            h.expires_ms = now
                + if step == 3 && fault == Fault::Expired {
                    40
                } else {
                    80
                };
        }
        let mut events = Vec::new();
        if last && fault == Fault::Expired {
            self.first_difference = Some("expired");
        } else {
            let mut seq = step;
            if last {
                self.first_difference = match fault {
                    Fault::Gap | Fault::Relist => {
                        seq += 1;
                        Some("gap")
                    }
                    Fault::Project => {
                        hints[0].scope.project_id = "other";
                        Some("project")
                    }
                    Fault::Revision => {
                        hints[0].revision -= 1;
                        Some("revision")
                    }
                    Fault::Destination => {
                        hints[0].lease = hints[1].lease;
                        Some("destination")
                    }
                    Fault::Registration => {
                        hints[0].registration -= 1;
                        Some("registration")
                    }
                    _ => None,
                };
            }
            let kind = if step == 1 {
                FrameKind::Full
            } else {
                FrameKind::Next
            };
            events.push(self.publish(&hints, kind, seq, now)?);
            if last && fault == Fault::Relist {
                // Actually check the gap before accepting the new listing.
                let gap = self
                    .index
                    .preview(&self.ctx.scheduler, &mut self.groups, now)
                    .map_err(|_| "gap")?;
                require(
                    gap.start_ms.is_none() && gap.copy_bytes.is_none(),
                    "stale_reuse",
                )?;
                events.push(self.publish(&hints, FrameKind::Full, seq + 1, now)?);
            }
            row["prepared_shards"] = json!(self.index.prepared_shards());
        }
        row["events"] = json!(events);
        row["sequence"] = json!(self.index.sequence());
        if last && fault == Fault::Revoked {
            // Advance the actual admission cursor shared with the later
            // dispatch. No retrospective changes to the earlier observations.
            self.ctx.revoke(now)?;
            require(
                self.index
                    .preview(&self.ctx.scheduler, &mut self.groups, now)
                    .is_err()
                    && self
                        .ctx
                        .scheduler
                        .plan_data(&mut self.groups, request, &targets, Policy::Adaptive, now)
                        .is_err(),
                "revoked_advice",
            )?;
            row["state"] = json!("revoked");
            self.rows.push(row);
            return Ok(());
        }
        let p = self
            .index
            .preview(&self.ctx.scheduler, &mut self.groups, now)
            .map_err(|_| "preview")?;
        let prediction = json!({"group":p.target,"slot_ms":p.slot_ms,"start_ms":p.start_ms,
            "extra_ms":p.extra_ms,"copy_kib":p.copy_bytes.map(|b|b/1024),"reason":p.reason,
            "evaluated":p.evaluated,"online_shards":0});
        let state = self.index.state();
        row["state"] = json!(state);
        let trusted = matches!(state, IndexState::Live | IndexState::Relisted);
        let mut cold = self.nominations.clone();
        for (target, h) in targets.iter_mut().zip(hints) {
            target.hint = trusted.then_some(h);
        }
        if !trusted {
            for t in &mut cold {
                t.hint = None;
            }
        }
        row["cold"] = original(self.ctx, &mut self.groups, &cold, Policy::Adaptive, now)?;
        row["full"] = original(
            self.ctx,
            &mut self.groups,
            &targets,
            Policy::EarliestWithOverlap,
            now,
        )?;
        row["adaptive"] = original(self.ctx, &mut self.groups, &targets, Policy::Adaptive, now)?;
        let mut expected = row["adaptive"].clone();
        expected["online_shards"] = json!(0);
        require(prediction == expected, "rank_divergence")?;
        row["indexed"] = prediction;
        self.rows.push(row);
        Ok(())
    }
}
