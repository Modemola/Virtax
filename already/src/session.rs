//! Carries out what [`Brain`] decides.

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
use virtax::{Client, Typed};

use crate::world::{Failed, Heard, World, WorldId, gone_on, left, remove};
use crate::{Options, terminal};

/// Which machine a session is in by now, by the machine it began in.
fn place(began: &str) -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    state.join("already").join(began)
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
    place: PathBuf,
    now: World,
    copies: HashMap<CopyId, World>,
    /// Which machine each wanted copy is of.
    of: HashMap<CopyId, WorldId>,
    /// How many are being made, those no longer wanted too.
    made_yet: usize,
    runs: HashMap<CopyId, Run>,
    /// Without an agent nothing can be checked, so nothing is guessed.
    blind: bool,
    heard: mpsc::Sender<Heard>,
    made: mpsc::Sender<(CopyId, Result<World, Failed>)>,
    timers: mpsc::Sender<Timer>,
    clearing: JoinSet<()>,
    log: Option<fs::File>,
    start: Instant,
    entered: Instant,
    switches: u32,
    refused: u32,
    saved: Duration,
}

pub async fn run(client: &Client, options: Options) -> Result<String, Failed> {
    let place = place(&options.machine);
    let at = match fs::read_to_string(&place) {
        Ok(at) => at,
        Err(_) => gone_on(client, &options.machine)
            .await?
            .map_or_else(|| options.machine.clone(), |id| id.as_ref().to_owned()),
    };
    let learned = place.with_file_name(format!("{}.history", options.machine));
    let history = History::read(&fs::read_to_string(&learned).unwrap_or_default());
    let machine = client.machines().get(at.as_str()).await?;
    let mut size = terminal::size();
    let (heard, mut hears) = mpsc::channel(1024);
    let (made, mut makes) = mpsc::channel(16);
    let (timers, mut times) = mpsc::channel(64);
    let (now, again) = World::enter(client, machine, size, &options.agent, &heard).await?;
    let mut session = Session {
        client: client.clone(),
        began: options.machine,
        place,
        now,
        copies: HashMap::new(),
        of: HashMap::new(),
        made_yet: 0,
        runs: HashMap::new(),
        // For comparing: the same terminal, that never guesses.
        blind: std::env::var_os("ALREADY_NEVER").is_some(),
        heard,
        made,
        timers,
        clearing: JoinSet::new(),
        log: options.log.map(fs::File::create).transpose()?,
        start: Instant::now(),
        entered: Instant::now(),
        switches: 0,
        refused: 0,
        saved: Duration::ZERO,
    };
    // It is listed here, before a copy of our own is made, and removed in the background.
    match left(client, &session.began).await {
        Ok(left) => {
            for (machine, point) in left {
                // Killed between the switch and saying so: it is the one the session goes on in.
                if machine == session.now.machine.id {
                    // Its way out is still shut; the machine the session began in knows how it should be.
                    let like = client.machines().get(session.began.as_str()).await;
                    let like = like.unwrap_or_else(|_| session.now.machine.clone());
                    let open = session.now.open(client, &like, &session.began);
                    session.now.machine.shape.devices.clone_from(&like.shape.devices);
                    session.clearing.spawn(async move {
                        let _ = open.await;
                    });
                    continue;
                }
                session.note("cleared", &format!(",\"machine\":\"{machine}\""));
                let client = client.clone();
                session
                    .clearing
                    .spawn(async move { remove(&client, &machine, point.as_ref()).await });
            }
        }
        Err(error) => eprintln!("already: cannot see what was left behind: {error}"),
    }
    let raw = terminal::Raw::new()?;
    let mut keys = terminal::keys();
    let mut resized = signal(SignalKind::window_change())?;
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
    let why = loop {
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
                    session.now.shell(Typed::Resize(size)).await;
                    Some(Event::Resized)
                }
            }
            _ = hung_up.recv() => break String::new(),
            _ = ended.recv() => break String::new(),
        };
        let Some(event) = event else { continue };
        brain.at(session.start.elapsed().as_millis() as u64);
        for action in brain.on(event) {
            session.act(action).await?;
        }
        if let Some(said) = brain.learned() {
            // Without it the next session only knows less.
            let _ = keep(&learned, &said);
        }
    };
    drop(raw);
    session.finish(&mut makes).await;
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

impl Session {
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
                let name = format!("{}-already-{id}", self.began);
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
                self.note("page costs", &format!(",\"copy\":{id},\"ns\":{why}"));
                Some(Event::PageCosts(why.parse().ok()?))
            }
            "outside" if from == id => Some(Event::CopyKept(id, why == "no")),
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

    async fn made(&mut self, id: CopyId, made: Result<World, Failed>) -> Option<Event> {
        self.made_yet -= 1;
        let wanted = self.of.contains_key(&id);
        match made {
            Ok(copy) if wanted => {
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
                self.note(
                    "copy failed",
                    &format!(",\"copy\":{id},\"why\":{:?}", error.to_string()),
                );
                wanted.then_some(Event::CopyFailed(id))
            }
        }
    }

    fn clear(&mut self, copy: World) {
        let client = self.client.clone();
        self.clearing
            .spawn(async move { remove(&client, &copy.machine.id, copy.point.as_ref()).await });
    }

    async fn act(&mut self, action: Action) -> Result<(), Failed> {
        match action {
            Action::Type(bytes) => self.now.shell(Typed::Chunk(bytes)).await,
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
                if let Some(world) = self.world(of) {
                    world.agent(format!("mark {copy}")).await;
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
                    copy.shell(Typed::Chunk(bytes)).await;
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
            Action::Hold(id) => self.now.agent(format!("hold {id}")).await,
            Action::Count => self.now.agent(format!("pages {}", self.now.id)).await,
            Action::Release => self.now.agent("release".to_owned()).await,
            Action::AskCopy(id) => {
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
        self.of.remove(&id);
        // From here on the session is there, whatever happens to this program.
        settle(&self.place, copy.machine.id.as_ref())?;
        let old = std::mem::replace(&mut self.now, copy);
        old.agent("condemn".to_owned()).await;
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
        let client = self.client.clone();
        self.clearing.spawn(async move {
            if let Err(error) = open.await {
                eprintln!("\r\nalready: the machine cannot reach the network yet: {error}\r");
            }
            if old.id == 0 {
                // The person's own machine: it is stopped, and stays.
                let _ = client.machine(&old.machine.id).stop().force().wait().await;
            } else {
                remove(&client, &old.machine.id, old.point.as_ref()).await;
            }
        });
        Ok(())
    }

    async fn finish(&mut self, makes: &mut mpsc::Receiver<(CopyId, Result<World, Failed>)>) {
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
