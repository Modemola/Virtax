//! Machines: the one the person is in, and the copies made of it.

use std::error::Error;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::sync::mpsc::error::SendTimeoutError;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;
use virtax::{
    Arrival, Client, DiskId, Egress, Ended, Exec, KeptInput, Machine, MachineId, Net, Phase, PointId, RemoveDisks, Terminal,
    Typed, Written,
};

/// For the tests: ALREADY_STOP_AT names a step, and there this program is killed; or it is held still, for NAME:pause.
pub fn reach(step: &str) {
    let Ok(wanted) = std::env::var("ALREADY_STOP_AT") else {
        return;
    };
    let signal = match wanted.strip_prefix(step) {
        Some("") => libc::SIGKILL,
        Some(":pause") => libc::SIGSTOP,
        _ => return,
    };
    // SAFETY: a plain signal, to this program.
    unsafe { libc::raise(signal) };
}

pub type Failed = Box<dyn Error + Send + Sync>;

/// How much of the cluster's storage is left free, in GiB, unless ALREADY_ROOM says otherwise. Each copy that was kept holds
/// some of it for good, and when there is none left the person's own machine waits at its next write.
const ROOM: u64 = 2;

/// Says so when there is too little storage for another copy.
async fn has_room(client: &Client) -> Result<(), Failed> {
    // Who may not ask is not kept from working.
    let Ok(pool) = client.pool().await else {
        return Ok(());
    };
    let room = std::env::var("ALREADY_ROOM").ok().and_then(|room| room.parse().ok());
    let least = pool.reserve.get().saturating_add(room.unwrap_or(ROOM) << 30);
    let free: u64 = pool
        .volumes
        .iter()
        .map(|volume| volume.size.get().saturating_sub(volume.used.get()))
        .sum();
    if free < least {
        return Err(format!(
            "the cluster's storage is nearly full: {:.1} GiB free, and {:.1} are left alone",
            free as f64 / GIB,
            least as f64 / GIB
        )
        .into());
    }
    Ok(())
}

const GIB: f64 = (1_u64 << 30) as f64;

/// How long a full way to a machine is waited for.
const STUCK: Duration = Duration::from_secs(20);
/// How long a copy may take to be made.
const MAKING: Duration = Duration::from_secs(30);

/// Each copy leaves one more layer in the memory of the machine and has that many itself. Virtax holds 64 at most: with as many
/// no copy can be made any more. It makes few of them again by itself, but only of what no other machine shares; so a
/// machine with this many is left alone for a while ([`REST`]) before the next copy.
pub const LAYERS: u32 = 40;
/// How long Virtax may take for that, once all copies are gone.
pub const REST: Duration = Duration::from_secs(6);

/// The label of every machine made here.
const LABEL: &str = "already";
/// A copy, not used yet, to be cleared away.
const COPY: &str = "copy";
/// The session went on in it. It has its way out; its names may be missing, and the machine before it may still run.
const SWITCHED: &str = "switched";
/// The session went on in it, and everything is done.
const DONE: &str = "session";
/// The label that says in which machine the session began.
const SESSION: &str = "already-session";
const SHELL: &str = "already-shell";
const AGENT: &str = "already-agent";
const HOOKS: &[u8] = include_bytes!("../../shell/bash.sh");

/// Which world something comes from: 0 for the machine the session began in, else the copy's number.
pub type WorldId = u64;

#[derive(Debug)]
pub enum Heard {
    Shell(WorldId, Vec<u8>),
    ShellEnded(WorldId, String),
    /// Time to see whether the machine was left alone for long enough.
    Rested,
    Agent(WorldId, String),
    AgentEnded(WorldId),
}

/// A machine with its terminal and its agent joined.
pub struct World {
    pub id: WorldId,
    pub machine: Machine,
    /// The point it was started from.
    pub point: Option<PointId>,
    /// How many layers its memory may have by now.
    pub layers: u32,
    shell: mpsc::Sender<Typed>,
    agent: mpsc::Sender<Typed>,
}

type Wrote = std::pin::Pin<Box<dyn tokio_stream::Stream<Item = Result<Written, virtax::Error>> + Send>>;

/// A command a machine holds, joined from what it writes next.
struct Held {
    typed: mpsc::Sender<Typed>,
    wrote: Wrote,
}

impl Held {
    /// Gives again what it wrote after its first `had` bytes. None when the machine holds no command of that name.
    async fn of(client: &Client, machine: &MachineId, name: &str, had: u64) -> Result<Option<Self>, virtax::Error> {
        let (typed, given) = mpsc::channel(256);
        let joined = client
            .machine(machine)
            .join_again(name, had, &KeptInput::new(), ReceiverStream::new(given))
            .await;
        let gone = |error: &virtax::Error| matches!(error, virtax::Error::Missing(virtax::Missing::NoSuchExec { .. }));
        let mut wrote = match joined {
            Ok(wrote) => wrote,
            Err(error) if gone(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        // A refusal may come in the stream, in place of its first word.
        match wrote.next().await {
            Some(Err(error)) if gone(&error) => Ok(None),
            Some(Err(error)) => Err(error),
            None => Ok(None),
            Some(Ok(first)) => Ok(Some(Self {
                typed,
                wrote: Box::pin(tokio_stream::iter([Ok(first)]).chain(wrote)),
            })),
        }
    }
}

/// Had everything: a join then goes on from now.
const NOW: u64 = u64::MAX;

/// Whether a command of that name still runs. One that has ended is remembered for a while, and its end comes at once.
async fn runs(client: &Client, machine: &MachineId, name: &str) -> Result<bool, virtax::Error> {
    let Some(mut held) = Held::of(client, machine, name, NOW).await? else {
        return Ok(false);
    };
    let next = tokio::time::timeout(Duration::from_millis(200), held.wrote.next()).await;
    Ok(!matches!(next, Ok(Some(Ok(Written::Exited(_))) | None)))
}

/// Whether the machine has the shell this is made for: a small image may have none.
async fn has_bash(client: &Client, machine: &MachineId) -> Result<bool, virtax::Error> {
    let command = Exec::new(["bash", "-c", ":"]);
    let mut wrote = client.machine(machine).exec(command, tokio_stream::empty()).await?;
    while let Some(written) = wrote.next().await {
        if let Written::Exited(ended) = written? {
            return Ok(ended == Ended::Code(0));
        }
    }
    Ok(true)
}

impl World {
    /// Goes into a machine: takes up the session there is, or starts one. True when it took one up.
    pub async fn enter(
        client: &Client,
        machine: Machine,
        size: Terminal,
        agent: &crate::Agent,
        heard: &mpsc::Sender<Heard>,
    ) -> Result<(Self, bool), Failed> {
        let handle = client.machine(&machine.id);
        // Each is taken up if it runs there, and started if not; any other failure is told.
        let shell_runs = runs(client, &machine.id, SHELL).await?;
        let agent_runs = runs(client, &machine.id, AGENT).await?;
        if !shell_runs && !has_bash(client, &machine.id).await? {
            return Err(format!(
                "{} has no bash, which Already needs; nothing was changed in it",
                machine.id
            )
            .into());
        }
        if !agent_runs {
            let program = agent.of(machine.needs.architecture)?.to_vec();
            handle.fs().mkdir("/.already", Some(0o755)).await?;
            for (path, bytes, mode) in [
                ("/.already/agent", program, 0o755),
                ("/.already/bash.sh", HOOKS.to_vec(), 0o644),
            ] {
                handle
                    .fs()
                    .write(path, tokio_stream::once(bytes), Some(mode), None)
                    .await?;
            }
        }
        // All it still has of what was written, from the beginning: that draws the screen again, and its marks say
        // whether the shell is at a prompt.
        let held = if shell_runs {
            Held::of(client, &machine.id, SHELL, 0).await?
        } else {
            None
        };
        let agent_held = if agent_runs {
            Held::of(client, &machine.id, AGENT, NOW).await?
        } else {
            None
        };
        let shell = match held {
            Some(held) => {
                let _ = held.typed.send(Typed::Resize(size)).await;
                listen_shell(0, held.wrote, heard.clone());
                held.typed
            }
            None => {
                let (shell, keys) = mpsc::channel(256);
                let term = std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".into());
                let command = Exec::new(["bash", "--rcfile", "/.already/bash.sh", "-i"])
                    .name(SHELL)
                    .keep()
                    .terminal(size)
                    .env("TERM", term);
                listen_shell(0, handle.exec(command, ReceiverStream::new(keys)).await?, heard.clone());
                shell
            }
        };
        let agent = match agent_held {
            Some(held) => {
                listen_agent(0, held.wrote, heard.clone());
                // A program that was killed may have held it still for good, just before the session would have moved.
                let _ = held.typed.send(Typed::Chunk(b"release\n".to_vec())).await;
                held.typed
            }
            None => {
                let (agent, orders) = mpsc::channel(256);
                let command = Exec::new(["/.already/agent"]).name(AGENT).keep();
                listen_agent(
                    0,
                    handle.exec(command, ReceiverStream::new(orders)).await?,
                    heard.clone(),
                );
                agent
            }
        };
        // A copy of an earlier session's may be of many copies already; nobody says.
        let layers = if machine.labels.contains_key(LABEL) {
            LAYERS - 5
        } else {
            1
        };
        Ok((
            Self {
                id: 0,
                machine,
                point: None,
                layers,
                shell,
                agent,
            },
            shell_runs,
        ))
    }

    /// Takes up the terminal and the agent a machine holds, from what they write next.
    async fn join(
        client: &Client,
        id: WorldId,
        machine: Machine,
        point: Option<PointId>,
        heard: &mpsc::Sender<Heard>,
    ) -> Result<Self, virtax::Error> {
        let missing = |name: &str| virtax::Error::Missing(virtax::Missing::NoSuchExec { exec: name.to_owned() });
        let shell = Held::of(client, &machine.id, SHELL, NOW)
            .await?
            .ok_or_else(|| missing(SHELL))?;
        let agent = Held::of(client, &machine.id, AGENT, NOW)
            .await?
            .ok_or_else(|| missing(AGENT))?;
        listen_shell(id, shell.wrote, heard.clone());
        listen_agent(id, agent.wrote, heard.clone());
        Ok(Self {
            id,
            machine,
            point,
            layers: 1,
            shell: shell.typed,
            agent: agent.typed,
        })
    }

    pub async fn write(&self, client: &Client, path: &str, bytes: Vec<u8>) -> Result<(), virtax::Error> {
        let machine = client.machine(&self.machine.id);
        machine
            .fs()
            .write(path, tokio_stream::once(bytes), Some(0o600), None)
            .await
            .map(|_| ())
    }

    /// Fails when nothing it is given gets there any more: the person must be able to leave then.
    pub async fn shell(&self, typed: Typed) -> Result<(), Failed> {
        match self.shell.send_timeout(typed, STUCK).await {
            // One that has ended says so itself.
            Ok(()) | Err(SendTimeoutError::Closed(_)) => Ok(()),
            Err(SendTimeoutError::Timeout(_)) => Err("the machine takes no more keys".into()),
        }
    }

    /// Should an order not get there, no answer comes, and that is seen.
    pub async fn agent(&self, order: String) {
        let order = Typed::Chunk((order + "\n").into_bytes());
        let _ = self.agent.send_timeout(order, STUCK).await;
    }

    /// A copy of this machine as it is now, that nothing can leave.
    pub fn copy(
        &self,
        client: &Client,
        id: WorldId,
        name: String,
        began: String,
        heard: &mpsc::Sender<Heard>,
    ) -> impl Future<Output = Result<Self, Failed>> + Send + 'static {
        let (all, whole, session) = (client.clone(), name.clone(), began.clone());
        let made = self.make(client, id, name, began, heard);
        async move {
            let made = match tokio::time::timeout(MAKING, made).await {
                Ok(made) => made,
                Err(_) => Err("making the copy took too long".into()),
            };
            if made.is_err() {
                // What there is of it by now, also what the cluster made without its answer getting here.
                clear(&all, &session, &whole).await;
            }
            made
        }
    }

    fn make(
        &self,
        client: &Client,
        id: WorldId,
        name: String,
        began: String,
        heard: &mpsc::Sender<Heard>,
    ) -> impl Future<Output = Result<Self, Failed>> + Send + 'static {
        let (client, source, heard) = (client.clone(), self.machine.clone(), heard.clone());
        async move {
            if source.shape.blocks().any(|block| !block.is_boot()) {
                return Err("a machine with more than its boot disk cannot be copied yet".into());
            }
            has_room(&client).await?;
            let taken = client.machine(&source.id).capture().name(&name).await?;
            let point = taken.id.clone();
            reach("point");
            let machine = {
                // Not until the point is ready: that is once its memory is saved to the pool, for other workers, which
                // takes seconds after much was written. On this worker a machine starts from it before that, and
                // only the disk is waited for.
                let boot = taken.disk("boot").ok_or("the point has no boot disk")?.clone();
                client.disk(&boot).ready().await?;
                let disk = client.disk(&boot).copy().name(&name).wait().await?;
                reach("disk");
                let mut create = client
                    .machines()
                    .create_from_point(&point, &disk.id)
                    .name(&name)
                    .label(LABEL, COPY)
                    .label(SESSION, &began);
                for net in source.shape.nets() {
                    create = create.net(Net::new(net.name.clone(), net.network.clone()).egress(Egress::Nothing));
                }
                match create.wait().await {
                    Ok(Arrival::Arrived(machine)) => machine,
                    Ok(other) => return Err(format!("the copy did not start: {other:?}").into()),
                    Err(error) => return Err(error.into()),
                }
            };
            reach("made");
            let mut tries = 0;
            loop {
                match Self::join(&client, id, machine.clone(), Some(point.clone()), &heard).await {
                    Ok(world) => return Ok(world),
                    Err(error) if tries == 100 => return Err(error.into()),
                    Err(_) => tries += 1,
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }

    /// Has it take the place of another: it reaches what that one could, is found by its names, and is told apart from
    /// the copies that may be cleared away.
    pub fn open(
        &self,
        client: &Client,
        like: &Machine,
        began: &str,
    ) -> impl Future<Output = Result<(), Failed>> + Send + 'static {
        let handle = client.machine(&self.machine.id);
        let nets: Vec<Net> = like.shape.nets().cloned().collect();
        let mut labels = like.labels.clone();
        labels.insert(LABEL.to_owned(), SWITCHED.to_owned());
        labels.insert(SESSION.to_owned(), began.to_owned());
        async move {
            // What the person waits for goes first.
            for net in &nets {
                handle.egress(&net.name, net.egress.clone()).await?;
            }
            reach("open");
            handle.update().labels(labels).await?;
            reach("labelled");
            for net in nets.into_iter().filter(|net| !net.names.is_empty()) {
                handle.names(&net.name, net.names).await?;
            }
            Ok(())
        }
    }
}

/// Says that all of a switch is done: see [`SWITCHED`].
pub async fn done(client: &Client, session: &Machine, began: &str) -> Result<(), virtax::Error> {
    let mut labels = session.labels.clone();
    labels.insert(LABEL.to_owned(), DONE.to_owned());
    labels.insert(SESSION.to_owned(), began.to_owned());
    client.machine(&session.id).update().labels(labels).await.map(|_| ())
}

/// Whether a program was ended between a switch into this machine and the last thing to be done for it.
pub fn half_done(machine: &Machine) -> bool {
    machine.labels.get(LABEL).is_some_and(|label| label != DONE)
}

/// Whether a machine is a copy made for the session that began in this one. No other is ever removed.
pub fn made_here(machine: &Machine, began: &str) -> bool {
    machine.name.starts_with(&format!("{began}-already-"))
}

/// What a program that was killed left behind in this session.
#[derive(Default)]
pub struct Left {
    pub machines: Vec<MachineId>,
    pub points: Vec<PointId>,
    pub disks: Vec<DiskId>,
    /// The point of the machine the session is in.
    pub own: Option<PointId>,
}

/// All that was made for this session but the machine it is in, and what this program makes, whose names begin with
/// `ours`. To be asked for once the session is taken up, when no other program works in it.
pub async fn left(client: &Client, began: &str, now: &Machine, ours: &str) -> Result<Left, virtax::Error> {
    let made = format!("{began}-already-");
    let theirs = |name: &str| name.starts_with(&made) && !name.starts_with(ours);
    // A disk in use goes with its machine.
    let (machines, points, disks) = tokio::try_join!(
        client.machines().list().label(SESSION, began).into_future(),
        client.points().list().into_future(),
        client.disks().list().unused().into_future(),
    )?;
    let mut left = Left::default();
    let mut moved_on = Vec::new();
    for machine in machines {
        if machine.id != now.id && made_here(&machine, began) && !machine.name.starts_with(ours) {
            // One a session went on in after this one: another program was at work until a moment ago.
            if machine.made > now.made && machine.labels.get(LABEL).is_some_and(|label| label != COPY) {
                moved_on.push(machine.name);
            } else {
                left.machines.push(machine.id);
            }
        }
    }
    for point in points
        .into_iter()
        .filter(|it| theirs(&it.name) && !moved_on.contains(&it.name))
    {
        if point.name == now.name {
            left.own = Some(point.id);
        } else {
            left.points.push(point.id);
        }
    }
    left.disks = disks
        .into_iter()
        .filter(|it| theirs(&it.name))
        .map(|it| it.id)
        .collect();
    Ok(left)
}

impl Left {
    pub async fn remove(self, client: &Client) {
        for machine in &self.machines {
            remove(client, machine, None).await;
        }
        for point in &self.points {
            let _ = client.point(point).remove().await;
        }
        for disk in &self.disks {
            let _ = client.disk(disk).remove().await;
        }
    }
}

/// The machine a session is in: where it was put down here, or by the cluster's word where it went on, for one that was
/// taken up from another computer; whichever was made last. Else the one it began in.
pub async fn place(client: &Client, began: &str, noted: Option<&str>) -> Result<Machine, virtax::Error> {
    let machines = client.machines();
    let mut all = machines.list().label(SESSION, began).await?;
    all.retain(|it| it.labels.get(LABEL).is_some_and(|label| label != COPY));
    if let Some(noted) = noted {
        match machines.get(noted).await {
            Ok(machine) => all.push(machine),
            Err(virtax::Error::Missing(_)) => {}
            Err(error) => return Err(error),
        }
    }
    match all.into_iter().max_by_key(|it| it.made) {
        Some(machine) => Ok(machine),
        None => machines.get(began).await,
    }
}

/// Waits for a machine that was held still while it was copied.
pub async fn runs_again(client: &Client, machine: Machine) -> Result<Machine, Failed> {
    let mut machine = client.machines().get(machine.id.as_ref()).await?;
    for _ in 0..50 {
        if machine.phase == Phase::Running {
            return Ok(machine);
        }
        // One that is paused may be only for a moment.
        if machine.phase == machine.wanted && machine.phase != Phase::Paused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        machine = client.machines().get(machine.id.as_ref()).await?;
    }
    Err(format!(
        "the session is in {}, which does not run: it is {:?}",
        machine.id, machine.phase
    )
    .into())
}

/// Removes all there is of a copy by its name.
async fn clear(client: &Client, began: &str, name: &str) {
    if let Ok(machines) = client.machines().list().label(SESSION, began).await {
        for machine in machines.iter().filter(|it| it.name == name) {
            remove(client, &machine.id, None).await;
        }
    }
    if let Ok(points) = client.points().list().await {
        for point in points.iter().filter(|it| it.name == name) {
            let _ = client.point(&point.id).remove().await;
        }
    }
    if let Ok(disks) = client.disks().list().unused().await {
        for disk in disks.iter().filter(|it| it.name == name) {
            let _ = client.disk(&disk.id).remove().await;
        }
    }
}

/// Ends a machine and removes it with its boot disk, and the point it came from.
pub async fn remove(client: &Client, machine: &MachineId, point: Option<&PointId>) {
    let handle = client.machine(machine);
    // Only one that is stopped can be removed, and either may fail for a moment.
    for wait in [0, 1, 3] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let _ = handle.stop().force().wait().await;
        if let Ok(_) | Err(virtax::Error::Missing(_)) = handle.remove().disks(RemoveDisks::Boot).await {
            break;
        }
    }
    if let Some(point) = point {
        let _ = client.point(point).remove().await;
    }
}

fn listen_shell(id: WorldId, mut wrote: Wrote, heard: mpsc::Sender<Heard>) {
    tokio::spawn(async move {
        let why = loop {
            match wrote.next().await {
                Some(Ok(Written::Output(bytes) | Written::Errors(bytes))) => {
                    if heard.send(Heard::Shell(id, bytes)).await.is_err() {
                        return;
                    }
                }
                Some(Ok(Written::Exited(_))) => break String::new(),
                Some(Ok(Written::Taken)) => break "another terminal took this session".to_owned(),
                Some(Ok(_)) => {}
                Some(Err(error)) => break error.to_string(),
                None => break "the connection ended".to_owned(),
            }
        };
        let _ = heard.send(Heard::ShellEnded(id, why)).await;
    });
}

fn listen_agent(id: WorldId, mut wrote: Wrote, heard: mpsc::Sender<Heard>) {
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Some(Ok(said)) = wrote.next().await {
            let Written::Output(bytes) = said else { continue };
            held.extend(bytes);
            while let Some(end) = held.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = held.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line).trim().to_owned();
                if heard.send(Heard::Agent(id, line)).await.is_err() {
                    return;
                }
            }
        }
        let _ = heard.send(Heard::AgentEnded(id)).await;
    });
}
