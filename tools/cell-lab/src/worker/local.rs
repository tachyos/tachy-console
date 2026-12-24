//! A process owns exactly one placement. Tickets and the live Warp reader
//! remain here. No command accepts an arbitrary resource or an external grant.
use super::{Checked, Effect, Identity, Op, Request, Response, plan, read, write};
use std::{io, sync::mpsc::sync_channel, thread, time::Instant};
use warp_core::member::{
    MemberError, Phase, Placement,
    stage::{LocalMember, LocalReader, StageKey, StageTicket},
};

const ALPHA: StageKey<'static> = StageKey {
    tenant: "alpha",
    project: "alpha-one",
    run: "T001",
    epoch: 1,
    attempt: 1,
    phase: 1,
    registration: 2,
};
const BETA: StageKey<'static> = StageKey {
    tenant: "beta",
    project: "beta-one",
    run: "T002",
    ..ALPHA
};

struct Worker {
    local: Placement,
    member: LocalMember,
    alpha: Option<StageTicket>,
    beta: Option<StageTicket>,
    reader: Option<LocalReader>,
    stale: bool,
}

impl Worker {
    fn new(node: u16) -> Checked<(Self, Identity)> {
        let manifest = plan();
        let local = manifest
            .members
            .iter()
            .find(|p| p.node == node)
            .copied()
            .ok_or("worker_node")?;
        let identity = Identity::new(&manifest, local, std::process::id());
        let member = LocalMember::new(manifest, local).map_err(|_| "worker_lease")?;
        Ok((
            Self {
                local,
                member,
                alpha: None,
                beta: None,
                reader: None,
                stale: false,
            },
            identity,
        ))
    }

    fn held(&self, ticket: &Option<StageTicket>) -> bool {
        ticket.as_ref().is_some_and(|t| self.member.held(t))
    }

    fn apply(&mut self, op: Op, now: u64) -> Result<Effect, MemberError> {
        let invalid = MemberError::WrongPhase;
        let a = self.alpha.as_ref().ok_or(invalid);
        match op {
            Op::Prepare if self.member.phase() == Phase::Reserved => {
                self.member.prepare(now)?;
                Ok(Effect::Prepared)
            }
            Op::Activate => {
                self.member.activate(now)?;
                Ok(Effect::Active)
            }
            Op::BeginBeta => {
                self.beta = Some(self.member.begin(BETA, now)?);
                Ok(Effect::Began)
            }
            Op::BeginAlpha if self.held(&self.beta) => {
                self.alpha = Some(self.member.begin(ALPHA, now)?);
                Ok(Effect::Began)
            }
            Op::Visible if !self.stale => {
                if self.member.visible(a?, ALPHA.registration, now)? {
                    Ok(Effect::Visible)
                } else {
                    Ok(Effect::Late)
                }
            }
            Op::Stale if self.local.node == 4 => match self.member.visible(a?, 1, now) {
                Err(MemberError::WrongBinding) => {
                    self.stale = true;
                    Ok(Effect::Stale)
                }
                _ => Err(invalid),
            },
            Op::Cancel => {
                self.member.cancel(a?, now)?;
                Ok(Effect::Cancelled)
            }
            Op::StopTransfer if self.stale => {
                self.member.transfer_done(a?, ALPHA.registration, now)?;
                Ok(Effect::TransferDone)
            }
            Op::FailedVerification if self.local.node == 4 && !self.stale => {
                self.member.transfer_done(a?, ALPHA.registration, now)?;
                Ok(Effect::TransferDone)
            }
            Op::Consume => {
                self.reader = Some(self.member.consume(a?, now)?);
                Ok(Effect::Consuming)
            }
            Op::FinishAlpha => match self.member.finish(a?, now) {
                Ok(()) => Ok(Effect::Finished),
                Err(MemberError::CleanupPending) => Ok(Effect::Pending),
                Err(e) => Err(e),
            },
            Op::DropReader => {
                drop(self.reader.take().ok_or(invalid)?);
                Ok(Effect::ReaderExited)
            }
            Op::FinishBeta if !self.held(&self.alpha) => {
                let b = self.beta.as_ref().ok_or(invalid)?;
                self.member.transfer_done(b, BETA.registration, now)?;
                self.member.finish(b, now)?;
                Ok(Effect::Finished)
            }
            Op::Release if matches!(self.member.phase(), Phase::Prepared | Phase::Active) => {
                self.member.fence();
                let returned = self.member.occupied() == 0 && self.reader.is_none();
                self.member.release(returned, now)?;
                Ok(Effect::Released)
            }
            Op::Lost if self.local.node == 4 && self.member.phase() == Phase::Prepared => {
                // Lose the local reservation without ever claiming cleanup.
                Ok(Effect::Lost)
            }
            _ => Err(invalid),
        }
    }
}

pub fn run() -> Checked<()> {
    // The parent enforces the whole assessment deadline. Also bound this
    // process if its controller stalls with an incomplete command on the pipe.
    let end = Instant::now() + super::DEADLINE;
    let (tx, rx) = sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let mut stdin = io::stdin().lock();
            for _ in 0..=super::MAX_STEPS {
                let message = read::<Request>(&mut stdin);
                let last = message.is_err()
                    || message
                        .as_ref()
                        .is_ok_and(|cmd| matches!(cmd.op, Some(Op::Release | Op::Lost)));
                if tx.send(message).is_err() || last {
                    break;
                }
            }
        })
        .map_err(|_| "worker_input")?;
    let next = || {
        let remaining = end
            .checked_duration_since(Instant::now())
            .ok_or("worker_timeout")?;
        rx.recv_timeout(remaining).map_err(|_| "worker_timeout")?
    };
    let mut stdout = io::stdout().lock();
    let first = next()?;
    if first != Request::hello(first.node) {
        return Err("worker_handshake");
    }
    let (mut worker, identity) = Worker::new(first.node)?;
    let mut response = Response {
        identity,
        request: first,
        effect: None,
        occupied: 0,
        alpha_held: false,
        beta_held: false,
    };
    write(&mut stdout, &response)?;
    for seq in 1..=super::MAX_STEPS {
        let cmd = next()?;
        if cmd.seq != seq
            || cmd.node != first.node
            || cmd.now < response.request.now
            || cmd.now >= response.identity.expires_ms
        {
            return Err("worker_order");
        }
        let op = cmd.op.ok_or("worker_operation")?;
        response.effect = Some(worker.apply(op, cmd.now).map_err(|_| "worker_transition")?);
        response.request = cmd;
        response.occupied = worker.member.occupied();
        response.alpha_held = worker.held(&worker.alpha);
        response.beta_held = worker.held(&worker.beta);
        write(&mut stdout, &response)?;
        if matches!(op, Op::Lost | Op::Release) {
            return Ok(());
        }
    }
    Err("worker_limit")
}
