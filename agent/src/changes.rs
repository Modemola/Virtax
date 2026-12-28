//! A baseline of the machine, and what differs from it.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::path::PathBuf;

use crate::files::{self, Files};
use crate::processes::{self, Frozen, Process};

/// How many baselines of the network are kept: more than a chain of copies is long.
const NETWORKS: usize = 16;

pub struct Watch {
    files: Files,
    shell_pid_file: PathBuf,
    /// The shell's number and start: what the file says later is of no account while that one lives.
    shell: Cell<Option<(i32, u64)>>,
    id: String,
    processes: BTreeMap<i32, Process>,
    /// As it was at the last few baselines. A copy has those of what it was made of, so it can answer for all it sent
    /// since before it was made, also once it has a baseline of its own to be copied from.
    networks: VecDeque<(String, Network)>,
    /// The first change seen. It stays: a change does not go away.
    change: Option<String>,
}

impl Watch {
    pub fn new(root: PathBuf, shell_pid_file: PathBuf) -> io::Result<Self> {
        Ok(Self {
            files: Files::new(root)?,
            shell_pid_file,
            shell: Cell::new(None),
            id: String::new(),
            processes: BTreeMap::new(),
            networks: VecDeque::new(),
            change: None,
        })
    }

    pub fn files(&self) -> &Files {
        &self.files
    }

    pub fn files_fd(&self) -> i32 {
        self.files.fd()
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn shell(&self) -> Option<i32> {
        let started = |pid: i32| processes::one(pid).filter(|it| !it.dead).map(|it| it.started);
        if let Some((pid, since)) = self.shell.get()
            && started(pid) == Some(since)
        {
            return Some(pid);
        }
        let pid = fs::read_to_string(&self.shell_pid_file).ok()?.trim().parse().ok()?;
        self.shell.set(started(pid).map(|since| (pid, since)));
        Some(pid)
    }

    pub fn mark(&mut self, id: &str) -> io::Result<()> {
        self.files.begin();
        self.files.let_go();
        // A write through a mapping is counted when it is the first since the disk has the page.
        for path in processes::mapped(&self.look()) {
            files::sync(&path);
        }
        self.id = id.to_owned();
        self.change = None;
        self.processes = self.look();
        self.networks.retain(|(known, _)| known != id);
        self.networks.push_back((id.to_owned(), Network::now()));
        if self.networks.len() > NETWORKS {
            self.networks.pop_front();
        }
        Ok(())
    }

    /// Reads what there is to read once a change is known, so that it does not pile up and new directories are watched.
    pub fn keep_up(&mut self) {
        let _ = self.files.changed();
    }

    pub fn freeze(&self) -> Frozen {
        processes::freeze(self.shell())
    }

    /// The processes that count: not the kernel's, init, this one, or the shell.
    fn look(&self) -> BTreeMap<i32, Process> {
        let own = std::process::id() as i32;
        let shell = self.shell();
        let mut all = processes::all();
        all.retain(|pid, it| {
            !it.kernel && *pid != 1 && *pid != own && !processes::is_guard(*pid) && Some(*pid) != shell && !it.dead
        });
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
        if self.change.is_none() && self.spoke_since(id, 0..2) {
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
        if !self.networks.iter().any(|(known, _)| known == id) {
            return Some("no such baseline".to_owned());
        }
        self.spoke_since(id, 1..2).then(|| "something was sent".to_owned())
    }

    fn spoke_since(&self, id: &str, ways: std::ops::Range<usize>) -> bool {
        let was = self.networks.iter().find(|(known, _)| known == id);
        was.is_none_or(|(_, was)| Network::now().spoke_since(was, ways))
    }
}

/// Counters of what went in and out, `[in, out]`.
///
/// The devices count every packet, also the kernel's own housekeeping: looking for an IPv6 router again and again, or
/// asking whose an address is. The protocols count only what is said, but over the loopback too. Something was said to
/// the outside when both moved.
#[derive(Default, PartialEq, Eq)]
struct Network {
    devices: BTreeMap<String, [u64; 2]>,
    said: [u64; 2],
}

impl Network {
    fn now() -> Self {
        let text = fs::read_to_string("/proc/net/dev").unwrap_or_default();
        let devices = text
            .lines()
            .filter_map(|line| {
                let (name, counts) = line.split_once(':')?;
                let counts: Vec<u64> = counts.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                Some((name.trim().to_owned(), [*counts.get(1)?, *counts.get(9)?]))
            })
            .filter(|(name, _)| name != "lo")
            .collect();
        // Everything over IPv4; TCP, which both share; and over IPv6 all but neighbour and router messages.
        let four = fs::read_to_string("/proc/net/snmp").unwrap_or_default();
        let six = fs::read_to_string("/proc/net/snmp6").unwrap_or_default();
        let of = |names: &[&str]| -> u64 {
            names
                .iter()
                .map(|name| in_pairs(&four, name) + in_lines(&six, name))
                .sum()
        };
        Self {
            devices,
            said: [
                of(&[
                    "Ip:InReceives",
                    "Tcp:InSegs",
                    "Udp6InDatagrams",
                    "Udp6NoPorts",
                    "Icmp6InEchos",
                    "Icmp6InEchoReplies",
                ]),
                of(&[
                    "Ip:OutRequests",
                    // For others, such as containers.
                    "Ip:ForwDatagrams",
                    "Ip6OutForwDatagrams",
                    "Tcp:OutSegs",
                    "Tcp:RetransSegs",
                    "Udp6OutDatagrams",
                    "Icmp6OutEchos",
                    "Icmp6OutEchoReplies",
                ]),
            ],
        }
    }

    fn spoke_since(&self, was: &Self, ways: std::ops::Range<usize>) -> bool {
        self.devices.keys().ne(was.devices.keys())
            || ways.into_iter().any(|way| {
                let packets = |of: &Self| of.devices.values().map(|counts| counts[way]).sum::<u64>();
                packets(self) != packets(was) && self.said[way] != was.said[way]
            })
    }
}

/// A counter of `/proc/net/snmp`, where a line of names comes before a line of numbers.
fn in_pairs(text: &str, name: &str) -> u64 {
    let Some((group, name)) = name.split_once(':') else {
        return 0;
    };
    let mut lines = text.lines().filter(|line| line.split(':').next() == Some(group));
    let (Some(names), Some(numbers)) = (lines.next(), lines.next()) else {
        return 0;
    };
    let at = names.split_whitespace().position(|it| it == name);
    at.and_then(|at| numbers.split_whitespace().nth(at)?.parse().ok())
        .unwrap_or(0)
}

fn in_lines(text: &str, name: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.trim().parse().ok())
        .unwrap_or(0)
}
