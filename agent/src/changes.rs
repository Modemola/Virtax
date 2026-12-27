//! A baseline of the machine, and what differs from it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use crate::files::Files;
use crate::processes::{self, Frozen, Process};

pub struct Watch {
    files: Files,
    shell_pid_file: PathBuf,
    id: String,
    processes: BTreeMap<i32, Process>,
    network: BTreeMap<String, [u64; 2]>,
    /// The first change seen. It stays: a change does not go away.
    change: Option<String>,
}

impl Watch {
    pub fn new(root: PathBuf, shell_pid_file: PathBuf) -> io::Result<Self> {
        Ok(Self {
            files: Files::new(root)?,
            shell_pid_file,
            id: String::new(),
            processes: BTreeMap::new(),
            network: BTreeMap::new(),
            change: None,
        })
    }

    pub fn files_fd(&self) -> i32 {
        self.files.fd()
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    fn shell(&self) -> Option<i32> {
        fs::read_to_string(&self.shell_pid_file).ok()?.trim().parse().ok()
    }

    pub fn mark(&mut self, id: &str) -> io::Result<()> {
        let _ = self.files.changed();
        self.id = id.to_owned();
        self.change = None;
        self.processes = self.look();
        self.network = network();
        Ok(())
    }

    pub fn freeze(&self) -> Frozen {
        processes::freeze(self.shell())
    }

    /// The processes that count: not the kernel's, init, this one, or the shell.
    fn look(&self) -> BTreeMap<i32, Process> {
        let own = std::process::id() as i32;
        let shell = self.shell();
        let mut all = processes::all();
        all.retain(|pid, it| !it.kernel && *pid != 1 && *pid != own && Some(*pid) != shell && it.state != 'Z');
        all
    }

    /// What changed since the baseline `id`. An unknown baseline is a change.
    pub fn change(&mut self, id: &str, sure: bool) -> Option<String> {
        if id != self.id || id.is_empty() {
            return Some("no such baseline".to_owned());
        }
        if self.change.is_none() {
            self.change = self.files.changed();
        }
        if self.change.is_none() {
            self.change = self.by_processes(sure);
        }
        if self.change.is_none() && network() != self.network {
            self.change = Some("network traffic".to_owned());
        }
        self.change.clone()
    }

    fn by_processes(&self, sure: bool) -> Option<String> {
        let now = self.look();
        for (pid, was) in &self.processes {
            match now.get(pid) {
                Some(is) if is.started == was.started => {
                    if is.wrote != was.wrote {
                        return Some(format!("process {pid} ({}) wrote", was.name));
                    }
                }
                _ => return Some(format!("process {pid} ({}) ended", was.name)),
            }
        }
        let new = now.iter().find(|(pid, _)| !self.processes.contains_key(pid))?;
        // One caught in passing may be a completion the shell runs; frozen, it counts.
        (sure || processes::all().contains_key(new.0)).then(|| format!("process {} ({}) started", new.0, new.1.name))
    }

    /// Whether anything was sent out since the baseline.
    pub fn outside(&self, id: &str) -> Option<String> {
        if id != self.id || id.is_empty() {
            return Some("no such baseline".to_owned());
        }
        let now = network();
        let sent = |of: &BTreeMap<String, [u64; 2]>| of.values().map(|[_, sent]| *sent).sum::<u64>();
        (now.keys().ne(self.network.keys()) || sent(&now) != sent(&self.network)).then(|| "something was sent".to_owned())
    }
}

/// Packets in and out of each device but the loopback.
fn network() -> BTreeMap<String, [u64; 2]> {
    let text = fs::read_to_string("/proc/net/dev").unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let (name, counts) = line.split_once(':')?;
            let counts: Vec<u64> = counts.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            Some((name.trim().to_owned(), [*counts.get(1)?, *counts.get(9)?]))
        })
        .filter(|(name, _)| name != "lo")
        .collect()
}
