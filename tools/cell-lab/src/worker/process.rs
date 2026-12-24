//! One request outstanding per anonymous pipe. The assessment deadline is
//! shared by all four workers and includes both pipe I/O and process exits.
use super::{Ack, Checked, Effect, Identity, Op, Request, Response, plan, read, write};
use std::{
    collections::HashSet,
    io::BufReader,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use warp_core::member::{Manifest, Placement};

struct Process {
    child: Child,
    local: Placement,
    identity: Identity,
    sender: Option<SyncSender<Request>>,
    receiver: Receiver<Checked<Response>>,
    bridge: Option<JoinHandle<()>>,
    seq: u16,
    terminal: bool,
    reaped: bool,
}

impl Process {
    fn spawn(exe: &Path, manifest: &Manifest, local: Placement) -> Checked<Self> {
        let (tx, requests) = sync_channel::<Request>(1);
        let (responses, rx) = sync_channel(1);
        let child = Command::new(exe)
            .arg("--cell-worker")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "worker_spawn")?;
        // Arm cleanup before any further fallible setup.
        let mut p = Self {
            identity: Identity::new(manifest, local, child.id()),
            child,
            local,
            sender: Some(tx),
            receiver: rx,
            bridge: None,
            seq: 0,
            terminal: false,
            reaped: false,
        };
        let mut stdin = p.child.stdin.take().ok_or("worker_stdin")?;
        let mut stdout = BufReader::new(p.child.stdout.take().ok_or("worker_stdout")?);
        p.bridge = Some(
            thread::Builder::new()
                .spawn(move || {
                    for cmd in requests {
                        let result = write(&mut stdin, &cmd).and_then(|()| read(&mut stdout));
                        let end = result.is_err() || matches!(cmd.op, Some(Op::Release | Op::Lost));
                        if responses.try_send(result).is_err() || end {
                            break;
                        }
                    }
                })
                .map_err(|_| "worker_bridge")?,
        );
        Ok(p)
    }

    fn call(&self, cmd: Request, deadline: Instant) -> Checked<Response> {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or("worker_timeout")?;
        self.sender
            .as_ref()
            .ok_or("worker_closed")?
            .try_send(cmd)
            .map_err(|_| "worker_pipe")?;
        let reply = self
            .receiver
            .recv_timeout(remaining)
            .map_err(|_| "worker_timeout")??;
        reply.check(&self.identity, cmd)?;
        Ok(reply)
    }

    fn exchange(&mut self, op: Op, now: u64, deadline: Instant) -> Checked<Ack> {
        if self.terminal || self.seq >= super::MAX_STEPS {
            return Err("worker_closed");
        }
        let cmd = Request {
            node: self.local.node,
            seq: self.seq + 1,
            now,
            op: Some(op),
        };
        let r = self.call(cmd, deadline)?;
        let effect = r.effect.ok_or("worker_effect")?;
        self.seq = cmd.seq;
        self.terminal = matches!(op, Op::Release | Op::Lost);
        if op == Op::Lost {
            self.wait(deadline)?;
        }
        let (node, generation, devices) = r.identity.local;
        Ok(Ack {
            member: Placement {
                node,
                generation,
                devices,
            },
            effect,
            occupied: r.occupied,
            beta_held: r.beta_held,
            alpha_held: r.alpha_held,
        })
    }

    fn wait(&mut self, deadline: Instant) -> Checked<()> {
        if !self.terminal {
            return Err("worker_not_finished");
        }
        while !self.reaped {
            if let Some(status) = self.child.try_wait().map_err(|_| "worker_exit")? {
                self.reaped = true;
                if !status.success() {
                    return Err("worker_failed");
                }
                break;
            }
            if Instant::now() >= deadline {
                return Err("worker_timeout");
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.sender.take();
        if !self.reaped {
            // Use only the original Child. A failed worker provides no cleanup fact.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(bridge) = self.bridge.take() {
            let _ = bridge.join();
        }
    }
}

pub struct Fleet {
    processes: Vec<Process>,
    distinct: usize,
    deadline: Instant,
}

impl Fleet {
    pub fn spawn(manifest: &Manifest) -> Checked<Self> {
        if manifest != &plan() {
            return Err("worker_manifest");
        }
        let deadline = Instant::now() + super::DEADLINE;
        let exe = std::env::current_exe().map_err(|_| "worker_executable")?;
        let mut processes = Vec::with_capacity(manifest.members.len());
        for &local in &manifest.members {
            processes.push(Process::spawn(&exe, manifest, local)?);
        }
        let mut ids = HashSet::new();
        // All four must be alive before any member can prepare.
        for p in &processes {
            let ready = p.call(Request::hello(p.local.node), deadline)?;
            if !ids.insert(ready.identity.pid) {
                return Err("worker_handshake");
            }
        }
        Ok(Self {
            processes,
            distinct: ids.len(),
            deadline,
        })
    }

    pub fn spawned(&self) -> usize {
        self.processes.len()
    }

    pub fn exchange(&mut self, node: u16, op: Op, now: u64) -> Checked<Ack> {
        let answer = self
            .processes
            .iter_mut()
            .find(|p| p.local.node == node)
            .ok_or("worker_node")
            .and_then(|p| p.exchange(op, now, self.deadline));
        if answer.is_err() {
            self.processes.clear();
        }
        answer
    }

    pub fn finish(mut self) -> Checked<(usize, usize)> {
        if self.spawned() != 4 {
            return Err("worker_count");
        }
        for p in &mut self.processes {
            p.wait(self.deadline)?;
        }
        let reaped = self.processes.iter().filter(|p| p.reaped).count();
        Ok((self.distinct, reaped))
    }
}

impl Response {
    // Equal totals must not disguise the loss of the other tenant's hold.
    pub(super) fn check(&self, expected: &Identity, cmd: Request) -> Checked<()> {
        if &self.identity != expected
            || self.request != cmd
            || self.occupied != usize::from(self.alpha_held) + usize::from(self.beta_held)
        {
            return Err("worker_identity");
        }
        let holds = match (cmd.op, self.effect) {
            (None, None)
            | (Some(Op::Prepare), Some(Effect::Prepared))
            | (Some(Op::Activate), Some(Effect::Active))
            | (Some(Op::FinishBeta), Some(Effect::Finished))
            | (Some(Op::Release), Some(Effect::Released))
            | (Some(Op::Lost), Some(Effect::Lost)) => (false, false),
            (Some(Op::BeginBeta), Some(Effect::Began))
            | (Some(Op::FinishAlpha), Some(Effect::Finished)) => (false, true),
            (Some(Op::BeginAlpha), Some(Effect::Began))
            | (Some(Op::Visible), Some(Effect::Visible | Effect::Late))
            | (Some(Op::Stale), Some(Effect::Stale))
            | (Some(Op::Cancel), Some(Effect::Cancelled))
            | (Some(Op::FailedVerification), Some(Effect::TransferDone))
            | (Some(Op::StopTransfer), Some(Effect::TransferDone))
            | (Some(Op::Consume), Some(Effect::Consuming))
            | (Some(Op::DropReader), Some(Effect::ReaderExited))
            | (Some(Op::FinishAlpha), Some(Effect::Pending)) => (true, true),
            _ => return Err("worker_effect"),
        };
        if (self.alpha_held, self.beta_held) != holds {
            return Err("worker_balance");
        }
        Ok(())
    }
}
