//! `already MACHINE`: a terminal in a virtax machine whose next command may have run before it is asked for.

mod session;
mod terminal;
mod world;

use std::path::PathBuf;

use virtax::Client;

const USAGE: &str = "Usage: already MACHINE [--agent PATH] [--log PATH]

Opens a terminal in MACHINE, a running virtax machine with bash. VIRTAX_API and VIRTAX_API_KEY say which cluster.

After a switch the session goes on in a copy; MACHINE itself is stopped and kept, never removed. Give MACHINE again to
come back to the session, wherever it is by then.

  --agent PATH  the already-agent program (the one built into this program or beside it, unless given)
  --log PATH    write what happens there, one JSON object a line

The guess is shown in grey behind the cursor, with how it went. The right arrow takes it, Enter runs it.

ALREADY_STEPS=N  how many commands ahead are run, each in a machine of its own (3)
ALREADY_HIDE=1   do not show the guess
ALREADY_NEVER=1  do not guess";

/// The agent, when this program was built with ALREADY_AGENT saying where it is; else nothing.
const AGENT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/agent"));

pub struct Options {
    pub machine: String,
    pub agent: Vec<u8>,
    pub log: Option<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut machine = None;
    let mut agent = None;
    let mut log = None;
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{word} needs a path"))
        };
        match word.as_str() {
            "--agent" => agent = Some(value()?),
            "--version" => {
                println!("already {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--log" => log = Some(value()?),
            _ if word.starts_with('-') || machine.is_some() => return Err(USAGE.to_owned()),
            _ => machine = Some(word),
        }
    }
    let machine = machine.ok_or(USAGE)?;
    let agent = match agent {
        None if !AGENT.is_empty() => AGENT.to_vec(),
        path => {
            let beside = || std::env::current_exe().map(|it| it.with_file_name("already-agent"));
            let path = path.map_or_else(beside, Ok).map_err(|e| e.to_string())?;
            std::fs::read(&path).map_err(|e| format!("cannot read the agent {}: {e}", path.display()))?
        }
    };
    Ok(Options { machine, agent, log })
}

#[tokio::main]
async fn main() {
    let done = match options() {
        Ok(options) => match Client::from_env().await {
            Ok(client) => session::run(&client, options).await.map_err(|e| e.to_string()),
            Err(error) => Err(error.to_string()),
        },
        Err(said) => Err(said),
    };
    match done {
        Ok(summary) => eprintln!("{summary}"),
        Err(error) => {
            eprintln!("already: {error}");
            std::process::exit(1);
        }
    }
    // The thread that reads the keys may still wait for one.
    std::process::exit(0);
}
