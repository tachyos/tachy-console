//! Four anonymous child pipes for the fixed local Cell. A local acknowledgement
//! is an observation for the parent's barrier, never a group decision or lease.
mod local;
mod process;
#[cfg(test)]
mod tests;

pub use local::run;
pub use process::Fleet;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{BufRead, Read, Write};
use warp_core::member::{Manifest, Placement};

type Checked<T> = Result<T, &'static str>;
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);
const MAX_FRAME: u64 = 768;
const MAX_STEPS: u16 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Op {
    Prepare,
    Activate,
    BeginBeta,
    BeginAlpha,
    Visible,
    Stale,
    FailedVerification,
    Cancel,
    StopTransfer,
    Consume,
    FinishAlpha,
    DropReader,
    FinishBeta,
    Release,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Effect {
    Prepared,
    Active,
    Began,
    Visible,
    Stale,
    Late,
    Cancelled,
    TransferDone,
    Consuming,
    Pending,
    ReaderExited,
    Finished,
    Released,
    Lost,
}

/// Only observations needed by the coordinator can leave this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ack {
    pub member: Placement,
    pub occupied: usize,
    pub beta_held: bool,
    pub alpha_held: bool,
    pub effect: Effect,
}

fn plan() -> Manifest {
    Manifest {
        cell: 1,
        term: 1,
        group: 1,
        generation: 1,
        attempt: 1,
        layout: "host-page-v1".into(),
        slots: 2,
        expires_ms: 60_001,
        members: (1..=4)
            .map(|node| Placement {
                node,
                generation: 1,
                devices: 255,
            })
            .collect(),
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Identity {
    pid: u32,
    local: (u16, u64, u64),
    cell: u64,
    term: u64,
    group: u64,
    generation: u64,
    attempt: u64,
    layout: String,
    slots: u32,
    expires_ms: u64,
    members: Vec<(u16, u64, u64)>,
}

impl Identity {
    fn new(plan: &Manifest, local: Placement, pid: u32) -> Self {
        let item = |p: Placement| (p.node, p.generation, p.devices);
        Self {
            pid,
            local: item(local),
            cell: plan.cell,
            term: plan.term,
            group: plan.group,
            generation: plan.generation,
            attempt: plan.attempt,
            layout: plan.layout.clone(),
            slots: plan.slots,
            expires_ms: plan.expires_ms,
            members: plan.members.iter().copied().map(item).collect(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    node: u16,
    seq: u16,
    now: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    op: Option<Op>,
}

impl Request {
    fn hello(node: u16) -> Self {
        Self {
            node,
            seq: 0,
            now: 0,
            op: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    identity: Identity,
    request: Request,
    #[serde(deserialize_with = "Option::deserialize")]
    effect: Option<Effect>,
    occupied: usize,
    alpha_held: bool,
    beta_held: bool,
}

fn read<T: DeserializeOwned>(reader: &mut impl BufRead) -> Checked<T> {
    let mut line = Vec::new();
    let n = reader
        .take(MAX_FRAME + 1)
        .read_until(b'\n', &mut line)
        .map_err(|_| "worker_read")?;
    if n as u64 > MAX_FRAME || line.first() != Some(&b'{') || line.last() != Some(&b'\n') {
        return Err("worker_frame");
    }
    serde_json::from_slice(&line).map_err(|_| "worker_message")
}

fn write(writer: &mut impl Write, frame: &impl Serialize) -> Checked<()> {
    let mut line = serde_json::to_vec(frame).map_err(|_| "worker_encode")?;
    line.push(b'\n');
    if line.len() as u64 > MAX_FRAME {
        return Err("worker_frame");
    }
    writer
        .write_all(&line)
        .and_then(|()| writer.flush())
        .map_err(|_| "worker_write")
}
