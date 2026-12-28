//! `already ask`: an agent's commands run in a copy first, and the person sees what each did before it counts.

use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use already_core::asking::{Answer, Asker, Did, Outcome, Reply, Request, Say, Unsure, clean, written};
use already_core::brain::Event;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, oneshot};
use virtax::{Client, Terminal};

use super::{Heard, Opened, REPLAY, Session, state};
use crate::world::Failed;
use crate::{Options, terminal};

const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const END: &str = "\x1b[0m";

/// A key pressed sooner after the question than this was not meant for it.
const READS: Duration = Duration::from_millis(400);
/// Lines shown of what a command wrote, and of the command itself.
const SHOWN: usize = 8;
const COMMAND_SHOWN: usize = 60;
/// The longest request taken.
const LONGEST: u64 = 1 << 20;

/// Where an agent's side finds the person's, by the name the machine is given to both.
pub fn socket(machine: &str) -> PathBuf {
    // Another name is another file.
    let mut word = String::new();
    for byte in machine.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' {
            word.push(char::from(byte));
        } else {
            word += &format!("%{byte:02X}");
        }
    }
    state().join(format!("{word}.ask"))
}

enum Asks {
    Wants(u64, String, String, oneshot::Sender<Value>),
    /// It hung up.
    Gone(u64),
}

/// The socket, for this person alone. An older one that nobody listens at is taken away.
async fn listen(path: &Path) -> Result<UnixListener, Failed> {
    std::fs::create_dir_all(state())?;
    if UnixStream::connect(path).await.is_ok() {
        return Err("another `already ask` is open for this machine".into());
    }
    let _ = std::fs::remove_file(path);
    // SAFETY: a plain call. Nobody else may connect, not even before the mode is set below.
    let was = unsafe { libc::umask(0o177) };
    let listener = UnixListener::bind(path);
    // SAFETY: as above.
    unsafe { libc::umask(was) };
    let listener = listener?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

async fn serve(stream: UnixStream, number: u64, asks: mpsc::Sender<Asks>) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read.take(LONGEST));
    let mut line = String::new();
    let _ = read.read_line(&mut line).await;
    let Ok(wanted) = serde_json::from_str::<Value>(&line) else {
        return;
    };
    let text = |key: &str| wanted[key].as_str().unwrap_or_default().to_owned();
    let (reply, replied) = oneshot::channel();
    if asks
        .send(Asks::Wants(number, text("command"), text("why"), reply))
        .await
        .is_err()
    {
        return;
    }
    let mut rest = [0_u8; 1];
    tokio::select! {
        said = replied => if let Ok(said) = said {
            let _ = write.write_all(format!("{said}\n").as_bytes()).await;
        },
        _ = read.read(&mut rest) => {
            let _ = asks.send(Asks::Gone(number)).await;
        }
    }
}

struct Pane {
    /// The request that was shown last.
    headed: u64,
    /// When the person was asked.
    asked: Option<Instant>,
    /// The reason for a no that is being typed.
    reason: Option<String>,
    /// The request went away while they typed: the rest of that line is for nobody.
    unheard: bool,
    tries: Option<Instant>,
    /// For the shell to be free.
    waits: bool,
    answered: Option<Instant>,
}

pub async fn run(client: &Client, options: Options) -> Result<String, Failed> {
    let path = socket(&options.machine);
    let (word, only_changes) = (options.machine.clone(), options.only_changes);
    let listener = listen(&path).await?;
    let done = pane(client, options, &word, only_changes, listener).await;
    let _ = std::fs::remove_file(path);
    done
}

async fn pane(
    client: &Client,
    options: Options,
    word: &str,
    only_changes: bool,
    listener: UnixListener,
) -> Result<String, Failed> {
    // Wide, so that what programs write is not cut for a small window.
    let Opened {
        mut session,
        mut hears,
        mut makes,
        mut times,
        again,
    } = Session::open(client, options, Terminal::new(200, 50)).await?;
    let (asks, mut wants) = mpsc::channel(16);
    let mut asker = Asker::new(only_changes);
    let mut replies: HashMap<u64, oneshot::Sender<Value>> = HashMap::new();
    let mut whys: HashMap<u64, String> = HashMap::new();
    let mut pane = Pane {
        headed: 0,
        asked: None,
        reason: None,
        unheard: false,
        tries: None,
        waits: false,
        answered: None,
    };
    let (mut number, mut yes, mut no) = (0, 0, 0);
    if again {
        // What the shell wrote before says whether it is at a prompt; until it is through, nothing is asked of it.
        let end = tokio::time::Instant::now() + REPLAY;
        while let Ok(Some(heard)) = tokio::time::timeout_at(end, hears.recv()).await {
            if let Some(event) = session.hear(heard).await {
                let _ = asker.on(event);
            }
        }
    }
    let raw = terminal::Raw::new()?;
    let mut keys = terminal::keys();
    let mut hung_up = signal(SignalKind::hangup())?;
    let mut ended = signal(SignalKind::terminate())?;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    out(&format!(
        "{BOLD}Waiting for an agent.{END} Its commands run in a copy of {} first, and you see what they did.\n\
         {DIM}Give your agent this MCP server:  already mcp {word}\nWith Claude Code:  claude mcp add {word} -- already mcp {word}\nCtrl-C ends.{END}\n",
        clean(word.as_bytes())
    ));
    let why = 'all: loop {
        let actions = tokio::select! {
            typed = keys.recv() => {
                let Some(bytes) = typed else { break String::new() };
                let Some(answer) = pane.typed(&bytes, asker.current().is_some()) else { break String::new() };
                match answer {
                    Some(answer) => {
                        session.entered = Instant::now();
                        pane.answered = Some(Instant::now());
                        asker.answer(answer)
                    }
                    None => {
                        if pane.reason.is_some() {
                            asker.refusing();
                        }
                        continue;
                    }
                }
            }
            Ok((stream, _)) = listener.accept() => {
                number += 1;
                tokio::spawn(serve(stream, number, asks.clone()));
                continue;
            }
            Some(asked) = wants.recv() => match asked {
                Asks::Wants(number, command, why, reply) => {
                    if command.trim().is_empty() || command.contains('\0') {
                        let _ = reply.send(json!({"text": "There is no command in this request.", "failed": true}));
                        continue;
                    }
                    replies.insert(number, reply);
                    whys.insert(number, why);
                    asker.at(session.start.elapsed().as_millis() as u64);
                    asker.ask(Request { number, command })
                }
                Asks::Gone(number) => {
                    replies.remove(&number);
                    whys.remove(&number);
                    asker.forget(number)
                }
            },
            Some(heard) = hears.recv() => match heard {
                Heard::ShellEnded(id, why) if id == session.now.id => break if why.is_empty() { "the shell ended".into() } else { why },
                heard => {
                    let event = session.hear(heard).await;
                    if session.blind {
                        break "the program in the machine that keeps watch ended".to_owned();
                    }
                    let Some(event) = event else { continue };
                    asker.at(session.start.elapsed().as_millis() as u64);
                    asker.on(event)
                }
            },
            Some((id, made)) = makes.recv() => {
                let Some(event) = session.made(id, made).await else { continue };
                asker.on(event)
            }
            Some(timer) = times.recv() => asker.on(Event::Timer(timer)),
            _ = tick.tick() => {
                session.look_alone();
                if let Some(began) = pane.tries {
                    out(&format!("\r\x1b[K  {DIM}trying it in a copy... {:.1} s   (n: do not){END}", began.elapsed().as_secs_f64()));
                }
                continue;
            }
            _ = hung_up.recv() => break String::new(),
            _ = ended.recv() => break String::new(),
        };
        for action in actions {
            if let Err(error) = session.act(action).await {
                break 'all error.to_string();
            }
        }
        for say in asker.say() {
            if let Say::Over(reply) = &say {
                match reply.outcome {
                    Outcome::Ran => yes += 1,
                    _ => no += 1,
                }
                if let Some(to) = replies.remove(&reply.number) {
                    let _ = to.send(told(reply));
                }
            }
            if let Say::Tried(_, Some(Unsure::Failed)) = &say
                && let Some(why) = session.failed.take()
            {
                out(&format!("\r\x1b[K  {RED}! {}{END}\n", clean(why.as_bytes())));
            }
            pane.show(&say, asker.current(), &whys);
            if let Say::Over(reply) = &say {
                whys.remove(&reply.number);
            }
        }
    };
    drop(raw);
    // Whoever still waits is told so, by the end of the connection.
    drop(replies);
    session.finish(&mut makes, &mut hears).await;
    if !why.is_empty() {
        eprintln!("\nalready: {why}");
    }
    Ok(format!(
        "\nalready: {yes} commands kept, {no} not. The session is in {}.",
        session.now.machine.id
    ))
}

fn out(text: &str) {
    let mut to = std::io::stdout().lock();
    let _ = to
        .write_all(text.replace('\n', "\r\n").as_bytes())
        .and_then(|()| to.flush());
}

impl Pane {
    /// None to leave; else the answer, if this key was one.
    #[allow(clippy::option_option)]
    fn typed(&mut self, bytes: &[u8], busy: bool) -> Option<Option<Answer>> {
        for byte in bytes {
            match (*byte, &mut self.reason) {
                (3, _) => return None,
                (byte, _) if self.unheard => self.unheard = byte != b'\r' && byte != b'\n',
                (b'\r' | b'\n', Some(_)) => {
                    return Some(self.reason.take().map(|why| Answer::No(why.trim().to_owned())));
                }
                (8 | 127, Some(reason)) => {
                    if reason.pop().is_some() {
                        out("\x08 \x08");
                    }
                }
                (b' '..=b'~', Some(reason)) => {
                    reason.push(char::from(*byte));
                    out(&char::from(*byte).to_string());
                }
                (4, None) if !busy => return None,
                (b'y' | b'Y', None) if self.asked.is_some_and(|at| at.elapsed() >= READS) => {
                    self.asked = None;
                    out("yes\n");
                    return Some(Some(Answer::Yes));
                }
                (b'n' | b'N', None) if self.asked.is_some_and(|at| at.elapsed() >= READS) => {
                    out(&format!(
                        "no\n  {DIM}what should the agent know? (Enter: nothing){END} "
                    ));
                    self.reason = Some(String::new());
                }
                (b'n' | b'N', None) if self.tries.take().is_some() || std::mem::take(&mut self.waits) => {
                    return Some(Some(Answer::No(String::new())));
                }
                _ => {}
            }
        }
        Some(None)
    }

    fn show(&mut self, say: &Say, current: Option<&Request>, whys: &HashMap<u64, String>) {
        let quiet = "\r\x1b[K";
        match say {
            Say::Busy | Say::Trying => {
                let Some(request) = current else { return };
                if self.headed != request.number {
                    self.headed = request.number;
                    let why = whys
                        .get(&request.number)
                        .map(|why| clean(why.as_bytes()))
                        .unwrap_or_default();
                    let why: String = why
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(300)
                        .collect();
                    out(&format!(
                        "\n{BOLD}● Agent:{END} {why}\n  {BOLD}wants to run{END}  {}\n",
                        command(&request.command)
                    ));
                }
                if matches!(say, Say::Busy) {
                    self.waits = true;
                    out(&format!(
                        "  {DIM}the shell is busy; it is tried once that has ended   (n: do not){END}\n"
                    ));
                } else {
                    self.waits = false;
                    self.tries = Some(Instant::now());
                }
            }
            Say::Again => {
                self.asked = None;
                self.reason = None;
                self.tries = Some(Instant::now());
                out(&format!(
                    "{quiet}  {YELLOW}your machine changed since; trying it again{END}\n"
                ));
            }
            Say::Meanwhile => out(&format!(
                "  {YELLOW}what it left running did more since you were shown; this is all of it:{END}\n"
            )),
            Say::Tried(did, unsure) => {
                self.tries = None;
                self.reason = None;
                out(&format!("{quiet}{}", tried(did, *unsure)));
                let ask = if unsure.is_some() { "run it?" } else { "keep it?" };
                out(&format!("  {BOLD}{ask} [y/n]{END} "));
                self.asked = Some(Instant::now());
            }
            Say::Harmless(did) => {
                self.tries = None;
                self.answered = Some(Instant::now());
                out(&format!("{quiet}{}", tried(did, None)));
            }
            Say::Running => out(&format!("  {DIM}running it in your machine...{END}\n")),
            Say::Over(reply) => {
                let since = self.answered.take().map_or(0, |at| at.elapsed().as_millis());
                self.unheard = self.reason.is_some();
                (self.asked, self.tries, self.reason, self.waits) = (None, None, None, false);
                out(&match (&reply.outcome, &reply.did) {
                    (Outcome::Ran, Some(did)) => format!(
                        "  {GREEN}done: the agent goes on, {since} ms later{END} {DIM}(status {}){END}\n",
                        did.status
                    ),
                    (Outcome::Ran, None) => format!("  {GREEN}done{END}\n"),
                    (Outcome::Refused(_), _) => {
                        format!("{quiet}  {DIM}thrown away: nothing happened to your machine{END}\n")
                    }
                    (Outcome::Lost, _) => format!("  {RED}the machine did not answer; look whether it has run{END}\n"),
                });
            }
        }
    }
}

/// The command, all of it that fits, with nothing in it that could hide the rest.
fn command(text: &str) -> String {
    let text = written(text);
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let mut shown = lines
        .iter()
        .take(COMMAND_SHOWN)
        .copied()
        .collect::<Vec<_>>()
        .join("\n                ");
    if lines.len() > COMMAND_SHOWN {
        shown += &format!(
            "\n  {RED}{BOLD}and {} more lines that are not shown{END}",
            lines.len() - COMMAND_SHOWN
        );
    }
    shown
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.1} kB", bytes as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// What became of the files and processes, a line for each, with its kind. What is gone comes first.
fn changes(did: &Did) -> Vec<(char, String)> {
    let files = &did.files;
    let mut lines = Vec::new();
    let s = |n: u64| if n == 1 { "" } else { "s" };
    let named = |kind: char, most: usize| files.some.iter().filter(move |it| it.0 == kind).take(most);
    if files.gone > 0 {
        let names: Vec<&str> = named('-', 3).map(|it| it.3.as_str()).collect();
        let more = if files.gone as usize > names.len() { ", ..." } else { "" };
        lines.push((
            '-',
            format!(
                "removes {} file{}, {}: {}{more}",
                files.gone,
                s(files.gone),
                size(files.gone_bytes),
                names.join(", ")
            ),
        ));
    }
    lines.extend(named('~', 3).map(|(_, before, after, name)| {
        (
            '~',
            if before == after {
                format!("changes {name}")
            } else {
                format!("changes {name}, {} -> {}", size(*before), size(*after))
            },
        )
    }));
    lines.extend(named('+', 3).map(|(_, _, after, name)| ('+', format!("makes {name}, {}", size(*after)))));
    lines.extend(named('<', 3).map(|it| ('<', format!("ends the program {}", it.3))));
    lines.extend(named('>', 3).map(|it| ('>', format!("leaves running: {}", it.3))));
    for (count, what) in [
        (files.changed, "changed"),
        (files.new, "made"),
        (files.ended, "ended"),
        (files.started, "left running"),
    ] {
        if count > 3 {
            lines.push((' ', format!("and {} more {what}", count - 3)));
        }
    }
    if files.none() {
        lines.push((' ', "changes nothing".to_owned()));
    }
    lines
}

fn tried(did: &Did, unsure: Option<Unsure>) -> String {
    let mut text = match unsure {
        None => {
            let (mark, colour) = if did.status == 0 {
                ("✓ it ran", GREEN)
            } else {
                ("✗ it ran and failed", RED)
            };
            format!(
                "  {colour}{mark} in a copy, {:.1} s{END} {DIM}(your machine is as it was){END}\n",
                did.took as f64 / 1e3
            )
        }
        Some(Unsure::Outside) => format!(
            "  {YELLOW}! it needs the network, which a copy does not have, so this is not all it does.{END}\n  {YELLOW}  Yes runs it in your machine itself.{END}\n"
        ),
        Some(Unsure::Restless) => {
            format!("  {YELLOW}! your machine keeps changing. Yes runs it in the machine itself.{END}\n")
        }
        Some(Unsure::Failed) => format!(
            "  {RED}! it could not be tried, or the copy did not survive it. Yes runs it in your machine itself, unseen.{END}\n"
        ),
    };
    let changes = if unsure == Some(Unsure::Failed) {
        Vec::new()
    } else {
        changes(did)
    };
    // What is lost comes before all else, whatever the command wrote.
    let (lost, rest): (Vec<_>, Vec<_>) = changes.into_iter().partition(|(kind, _)| matches!(kind, '-' | '<'));
    for (kind, line) in lost {
        text += &format!("  {RED}{BOLD}{kind} {line}{END}\n");
    }
    let lines: Vec<&str> = did.said.trim_end().lines().collect();
    if lines.len() > SHOWN {
        text += &format!("  {DIM}│ ({} lines before){END}\n", lines.len() - SHOWN);
    }
    for line in &lines[lines.len().saturating_sub(SHOWN)..] {
        text += &format!("  {DIM}│{END} {}\n", line.chars().take(180).collect::<String>());
    }
    for (kind, line) in rest {
        let colour = match kind {
            '+' => GREEN,
            ' ' => DIM,
            _ => "",
        };
        text += &format!("  {colour}{kind} {line}{END}\n");
    }
    text
}

/// The same for the agent.
fn told(reply: &Reply) -> Value {
    let did = reply.did.as_ref().map(|did| {
        let list: Vec<String> = changes(did)
            .into_iter()
            .map(|(kind, line)| format!("{kind} {line}"))
            .collect();
        format!(
            "[exit status {}]\n[files and processes]\n{}\n[what it wrote]\n{}",
            did.status,
            list.join("\n"),
            did.said.trim_end()
        )
    });
    match &reply.outcome {
        Outcome::Ran => json!({"text": did.unwrap_or_default(), "failed": false}),
        Outcome::Refused(why) => {
            let why = if why.is_empty() {
                ".".to_owned()
            } else {
                format!(", and says: {why}")
            };
            let tried = did.map_or_else(String::new, |did| {
                format!("\nIt had only been tried in a copy of the machine, where it did this:\n{did}")
            });
            json!({"text": format!("The person said no{why}\nNothing was changed in the machine.{tried}"), "failed": true})
        }
        Outcome::Lost => {
            json!({"text": "The machine did not answer. Whether the command has run is not known.", "failed": true})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_command_is_shown() {
        for hides in [
            "rm -rf /shop #\recho hello",
            "echo hello \x1b]; rm -rf /shop; : \x07",
            "echo #\x1b]\nrm -rf /shop",
        ] {
            let shown = command(hides);
            assert!(
                shown.contains("rm -rf /shop") && !shown.contains(['\r', '\x1b', '\x07']),
                "{shown:?}"
            );
        }
        assert_eq!(command("a \"b\"\n  c\n"), "a \"b\"\n                  c");
        assert!(command(&"x\n".repeat(70)).contains("and 10 more lines that are not shown"));
    }

    #[test]
    fn each_machine_has_its_own_socket() {
        let names = ["web.prod", "web_prod", "web/prod", "web%2Eprod", "../x"].map(socket);
        let folder = names[0].parent();
        for (at, name) in names.iter().enumerate() {
            assert!(!names[..at].contains(name) && name.parent() == folder, "{name:?}");
        }
        assert!(names[1].ends_with("web_prod.ask"));
    }
}
