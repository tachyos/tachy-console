//! A single-threaded logical clock. The byte copies and local reader guards
//! are real host operations. Times and device events are fixture inputs.
use super::*;
use crate::scenario::{ALPHA, BETA, END, SCOPE, SLOT, TIMES};
use loom_core::deployment::{Reject as Gate, Stage, StageExit};
use std::{collections::BTreeSet, sync::Arc};
use tachy_exec::binding::remaining::Supply;
use warp_core::member::{
    Manifest, MemberError, Placement,
    stage::{
        LocalMember, StageKey,
        receive::{
            Block, Compute, Endpoint, Event, Need, Receiver, Reception, Storage as Space, Window,
        },
    },
};

const KEY: StageKey<'static> = StageKey {
    tenant: SCOPE.tenant_id,
    project: SCOPE.project_id,
    run: "T001",
    epoch: ALPHA.epoch,
    attempt: ALPHA.attempt,
    phase: ALPHA.phase,
    registration: 1,
};

pub(super) struct Port {
    owner: Receiver,
    rx: Reception<'static>,
    window: Window<'static>,
    bytes: Vec<u8>,
}

fn open(p: Inputs, m: &Manifest, local: Placement, len: u64, now: u64) -> Checked<Option<Port>> {
    let mut member = LocalMember::new(m.clone(), local).map_err(|_| "local")?;
    member.prepare(0).map_err(|_| "local_prepare")?;
    member.activate(0).map_err(|_| "local_activate")?;
    let mut owner = Receiver::attach(member, 240).map_err(|_| "memory")?;
    let dst = Endpoint {
        scope: SCOPE,
        authorization: 1,
        member: local,
        device: 0,
        port: 0,
        generation: 1,
        registration: 1,
        backend: "host",
        memory: "ram",
        route: "local",
        layout: "host-page-v1",
    };
    let storage = if p.storage == Storage::Shared {
        Space::Compute
    } else {
        Space::Staging
    };
    let need = Need {
        destination: dst,
        storage,
        bytes: len,
        materialize: (p.case == Case::Materialize).then_some(len),
        compute_generation: 1,
        compute_ms: SLOT,
        expires_ms: END,
    };
    let unavailable = p.case == Case::NoSlot && local.node == 4;
    let mut w = Window {
        destination: dst,
        storage,
        bytes: if unavailable { 0 } else { len },
        opens_ms: 0,
        expires_ms: END,
        compute: None,
    };
    if storage == Space::Compute && !unavailable {
        ensure(
            owner.open(KEY, need, w, 0).unwrap_err() == Block::Compute && owner.extra_free() == 240,
        )?;
    }
    if now >= SLOT {
        w.compute = Some(Compute {
            generation: 1,
            since_ms: SLOT,
        });
    }
    if unavailable {
        ensure(
            matches!(owner.open(KEY, need, w, now), Err(Block::Capacity)) && owner.occupied() == 0,
        )?;
        return Ok(None);
    }
    let rx = owner.open(KEY, need, w, now).map_err(|_| "open")?;
    w.compute = Some(Compute {
        generation: 1,
        since_ms: SLOT,
    });
    Ok(Some(Port {
        owner,
        rx,
        window: w,
        bytes: Vec::new(),
    }))
}

impl Port {
    fn transfer(&mut self, case: Case, at: u64, payload: &[u8]) -> Checked<()> {
        let len = payload.len() as u64;
        let dst = self.window.destination;
        let last = dst.member.node == 4;
        if case == Case::Cancelled && at > 90 {
            self.owner.cancel(&mut self.rx, 90).map_err(|_| "cancel")?;
            ensure(
                self.owner.finish(&mut self.rx, 90)
                    == Err(Block::Member(MemberError::CleanupPending)),
            )?;
        }
        let send = |s: &mut Self, event, time| {
            s.owner
                .observe(&mut s.rx, dst, event, time)
                .map_err(|_| "event")
        };
        send(self, Event::Sent(len), at - 8)?;
        if last && case == Case::Missing {
            return Ok(());
        }
        if last && case == Case::OldGeneration {
            let old = Endpoint {
                registration: 2,
                ..dst
            };
            ensure(
                self.owner
                    .observe(&mut self.rx, old, Event::Written(len), at - 4)
                    == Err(Block::Binding),
            )?;
            return Ok(());
        }
        self.bytes.extend_from_slice(payload);
        if last && case == Case::Corrupt {
            self.bytes[0] ^= 1;
        }
        send(self, Event::Written(len), at - 4)?;
        if case == Case::Materialize {
            send(self, Event::Materialized(len), at - 2)?;
        }
        if !last || case != Case::Unsynced {
            send(self, Event::Synchronized, at)?;
        }
        if case == Case::Cancelled && at <= 90 {
            self.owner.cancel(&mut self.rx, 90).map_err(|_| "cancel")?;
        }
        Ok(())
    }

    fn close(&mut self, end: u64) -> Checked<Value> {
        let dst = self.window.destination;
        if self.rx.timeline().synchronized_ms.is_none() {
            self.owner.cancel(&mut self.rx, end).map_err(|_| "stop")?;
            ensure(
                self.owner.finish(&mut self.rx, end)
                    == Err(Block::Member(MemberError::CleanupPending)),
            )?;
            // Independent terminal evidence from the original attempt.
            self.owner
                .aborted(&mut self.rx, dst, end + 1)
                .map_err(|_| "abort")?;
        }
        let held = 240 - self.owner.extra_free();
        ensure(
            self.owner.finish(&mut self.rx, end + 2) == Ok(true)
                && self.owner.finish(&mut self.rx, end + 2) == Ok(false)
                && self.owner.extra_free() == 240,
        )?;
        let t = self.rx.timeline();
        Ok(
            json!({"member":dst.member.node,"bytes":self.bytes.len(),"extra_bytes":held,
            "open_ms":t.opened_ms,"sent_ms":t.sent_ms,"written_ms":t.written_ms,
            "materialized_ms":t.materialized_ms,"sync_ms":t.synchronized_ms,"visible_ms":t.visible_ms,
            "read_ms":t.read_ms,"stop_ms":t.stopped_ms,"release_ms":t.released_ms}),
        )
    }
}

pub(super) fn handoff(
    p: Inputs,
    supply: &Supply<'_>,
    consume: impl FnOnce(&[Port]) -> Checked<Option<odd_sum::Report>>,
) -> Checked<Value> {
    let m = topology::instance(1);
    let mut groups = topology::groups(std::slice::from_ref(&m))?;
    let duplicate = p.case == Case::DuplicateMember;
    let lease = topology::activate(&mut groups, m, duplicate.then_some(4), duplicate)?;
    if duplicate {
        ensure(groups.claim(&lease, ALPHA, 0) == Err(Gate::Incomplete))?;
        return Ok(stopped("activation"));
    }
    groups.claim(&lease, BETA, 0).map_err(|_| "beta")?;
    let offset = if p.storage == Storage::Shared {
        SLOT
    } else {
        0
    };
    let m = lease.manifest();
    ensure(supply.writes.len() == 4)?;
    let mut ports = Vec::new();
    for (i, w) in supply.writes.iter().enumerate() {
        let target = if p.case == Case::Misbound && i == 3 {
            supply.writes[2].target
        } else {
            w.target
        };
        if w.rank as usize != i
            || target.buffer_handle != format!("host-{i}")
            || m.members[i].node as usize != i + 1
            || w.offset != 0
            || target.offset != 0
            || target.capacity != 120
            || w.len != target.len
            || target.buffer_generation != 1
            || target.registration_generation != KEY.registration
        {
            ensure(p.case == Case::Misbound && i == 3)?;
            return Ok(stopped("target"));
        }
    }
    ensure(p.case != Case::Misbound)?;
    // Check all ports before issuing the first write. The last target has
    // the missing grant in the negative control. Resolve that one first.
    for (i, w) in supply.writes.iter().enumerate().rev() {
        let Some(port) = open(p, m, m.members[i], w.len, offset)? else {
            ensure(
                ports.is_empty()
                    && groups
                        .status(&lease, offset)
                        .map_err(|_| "status")?
                        .free_slots
                        == 1,
            )?;
            return Ok(stopped("receiver"));
        };
        ports.push(port);
    }
    ports.reverse();
    let end = offset + TIMES[3];
    // Shared storage consumes the group slot for the whole write interval,
    // including cancellation and cleanup. Staging has its own accounting.
    let mut claimed = None;
    if p.storage == Storage::Shared {
        groups
            .claim(&lease, ALPHA, offset)
            .map_err(|_| "shared_claim")?;
        claimed = Some(offset);
        let challenger = Stage { phase: 2, ..BETA };
        ensure(groups.claim(&lease, challenger, offset + 1) == Err(Gate::Busy))?;
    }
    for ((port, at), write) in ports.iter_mut().zip(TIMES).zip(&supply.writes) {
        let bytes: Vec<_> = write
            .items
            .clone()
            .flat_map(|i| (2 * i + 1).to_le_bytes())
            .collect();
        ensure(bytes.len() as u64 == write.len)?;
        port.transfer(p.case, offset + at, &bytes)?;
    }
    let mut blocked = false;
    for (i, port) in ports.iter_mut().enumerate() {
        if i == 3 && p.case == Case::SlotChanged {
            port.window.compute = Some(Compute {
                generation: 2,
                since_ms: SLOT,
            });
        }
        if i == 3 && p.case == Case::LateGrant {
            port.window.opens_ms = end - 1;
        }
        let current = (p.case != Case::Revoked).then_some(port.window);
        if port.owner.ready(&mut port.rx, current, end).is_err() {
            blocked = true;
        }
    }
    let mut cause = match p.case {
        Case::Missing => "transfer",
        Case::OldGeneration => "registration",
        Case::Unsynced => "visibility",
        Case::Cancelled => "cancel",
        Case::Revoked => "authorization",
        Case::SlotChanged => "slot",
        Case::LateGrant => "window",
        Case::Gap | Case::Private => "prefix",
        Case::Reader => "release",
        _ => "none",
    };
    ensure(
        blocked
            == matches!(
                p.case,
                Case::Missing
                    | Case::OldGeneration
                    | Case::Unsynced
                    | Case::Cancelled
                    | Case::Revoked
                    | Case::SlotChanged
                    | Case::LateGrant
            ),
    )?;
    let mut verified = None;
    let mut deliveries = BTreeSet::new();
    if !blocked {
        ensure(ports.iter().map(|p| p.rx.timeline().visible_ms).max() == Some(Some(end)))?;
        if claimed.is_none() {
            groups.claim(&lease, ALPHA, end).map_err(|_| "claim")?;
            claimed = Some(end);
        }
        let mut readers = Vec::new();
        for port in &mut ports {
            let reader = port
                .owner
                .read(&mut port.rx, Some(port.window), end)
                .map_err(|_| "read")?;
            readers.push(Arc::new(reader));
        }
        verified = consume(&ports)?;
        if verified.is_some() {
            ensure(deliveries.insert(ALPHA) && !deliveries.insert(ALPHA))?;
        } else {
            ensure(p.case == Case::Corrupt)?;
            cause = "content";
        }
        if p.case == Case::Reader {
            let last = readers[3].clone();
            drop(readers);
            let port = &mut ports[3];
            ensure(
                port.owner.finish(&mut port.rx, end + 10)
                    == Err(Block::Member(MemberError::CleanupPending))
                    && port.owner.occupied() == 1
                    && groups
                        .status(&lease, end + 10)
                        .map_err(|_| "status")?
                        .free_slots
                        == 0,
            )?;
            drop(last);
        }
    }
    let mut rows = vec![];
    for (i, port) in ports.iter_mut().enumerate() {
        rows.push(port.close(
            end + if p.case == Case::Reader && i == 3 {
                38
            } else {
                8
            },
        )?);
    }
    let released = rows
        .iter()
        .filter_map(|r| r["release_ms"].as_u64())
        .max()
        .ok_or("release")?;
    if claimed.is_some() {
        groups
            .finish(
                &lease,
                StageExit {
                    stage: ALPHA,
                    stopped: true,
                    transfers_done: true,
                    readers_gone: true,
                },
            )
            .map_err(|_| "finish")?;
    }
    ensure(
        groups
            .status(&lease, released)
            .map_err(|_| "status")?
            .free_slots
            == 1,
    )?;
    let started = verified.is_some();
    let bytes: usize = ports.iter().map(|p| p.bytes.len()).sum();
    Ok(
        json!({"difference":cause,"receipt":{"rows":rows,"slot_ms":SLOT,"claim_ms":claimed,
        "received_bytes":bytes,"unused_bytes":if started{0}else{bytes},
        "start_ms":started.then_some(end),"extra_ms":started.then_some(end-SLOT),
        "other_held":true,"released_ms":released},
        "verified":verified,"unique":deliveries.len()}),
    )
}

pub(super) fn bytes(p: &Port) -> &[u8] {
    &p.bytes
}
