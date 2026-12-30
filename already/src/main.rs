//! `already MACHINE`: a terminal in a virtax machine whose next command may have run before it is asked for.

mod mcp;
mod session;
mod terminal;
mod world;

use std::path::PathBuf;

use virtax::{Architecture, Client};

const USAGE: &str = "Usage: already MACHINE [--agent PATH] [--log PATH]
       already ask MACHINE [--only-changes]
       already mcp MACHINE

Opens a terminal in MACHINE, a running virtax machine with bash. VIRTAX_API and VIRTAX_API_KEY say which cluster.

After a switch the session goes on in a copy; MACHINE itself is stopped and kept, never removed. Give MACHINE again to
come back to the session, wherever it is by then.

  --agent PATH  the already-agent program (the one built into this program or beside it, unless given)
  --log PATH    write what happens there, one JSON object a line

The guess is shown in grey behind the cursor, with how it went. The right arrow takes it, Enter runs it.

For an AI agent that is to work in MACHINE:

  already ask MACHINE  shows each command it wants to run, after it has run in a copy: what it wrote, and which files it
                       made, changed and removed. Yes makes that the machine; no leaves nothing of it
  --only-changes       do not ask about a command that changed nothing in the copy and kept off the network. The agent
                       still gets to read what it wrote
  already mcp MACHINE  the MCP server to give the agent. It needs no key, and can do nothing `already ask` does not allow

ALREADY_STEPS=N  how many commands ahead are run, each in a machine of its own (3)
ALREADY_HIDE=1   do not show the guess
ALREADY_NEVER=1  do not guess";

/// The agent for each kind of machine, when this program was built with ALREADY_AGENT and ALREADY_AGENT_ARM64 saying where
/// they are; else nothing.
const X86_64: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/agent"));
const ARM64: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/agent-arm64"));

/// The program that is put into the machine.
pub enum Agent {
    /// The one that was named, or lay beside this program, whatever the machine is.
    Given(Vec<u8>),
    BuiltIn,
}

impl Agent {
    /// The one that runs in machines of this kind.
    pub fn of(&self, architecture: Architecture) -> Result<&[u8], String> {
        let program = match (self, architecture) {
            (Self::Given(program), _) => program,
            (Self::BuiltIn, Architecture::X86_64) => X86_64,
            (Self::BuiltIn, Architecture::Arm64) => ARM64,
            _ => &[],
        };
        if program.is_empty() {
            return Err(format!(
                "this program was built without an agent for {architecture} machines"
            ));
        }
        Ok(program)
    }
}

pub struct Options {
    pub machine: String,
    pub agent: Agent,
    pub log: Option<PathBuf>,
    pub only_changes: bool,
}

enum Mode {
    Terminal,
    Ask,
    Mcp,
}

fn options() -> Result<(Mode, Options), String> {
    let mut machine = None;
    let mut agent = None;
    let mut log = None;
    let mut only_changes = false;
    let mut words = std::env::args().skip(1).peekable();
    let mode = match words.peek().map(String::as_str) {
        Some("ask") => Mode::Ask,
        Some("mcp") => Mode::Mcp,
        _ => Mode::Terminal,
    };
    if !matches!(mode, Mode::Terminal) {
        words.next();
    }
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
            "--only-changes" if matches!(mode, Mode::Ask) => only_changes = true,
            "--log" => log = Some(value()?),
            _ if word.starts_with('-') || machine.is_some() => return Err(USAGE.to_owned()),
            _ => machine = Some(word),
        }
    }
    let machine = machine.ok_or(USAGE)?;
    let agent = match agent {
        _ if matches!(mode, Mode::Mcp) => Agent::BuiltIn,
        None if !X86_64.is_empty() || !ARM64.is_empty() => Agent::BuiltIn,
        path => {
            let beside = || std::env::current_exe().map(|it| it.with_file_name("already-agent"));
            let path = path.map_or_else(beside, Ok).map_err(|e| e.to_string())?;
            let program = std::fs::read(&path);
            Agent::Given(program.map_err(|e| format!("cannot read the agent {}: {e}", path.display()))?)
        }
    };
    Ok((
        mode,
        Options {
            machine,
            agent,
            log,
            only_changes,
        },
    ))
}

#[tokio::main]
async fn main() {
    let done = match options() {
        Ok((Mode::Mcp, options)) => {
            mcp::run(&options.machine, &session::ask::socket(&options.machine));
            return;
        }
        Ok((mode, options)) => match Client::from_env().await {
            Ok(client) => match mode {
                Mode::Ask => session::ask::run(&client, options).await,
                _ => session::run(&client, options).await,
            }
            .map_err(|e| e.to_string()),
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
