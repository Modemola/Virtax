//! Machines: the one the person is in, and the copies made of it.

use std::error::Error;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;
use virtax::{
    Arrival, Client, Egress, Exec, KeptInput, Machine, MachineId, Net, PointId, RemoveDisks, Terminal, Typed, Written,
};

pub type Failed = Box<dyn Error + Send + Sync>;

/// The label of every machine made here: `copy`, or `session` once a session went on in it.
const LABEL: &str = "already";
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
    Agent(WorldId, String),
    AgentEnded(WorldId),
}

/// A machine with its terminal and its agent joined.
pub struct World {
    pub id: WorldId,
    pub machine: Machine,
    /// The point it was started from.
    pub point: Option<PointId>,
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

impl World {
    /// Goes into a machine: takes up the session there is, or starts one. True when it took one up.
    pub async fn enter(
        client: &Client,
        machine: Machine,
        size: Terminal,
        agent: &[u8],
        heard: &mpsc::Sender<Heard>,
    ) -> Result<(Self, bool), Failed> {
        let handle = client.machine(&machine.id);
        // Each is taken up if it runs there, and started if not; any other failure is told.
        let shell_runs = runs(client, &machine.id, SHELL).await?;
        let agent_runs = runs(client, &machine.id, AGENT).await?;
        if !agent_runs {
            let program = agent.to_vec();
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
        Ok((
            Self {
                id: 0,
                machine,
                point: None,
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
            shell: shell.typed,
            agent: agent.typed,
        })
    }

    pub async fn shell(&self, typed: Typed) {
        let _ = self.shell.send(typed).await;
    }

    pub async fn agent(&self, order: String) {
        let _ = self.agent.send(Typed::Chunk((order + "\n").into_bytes())).await;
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
        let (client, source, heard) = (client.clone(), self.machine.clone(), heard.clone());
        async move {
            if source.shape.blocks().any(|block| !block.is_boot()) {
                return Err("a machine with more than its boot disk cannot be copied yet".into());
            }
            let taken = client.machine(&source.id).capture().name(&name).await?;
            let point = taken.id.clone();
            let made = async {
                // Not until the point is ready: that is once its memory is saved to the pool, for other workers, which
                // takes seconds after much was written. On this worker a machine starts from it before that, and
                // only the disk is waited for.
                let boot = taken.disk("boot").ok_or("the point has no boot disk")?.clone();
                client.disk(&boot).ready().await?;
                let disk = client.disk(&boot).copy().wait().await?;
                let mut create = client
                    .machines()
                    .create_from_point(&point, &disk.id)
                    .name(&name)
                    .label(LABEL, "copy")
                    .label(SESSION, &began);
                for net in source.shape.nets() {
                    create = create.net(Net::new(net.name.clone(), net.network.clone()).egress(Egress::Nothing));
                }
                match create.wait().await {
                    Ok(Arrival::Arrived(machine)) => Ok(machine),
                    Ok(other) => {
                        remove(&client, &other.machine().id, None).await;
                        Err(Failed::from(format!("the copy did not start: {other:?}")))
                    }
                    Err(error) => {
                        let _ = client.disk(&disk.id).remove().await;
                        Err(error.into())
                    }
                }
            };
            let machine = match made.await {
                Ok(machine) => machine,
                Err(error) => {
                    let _ = client.point(&point).remove().await;
                    return Err(error);
                }
            };
            let mut tries = 0;
            loop {
                match Self::join(&client, id, machine.clone(), Some(point.clone()), &heard).await {
                    Ok(world) => return Ok(world),
                    Err(error) if tries == 100 => {
                        remove(&client, &machine.id, Some(&point)).await;
                        return Err(error.into());
                    }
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
        labels.insert(LABEL.to_owned(), "session".to_owned());
        labels.insert(SESSION.to_owned(), began.to_owned());
        async move {
            // What the person waits for goes first.
            for net in &nets {
                handle.egress(&net.name, net.egress.clone()).await?;
            }
            handle.update().labels(labels).await?;
            for net in nets.into_iter().filter(|net| !net.names.is_empty()) {
                handle.names(&net.name, net.names).await?;
            }
            Ok(())
        }
    }
}

/// Copies, with their points, that a program which was killed left behind in this session. To be asked for once the session is
/// taken up, when no other program works in it, and before any copy is made.
pub async fn left(client: &Client, began: &str) -> Result<Vec<(MachineId, Option<PointId>)>, virtax::Error> {
    let machines = client
        .machines()
        .list()
        .label(LABEL, "copy")
        .label(SESSION, began)
        .await?;
    let points = client.points().list().await?;
    let point = |name: &str| {
        points
            .iter()
            .find(|point| point.name == name)
            .map(|point| point.id.clone())
    };
    Ok(machines
        .into_iter()
        .map(|machine| (machine.id, point(&machine.name)))
        .collect())
}

/// Where the session that began in this machine goes on, by the cluster's word: for one taken up from another computer.
pub async fn gone_on(client: &Client, began: &str) -> Result<Option<MachineId>, virtax::Error> {
    let list = client.machines().list().label(LABEL, "session").label(SESSION, began);
    Ok(list.await?.into_iter().max_by_key(|it| it.made).map(|it| it.id))
}

/// Ends a machine and removes it with its boot disk, and the point it came from.
pub async fn remove(client: &Client, machine: &MachineId, point: Option<&PointId>) {
    let handle = client.machine(machine);
    let _ = handle.stop().force().wait().await;
    let _ = handle.remove().disks(RemoveDisks::Boot).await;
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
