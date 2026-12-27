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

  --agent PATH  the already-agent program (beside this program, unless given)
  --log PATH    write what happens there, one JSON object a line";

pub struct Options {
    pub machine: String,
    pub agent: PathBuf,
    pub log: Option<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut machine = None;
    let mut agent = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("already-agent");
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
            "--agent" => agent = value()?,
            "--log" => log = Some(value()?),
            _ if word.starts_with('-') || machine.is_some() => return Err(USAGE.to_owned()),
            _ => machine = Some(word),
        }
    }
    Ok(Options {
        machine: machine.ok_or(USAGE)?,
        agent,
        log,
    })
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
