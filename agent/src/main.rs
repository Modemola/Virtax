//! Runs inside the machine and says whether the machine did anything of its own.
//!
//! It reads one order a line and answers one line each:
//!
//! - `mark ID`: takes a baseline. Answers `marked ID`. From then on it says `changed ID WHY`, once, when it sees a change.
//! - `hold ID`: freezes every process, compares with the baseline and answers `held ID same` or `held ID WHY`. Frozen
//!   processes go on by themselves after a few seconds without a word, in case the one who asked is gone.
//! - `release`: lets them go on. Answers `released`.
//! - `condemn ID`: they never go on, unless told to: another machine takes this one's place. Answers `condemned ID yes`, or
//!   `condemned ID no` when they are not held still, or went on in between.
//! - `outside ID`: whether anything was sent out since that baseline, which may be one of the last few. Answers `outside ID no` or `outside ID WHY`.
//! - `cost ID`: what the first write to a page costs here since the machine was copied. Answers `cost ID NANOSECONDS`.
//! - `pages ID`: how many pages were given out so far, and how many there are. Answers `pages ID GIVEN ALL`.
//! - `look ID`: looks at all files and processes. Answers `looked ID`.
//! - `seen ID`: what became of them since. Answers `files ID` and what [`look::Look::since`] says.
//!
//! What the person's own shell does is not a change: it only edits the line. Its children count.

mod changes;
mod files;
mod look;
mod memory;
mod processes;

use std::io::{self, Write};
use std::time::{Duration, Instant};

use changes::Watch;

const LOOK_EVERY: Duration = Duration::from_millis(250);
const FROZEN_MOST: Duration = Duration::from_secs(5);

fn say(line: &str) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// In one line: a file may have a line's end in its name.
fn plain(why: &str) -> String {
    why.replace(char::is_control, "?")
}

fn main() -> io::Result<()> {
    // Before anything else is open.
    processes::guard()?;
    let mut arguments = std::env::args().skip(1);
    let shell_pid_file = arguments.next().unwrap_or_else(|| "/.already/shell".to_owned());
    let root = arguments.next().unwrap_or_else(|| "/".to_owned());
    let root = std::path::PathBuf::from(root);
    let mut watch = Watch::new(root.clone(), shell_pid_file.into())?;
    let mut look: Option<look::Look> = None;
    let mut memory = memory::Memory::new();
    let mut frozen: Option<(processes::Frozen, Instant)> = None;
    let mut condemned = false;
    let mut said = true;
    let mut held_for = String::new();
    let mut looked = Instant::now();
    let mut input = Vec::new();
    say("ready");
    loop {
        let mut wait = [
            libc::pollfd {
                fd: 0,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: watch.files_fd(),
                events: if said { 0 } else { libc::POLLIN },
                revents: 0,
            },
        ];
        // SAFETY: two valid entries for the length given.
        let ready = unsafe { libc::poll(wait.as_mut_ptr(), 2, LOOK_EVERY.as_millis() as i32) };
        if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err(io::Error::last_os_error());
        }
        if wait[0].revents != 0 {
            let mut buffer = [0_u8; 4096];
            // SAFETY: the buffer is valid for its length.
            let got = unsafe { libc::read(0, buffer.as_mut_ptr().cast(), buffer.len()) };
            if got <= 0 {
                if condemned && let Some((held, _)) = frozen.take() {
                    held.for_good();
                }
                return Ok(());
            }
            input.extend_from_slice(&buffer[..got as usize]);
        }
        while let Some(end) = input.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = input.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let mut words = line.split_whitespace();
            match (words.next(), words.next()) {
                (Some("mark"), Some(id)) => {
                    (frozen, condemned) = (None, false);
                    // It was for the command that ran last, and takes room.
                    look = None;
                    watch.mark(id)?;
                    said = false;
                    say(&format!("marked {id}"));
                }
                (Some("hold"), Some(id)) => {
                    held_for = id.to_owned();
                    let held = watch.freeze();
                    let moving = || held.moving.map(|pid| format!("process {pid} does not stand still"));
                    let why = watch.change(id, true).or_else(moving);
                    let why = why.map_or_else(|| "same".to_owned(), |it| plain(&it));
                    (frozen, condemned) = (Some((held, Instant::now())), false);
                    say(&format!("held {id} {why}"));
                }
                (Some("release"), _) => {
                    (frozen, condemned) = (None, false);
                    say("released");
                }
                (Some("condemn"), Some(id)) => {
                    let late = |(_, since): &(_, Instant)| since.elapsed() > FROZEN_MOST;
                    // Compared once more: a write may have been on its way to the disk, or a program just been started.
                    condemned = held_for == id
                        && frozen.as_ref().is_some_and(|it| !late(it))
                        && watch.change(id, true).is_none();
                    say(&format!("condemned {id} {}", if condemned { "yes" } else { "no" }));
                }
                (Some("outside"), Some(id)) => {
                    let why = watch.outside(id).unwrap_or_else(|| "no".to_owned());
                    say(&format!("outside {id} {why}"));
                }
                (Some("cost"), Some(id)) => say(&format!("cost {id} {}", memory.cost())),
                (Some("pages"), Some(id)) => {
                    let (given, all) = memory::pages();
                    say(&format!("pages {id} {given} {all}"));
                }
                (Some("look"), Some(id)) => {
                    look = Some(look::Look::new(&root, watch.shell()));
                    say(&format!("looked {id}"));
                }
                (Some("seen"), Some(id)) => {
                    let now = look::Look::new(&root, watch.shell());
                    let mark = watch.id().to_owned();
                    // Learns what Virtax did, too; a change found is kept, and told below.
                    let _ = watch.change(&mark, false);
                    // It is kept, for what still runs may do more.
                    match &look {
                        Some(was) => say(&format!("files {id} {}", now.since(was, watch.files()))),
                        None => say(&format!("files {id}")),
                    }
                }
                _ => say("what?"),
            }
        }
        if !condemned && frozen.as_ref().is_some_and(|(_, since)| since.elapsed() > FROZEN_MOST) {
            frozen = None;
        }
        if said && frozen.is_none() && looked.elapsed() >= LOOK_EVERY {
            looked = Instant::now();
            watch.keep_up();
        }
        if !said && frozen.is_none() && (wait[1].revents != 0 || looked.elapsed() >= LOOK_EVERY) {
            looked = Instant::now();
            let id = watch.id().to_owned();
            if let Some(why) = watch.change(&id, false) {
                said = true;
                say(&format!("changed {id} {}", plain(&why)));
            }
        }
    }
}
