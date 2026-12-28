//! Carries out what [`Brain`] decides, and in [`ask`] what the person does.

pub mod ask;

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use already_core::brain::{Action, Brain, CopyId, Event, Timer};
use already_core::guess::History;
use already_core::marks::{ASK, CLEAR};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use virtax::{Client, Terminal, Typed};

use crate::world::{
    Failed, Heard, LAYERS, REST, World, WorldId, done, half_done, left, made_here, reach, remove, runs_again,
};
use crate::{Options, terminal};

/// What is kept between sessions.
fn state() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    state.join("already")
}

/// Which machine a session is in by now, by the machine it began in.
fn place(began: &str) -> PathBuf {
    state().join(began)
}

/// Written whole or not at all: a session must never be in two places.
fn settle(place: &PathBuf, machine: &str) -> std::io::Result<()> {
    if let Some(folder) = place.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = place.with_extension("new");
    let mut file = fs::File::create(&new)?;
    file.write_all(machine.as_bytes())?;
    file.sync_all()?;
    fs::rename(new, place)
}

/// What was learned in a session, for the next one. It may tell what the person does, so nobody else can read it.
fn keep(path: &PathBuf, learned: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("history-new");
    let _ = fs::remove_file(&new);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(learned.as_bytes())?;
    file.sync_all()?;
    fs::rename(new, path)
}

/// How long what a session wrote before may still be arriving, once it is taken up again.
const REPLAY: Duration = Duration::from_millis(300);

/// How many commands ahead are run, unless ALREADY_STEPS says otherwise. Each has a machine of its own.
const STEPS: usize = 3;

struct Run {
    /// When its Enter was typed, and when its command ended.
    began: Instant,
    ended: Option<Instant>,
}

struct Session {
    client: Client,
    began: String,
    /// What the names of all this program makes begin with.
    ours: String,
    place: PathBuf,
    now: World,
    copies: HashMap<CopyId, World>,
    /// Which machine each wanted copy is of.
    of: HashMap<CopyId, WorldId>,
    /// Those to be made once the machine has been left alone for a while, and since when it is.
    later: Vec<(CopyId, WorldId)>,
    alone: Option<Instant>,
    /// Why the last copy could not be made.
    failed: Option<String>,
    /// How many are being made, those no longer wanted too.
    made_yet: usize,
    runs: HashMap<CopyId, Run>,
    /// Without an agent nothing can be checked, so nothing is guessed.
    blind: bool,
    heard: mpsc::Sender<Heard>,
    made: mpsc::Sender<(CopyId, Result<World, Failed>)>,
    timers: mpsc::Sender<Timer>,
    clearing: JoinSet<()>,
    /// The machine was told to hold still, and not yet to go on.
    held: bool,
    log: Option<fs::File>,
    start: Instant,
    entered: Instant,
    switches: u32,
    refused: u32,
    saved: Duration,
}

/// How long a machine may take until the copies ordered earlier are made.
const SETTLES: Duration = Duration::from_secs(20);

/// Whether something failed only because the machine is held still just now.
fn is_held(error: &Failed) -> bool {
    matches!(
        error.downcast_ref(),
        Some(virtax::Error::Conflict(virtax::Conflict::WrongPhase { .. }))
    )
}

/// A session, and all that is heard in it.
struct Opened {
    session: Session,
    hears: mpsc::Receiver<Heard>,
    makes: mpsc::Receiver<(CopyId, Result<World, Failed>)>,
    times: mpsc::Receiver<Timer>,
    /// It was there already.
    again: bool,
}

impl Session {
    /// Goes into the machine, or takes the session up where it is by now.
    async fn open(client: &Client, mut options: Options, size: Terminal) -> Result<Opened, Failed> {
        // It may be given by its name; what is made for the session is named by its id.
        match client.machines().get(options.machine.as_str()).await {
            Ok(machine) => options.machine = machine.id.as_ref().to_owned(),
            // It may be gone while the session goes on elsewhere.
            Err(virtax::Error::Missing(_)) => {}
            Err(error) => return Err(error.into()),
        }
        let place = place(&options.machine);
        let noted = fs::read_to_string(&place).ok();
        let machine = crate::world::place(client, &options.machine, noted.as_deref()).await?;
        let (made, makes) = mpsc::channel(16);
        let (timers, times) = mpsc::channel(64);
        // A copy the session before this one had ordered may still be made: the machine is held still for it at any moment.
        let until = Instant::now() + SETTLES;
        let (heard, hears, now, again) = loop {
            let machine = runs_again(client, machine.clone()).await?;
            reach("opening");
            // New each time: what a try that failed still hears goes nowhere.
            let (heard, hears) = mpsc::channel(1024);
            match World::enter(client, machine, size, &options.agent, &heard).await {
                Ok((now, again)) => break (heard, hears, now, again),
                Err(error) if is_held(&error) && Instant::now() < until => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Err(error) => return Err(error),
            }
        };
        let mut session = Session {
            client: client.clone(),
            ours: ours(&options.machine),
            began: options.machine,
            place,
            now,
            copies: HashMap::new(),
            of: HashMap::new(),
            later: Vec::new(),
            alone: None,
            failed: None,
            made_yet: 0,
            runs: HashMap::new(),
            // For comparing: the same terminal, that never guesses.
            blind: std::env::var_os("ALREADY_NEVER").is_some(),
            heard,
            made,
            timers,
            clearing: JoinSet::new(),
            held: false,
            log: options.log.map(fs::File::create).transpose()?,
            start: Instant::now(),
            entered: Instant::now(),
            switches: 0,
            refused: 0,
            saved: Duration::ZERO,
        };
        if half_done(&session.now.machine) {
            session.finish_switch().await?;
        }
        session.clear_left().await;
        Ok(Opened {
            session,
            hears,
            makes,
            times,
            again,
        })
    }
}

pub async fn run(client: &Client, options: Options) -> Result<String, Failed> {
    let mut size = terminal::size();
    let Opened {
        mut session,
        mut hears,
        mut makes,
        mut times,
        again,
    } = Session::open(client, options, size).await?;
    let learned = session.place.with_file_name(format!("{}.history", session.began));
    let history = History::read(&fs::read_to_string(&learned).unwrap_or_default());
    let raw = terminal::Raw::new()?;
    let mut keys = terminal::keys();
    let mut resized = signal(SignalKind::window_change())?;
    // It may have changed while the session was opened, when nobody listened.
    let new = terminal::size();
    if new != size {
        size = new;
        session.now.shell(Typed::Resize(size)).await?;
    }
    let mut hung_up = signal(SignalKind::hangup())?;
    let mut ended = signal(SignalKind::terminate())?;
    let steps = std::env::var("ALREADY_STEPS").ok().and_then(|steps| steps.parse().ok());
    let mut brain = Brain::guessing(
        steps.unwrap_or(STEPS),
        history,
        std::env::var_os("ALREADY_HIDE").is_some(),
    );
    if again {
        brain.replay();
        session
            .act(Action::After(REPLAY.as_millis() as u64, Timer::Replayed))
            .await?;
    }
    let why = 'all: loop {
        let event = tokio::select! {
            typed = keys.recv() => match typed {
                // The terminal's answers to questions in what is shown again were given long ago.
                Some(bytes) if again && bytes.starts_with(b"\x1b") && session.start.elapsed() < REPLAY => None,
                Some(bytes) => {
                    session.entered = Instant::now();
                    Some(Event::Typed(bytes))
                }
                None => break String::new(),
            },
            Some(heard) = hears.recv() => match heard {
                Heard::ShellEnded(id, why) if id == session.now.id => break why,
                heard => session.hear(heard).await,
            },
            Some((id, made)) = makes.recv() => session.made(id, made).await,
            Some(timer) = times.recv() => Some(Event::Timer(timer)),
            _ = resized.recv() => {
                let new = terminal::size();
                if new == size { None } else {
                    size = new;
                    if let Err(error) = session.now.shell(Typed::Resize(size)).await {
                        break error.to_string();
                    }
                    Some(Event::Resized)
                }
            }
            _ = hung_up.recv() => break String::new(),
            _ = ended.recv() => break String::new(),
        };
        let Some(event) = event else { continue };
        brain.at(session.start.elapsed().as_millis() as u64);
        for action in brain.on(event) {
            // Even then, all that was made is cleared away below.
            if let Err(error) = session.act(action).await {
                break 'all error.to_string();
            }
        }
        if let Some(said) = brain.learned() {
            // Without it the next session only knows less.
            let _ = keep(&learned, &said);
        }
    };
    drop(raw);
    session.finish(&mut makes, &mut hears).await;
    if !why.is_empty() {
        eprintln!("\r\nalready: {why}");
    }
    Ok(format!(
        "already: {} commands had run before you asked, {:.1} s not waited; {} copies thrown away. The session is in {}.",
        session.switches,
        session.saved.as_secs_f64(),
        session.refused,
        session.now.machine.id,
    ))
}

/// Told apart from what a program before this one made by when it started.
fn ours(began: &str) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    format!("{began}-already-{}-", now.unwrap_or_default().as_millis())
}

/// Until what a killed program had asked for just before is there too.
const STILL_MADE: Duration = Duration::from_secs(10);

impl Session {
    /// Does what a killed program had not done yet for its last switch.
    async fn finish_switch(&mut self) -> Result<(), Failed> {
        // Its way out may be shut still; the machine the session began in knows how it should be.
        let like = self.client.machines().get(self.began.as_str()).await;
        let like = like.unwrap_or_else(|_| self.now.machine.clone());
        self.now.open(&self.client, &like, &self.began).await?;
        self.now.machine.shape.devices.clone_from(&like.shape.devices);
        self.now.machine.labels.clone_from(&like.labels);
        self.note("switch finished", "");
        let (client, now, began) = (self.client.clone(), self.now.machine.clone(), self.began.clone());
        self.clearing.spawn(async move {
            if like.id != now.id {
                let _ = client.machine(&like.id).stop().force().wait().await;
            }
            let _ = done(&client, &now, &began).await;
        });
        Ok(())
    }

    /// Removes what a killed program left, in the background: what there is now, and once more later.
    async fn clear_left(&mut self) {
        match left(&self.client, &self.began, &self.now.machine, &self.ours).await {
            Ok(mut found) => {
                self.now.point = found.own.take();
                for machine in &found.machines {
                    self.note("cleared", &format!(",\"machine\":\"{machine}\""));
                }
                let client = self.client.clone();
                self.clearing.spawn(async move { found.remove(&client).await });
            }
            Err(error) => eprintln!("already: cannot see what was left behind: {error}"),
        }
        let (client, began, ours) = (self.client.clone(), self.began.clone(), self.ours.clone());
        let now = self.now.machine.clone();
        // Not waited for when the person leaves: the next start clears it too.
        tokio::spawn(async move {
            tokio::time::sleep(STILL_MADE).await;
            if let Ok(found) = left(&client, &began, &now, &ours).await {
                found.remove(&client).await;
            }
        });
    }

    fn note(&mut self, what: &str, fields: &str) {
        if let Some(log) = &mut self.log {
            let at = self.start.elapsed().as_millis();
            // In one write: whoever reads along never finds half a line.
            let line = format!("{{\"at_ms\":{at},\"what\":\"{what}\"{fields}}}\n");
            let _ = log.write_all(line.as_bytes());
        }
    }

    async fn hear(&mut self, heard: Heard) -> Option<Event> {
        match heard {
            Heard::Shell(id, bytes) if id == self.now.id => Some(Event::Shown(bytes)),
            Heard::Shell(id, bytes) => {
                if let Some(run) = self.runs.get_mut(&id)
                    && run.ended.is_none()
                    && bytes.windows(6).any(|w| w == b"\x1b]133;".as_slice())
                    && bytes.windows(7).any(|w| w == b"\x1b]133;D".as_slice())
                {
                    run.ended = Some(Instant::now());
                }
                Some(Event::CopyShown(id, bytes))
            }
            Heard::Agent(id, line) => self.agent_said(id, &line).await,
            Heard::ShellEnded(id, _) | Heard::AgentEnded(id) if id != self.now.id => Some(Event::CopyFailed(id)),
            Heard::AgentEnded(_) => {
                self.blind = true;
                self.note("agent lost", "");
                None
            }
            // The one before, after a switch.
            Heard::ShellEnded(..) => None,
            Heard::Rested => {
                self.rested().await;
                None
            }
        }
    }

    async fn agent_said(&mut self, from: u64, line: &str) -> Option<Event> {
        let mut words = line.splitn(3, ' ');
        let (what, id, why) = (
            words.next()?,
            words.next()?.parse().ok()?,
            words.next().unwrap_or_default(),
        );
        match what {
            // The baseline is taken in the machine to be copied.
            "marked" if self.of.get(&id) == Some(&from) => {
                let name = format!("{}{id}", self.ours);
                self.world_mut(from)?.layers += 1;
                let copy = self
                    .world(from)?
                    .copy(&self.client, id, name, self.began.clone(), &self.heard);
                let made = self.made.clone();
                self.made_yet += 1;
                tokio::spawn(async move {
                    let _ = made.send((id, copy.await)).await;
                });
                None
            }
            // Only what was copied is heard: the one the person is in, or a copy. The copy made of it has the same agent
            // with the same baseline, and says so of itself as soon as the guess runs there.
            "changed" if self.of.get(&id) == Some(&from) => {
                self.note("changed", &format!(",\"copy\":{id},\"why\":{why:?}"));
                Some(Event::Changed(id))
            }
            "held" if from == self.now.id => {
                if why != "same" {
                    self.note("changed", &format!(",\"copy\":{id},\"why\":{why:?}"));
                }
                Some(Event::Held(id, why == "same"))
            }
            "pages" if from == self.now.id => {
                let mut said = why.split(' ').map(str::parse);
                Some(Event::Counted(said.next()?.ok()?, said.next()?.ok()?))
            }
            "cost" if from == id => {
                self.note("page costs", &format!(",\"in\":{id},\"ns\":{why}"));
                Some(Event::PageCosts(why.parse().ok()?))
            }
            "condemned" if from == self.now.id => Some(Event::Condemned(id, why == "yes")),
            "looked" if from == id => Some(Event::Looked(id)),
            "files" if from == id => Some(Event::Files(id, why.to_owned())),
            "outside" if from == id => {
                self.note("answered", &format!(",\"for\":{id},\"outside\":{why:?}"));
                Some(Event::CopyKept(id, why == "no"))
            }
            _ => None,
        }
    }

    fn world(&self, id: WorldId) -> Option<&World> {
        if id == self.now.id {
            Some(&self.now)
        } else {
            self.copies.get(&id)
        }
    }

    fn world_mut(&mut self, id: WorldId) -> Option<&mut World> {
        if id == self.now.id {
            Some(&mut self.now)
        } else {
            self.copies.get_mut(&id)
        }
    }

    /// Sees whether the machine is the only one, and has been for long enough to have few layers again. To be called often.
    pub fn look_alone(&mut self) {
        self.swept();
        let alone = self.copies.is_empty()
            && self.made_yet == 0
            && self.clearing.is_empty()
            && self.of.keys().all(|id| self.later.iter().any(|(later, _)| later == id));
        if !alone {
            self.alone = None;
            return;
        }
        let since = self.alone.get_or_insert_with(Instant::now).elapsed();
        let early = self.now.layers >= LAYERS / 2 && since >= Duration::from_secs(1);
        if (early || self.now.layers >= LAYERS)
            && let Some(point) = self.now.point.take()
        {
            // The point it was started from holds its layers too. The machine goes on without it.
            let client = self.client.clone();
            self.clearing.spawn(async move {
                let _ = client.point(&point).remove().await;
            });
            self.alone = None;
        } else if since >= REST && self.now.point.is_none() {
            self.now.layers = 1;
        }
    }

    /// Whether the memory of a machine has too many layers for another copy.
    fn is_full(&mut self, of: WorldId) -> bool {
        self.look_alone();
        self.world(of).is_some_and(|world| world.layers >= LAYERS)
    }

    async fn rested(&mut self) {
        self.later.retain(|(copy, _)| self.of.contains_key(copy));
        for (copy, of) in std::mem::take(&mut self.later) {
            self.fork(copy, of).await;
        }
    }

    async fn fork(&mut self, copy: CopyId, of: WorldId) {
        self.later.push((copy, of));
        if self.is_full(of) {
            if self.later.len() == 1 {
                let heard = self.heard.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let _ = heard.send(Heard::Rested).await;
                });
            }
            return;
        }
        self.later.pop();
        self.alone = None;
        if let Some(world) = self.world(of) {
            world.agent(format!("mark {copy}")).await;
        }
    }

    async fn made(&mut self, id: CopyId, made: Result<World, Failed>) -> Option<Event> {
        self.made_yet -= 1;
        let wanted = self.of.contains_key(&id);
        match made {
            Ok(mut copy) if wanted => {
                // As many as what it is of had with it.
                copy.layers = self
                    .of
                    .get(&id)
                    .and_then(|of| self.world(*of))
                    .map_or(LAYERS, |of| of.layers);
                self.note("copied", &format!(",\"copy\":{id}"));
                copy.agent(format!("cost {id}")).await;
                self.copies.insert(id, copy);
                Some(Event::CopyReady(id))
            }
            Ok(copy) => {
                self.clear(copy);
                None
            }
            Err(error) => {
                // It may be that its memory has too many layers after all.
                if let Some(of) = self.of.get(&id).copied()
                    && let Some(world) = self.world_mut(of)
                {
                    world.layers = LAYERS;
                }
                self.note(
                    "copy failed",
                    &format!(",\"copy\":{id},\"why\":{:?}", error.to_string()),
                );
                self.failed = Some(error.to_string());
                wanted.then_some(Event::CopyFailed(id))
            }
        }
    }

    fn clear(&mut self, copy: World) {
        let client = self.client.clone();
        self.swept();
        self.clearing
            .spawn(async move { remove(&client, &copy.machine.id, copy.point.as_ref()).await });
    }

    /// Forgets what was cleared away: a session may last for days.
    fn swept(&mut self) {
        while self.clearing.try_join_next().is_some() {}
    }

    async fn act(&mut self, action: Action) -> Result<(), Failed> {
        match action {
            Action::Type(bytes) => self.now.shell(Typed::Chunk(bytes)).await?,
            Action::Show(bytes) => {
                let mut out = std::io::stdout().lock();
                out.write_all(&bytes)?;
                out.flush()?;
            }
            // Without an agent no baseline is taken, so no copy is ever made.
            Action::Fork { .. } if self.blind => {}
            Action::Fork { copy, of } => {
                self.note("copy", &format!(",\"copy\":{copy},\"of\":{of}"));
                self.of.insert(copy, of);
                self.fork(copy, of).await;
                if !self.later.is_empty() {
                    self.note("rest", &format!(",\"copy\":{copy},\"of\":{of}"));
                }
            }
            Action::TypeInCopy(id, bytes) => {
                if let Some(line) = bytes.strip_prefix(CLEAR).and_then(|it| it.strip_suffix(ASK)) {
                    let line = String::from_utf8_lossy(line).into_owned();
                    self.note("typed", &format!(",\"copy\":{id},\"line\":{line:?}"));
                }
                if bytes == b"\r" {
                    self.runs.insert(
                        id,
                        Run {
                            began: Instant::now(),
                            ended: None,
                        },
                    );
                    self.note("ahead", &format!(",\"copy\":{id}"));
                }
                if let Some(copy) = self.copies.get(&id) {
                    // Should it not get there, the copy says nothing, and that is seen.
                    let _ = copy.shell(Typed::Chunk(bytes)).await;
                }
            }
            Action::Discard(id, why) => {
                self.refused += 1;
                self.note("discard", &format!(",\"copy\":{id},\"why\":\"{why:?}\""));
                self.of.remove(&id);
                self.runs.remove(&id);
                if let Some(copy) = self.copies.remove(&id) {
                    self.clear(copy);
                }
            }
            Action::Hold(id) => {
                self.note("hold", &format!(",\"for\":{id}"));
                self.held = true;
                self.now.agent(format!("hold {id}")).await;
            }
            Action::Condemn(id) => {
                self.note("condemn", &format!(",\"for\":{id}"));
                reach("held");
                self.now.agent(format!("condemn {id}")).await;
            }
            Action::Prepare(id, command) => {
                if let Some(world) = self.world(id) {
                    // Should it not get there, no answer comes, and that is seen.
                    let write = world.write(&self.client, "/.already/command", command.into_bytes());
                    if matches!(tokio::time::timeout(Duration::from_secs(4), write).await, Ok(Ok(()))) {
                        world.agent(format!("look {id}")).await;
                    }
                }
            }
            Action::Seen(id) => {
                if let Some(world) = self.world(id) {
                    world.agent(format!("seen {id}")).await;
                }
            }
            Action::Count => self.now.agent(format!("pages {}", self.now.id)).await,
            Action::Release => {
                self.held = false;
                self.now.agent("release".to_owned()).await;
            }
            Action::AskCopy(id) => {
                self.note("ask", &format!(",\"for\":{id}"));
                if let Some(copy) = self.copies.get(&id) {
                    copy.agent(format!("outside {id}")).await;
                }
            }
            Action::Adopt(id) => self.adopt(id).await?,
            Action::After(milliseconds, timer) => {
                let timers = self.timers.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(milliseconds)).await;
                    let _ = timers.send(timer).await;
                });
            }
        }
        Ok(())
    }

    async fn adopt(&mut self, id: CopyId) -> Result<(), Failed> {
        let copy = self.copies.remove(&id).ok_or("the copy is gone")?;
        // It is this one's, which is not.
        self.held = false;
        self.of.remove(&id);
        reach("condemned");
        // From here on the session is there, whatever happens to this program. Should it not be written, the cluster is
        // told next, and that counts too.
        if let Err(error) = settle(&self.place, copy.machine.id.as_ref()) {
            self.note("place not written", &format!(",\"why\":{:?}", error.to_string()));
        }
        reach("settled");
        let old = std::mem::replace(&mut self.now, copy);
        let mut saved = Duration::ZERO;
        if let Some(run) = self.runs.remove(&id) {
            saved = run.ended.unwrap_or_else(Instant::now) - run.began;
        }
        self.switches += 1;
        self.saved += saved;
        let decided = self.entered.elapsed().as_millis();
        self.note(
            "switch",
            &format!(
                ",\"copy\":{id},\"saved_ms\":{},\"decided_ms\":{decided}",
                saved.as_millis()
            ),
        );
        let open = self.now.open(&self.client, &old.machine, &self.began);
        // What it is a copy of, as its nets are to be from now on.
        self.now.machine = client_machine(&self.now, &old);
        let (now, began) = (self.now.machine.clone(), self.began.clone());
        let client = self.client.clone();
        self.swept();
        self.clearing.spawn(async move {
            if let Err(error) = open.await {
                eprintln!("\r\nalready: the machine cannot reach the network yet: {error}\r");
            }
            reach("named");
            if made_here(&old.machine, &began) {
                remove(&client, &old.machine.id, old.point.as_ref()).await;
            } else {
                // The person's own machine: it is stopped, and stays.
                let _ = client.machine(&old.machine.id).stop().force().wait().await;
            }
            reach("stopped");
            let _ = done(&client, &now, &began).await;
        });
        Ok(())
    }

    async fn finish(
        &mut self,
        makes: &mut mpsc::Receiver<(CopyId, Result<World, Failed>)>,
        hears: &mut mpsc::Receiver<Heard>,
    ) {
        // Nothing listens any more: whoever still says something is not to wait for that.
        if self.held {
            // Ended in the middle of a switch: the machine is the person's still, and is to go on.
            self.now.agent("release".to_owned()).await;
            let end = tokio::time::Instant::now() + Duration::from_secs(2);
            while let Ok(Some(heard)) = tokio::time::timeout_at(end, hears.recv()).await {
                if matches!(&heard, Heard::Agent(id, line) if *id == self.now.id && line == "released") {
                    break;
                }
            }
        }
        hears.close();
        for (_, copy) in std::mem::take(&mut self.copies) {
            self.clear(copy);
        }
        let end = tokio::time::Instant::now() + Duration::from_secs(10);
        while self.made_yet > 0
            && let Ok(Some((_, made))) = tokio::time::timeout_at(end, makes.recv()).await
        {
            self.made_yet -= 1;
            if let Ok(copy) = made {
                self.clear(copy);
            }
        }
        while self.clearing.join_next().await.is_some() {}
    }
}

/// The copy's machine, with the way out, the names and the labels the machine it replaces had: a copy of it is to get that one, not its own.
fn client_machine(copy: &World, old: &World) -> virtax::Machine {
    let mut machine = copy.machine.clone();
    machine.shape.devices.clone_from(&old.machine.shape.devices);
    machine.labels.clone_from(&old.machine.labels);
    machine
}
