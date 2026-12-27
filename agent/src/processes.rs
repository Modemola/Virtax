//! What the machine's processes did, and holding them still.

use std::collections::BTreeMap;
use std::fs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub parent: i32,
    pub state: char,
    pub kernel: bool,
    /// When it started: with the number, it says which process it is.
    pub started: u64,
    pub name: String,
    /// Bytes given to write calls, write calls, and bytes of files made dirty (by a mapping too).
    pub wrote: [u64; 3],
}

const KERNEL_THREAD: u64 = 0x0020_0000;

pub fn all() -> BTreeMap<i32, Process> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .filter_map(|pid| Some((pid, one(pid)?)))
        .collect()
}

fn one(pid: i32) -> Option<Process> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let io = fs::read_to_string(format!("/proc/{pid}/io")).unwrap_or_default();
    let count = |key: &str| {
        io.lines()
            .find_map(|line| line.strip_prefix(key)?.trim().parse().ok())
            .unwrap_or(0)
    };
    Some(Process {
        parent: fields.get(1)?.parse().ok()?,
        state: fields.first()?.chars().next()?,
        kernel: fields.get(6)?.parse::<u64>().ok()? & KERNEL_THREAD != 0,
        started: fields.get(19)?.parse().ok()?,
        name: name.to_owned(),
        wrote: [count("wchar:"), count("syscw:"), count("write_bytes:")],
    })
}

/// Processes held still; they go on when this is dropped.
pub struct Frozen(Vec<i32>);

impl Drop for Frozen {
    fn drop(&mut self) {
        // The shell was stopped first and goes on last, so that it does not see its children stop.
        for pid in self.0.iter().rev() {
            // SAFETY: a plain signal.
            unsafe { libc::kill(*pid, libc::SIGCONT) };
        }
    }
}

/// Stops every process but the kernel's, init, this one and its warmers, until none is left running. What was stopped already
/// stays so afterwards.
pub fn freeze(first: Option<i32>, warmers: &[i32]) -> Frozen {
    let own = std::process::id() as i32;
    let mut frozen = Frozen(Vec::new());
    let mut stop = |pid: i32| {
        // SAFETY: a plain signal.
        if unsafe { libc::kill(pid, libc::SIGSTOP) } == 0 {
            frozen.0.push(pid);
        }
    };
    let ours = |pid: i32, it: &Process| pid == 1 || pid == own || warmers.contains(&pid) || it.kernel;
    if let Some(first) = first {
        stop(first);
    }
    let mut done: Vec<i32> = first.into_iter().collect();
    // A process may start another while it is being stopped: look until nothing new is found.
    loop {
        let mut news = false;
        for (pid, it) in all() {
            if !ours(pid, &it) && !matches!(it.state, 'T' | 'Z' | 'X') && !done.contains(&pid) {
                stop(pid);
                done.push(pid);
                news = true;
            }
        }
        if !news {
            break;
        }
    }
    // The signal is sent; wait until each has really stopped.
    for _ in 0..200 {
        if done
            .iter()
            .all(|pid| one(*pid).is_none_or(|it| matches!(it.state, 'T' | 't' | 'Z' | 'X' | 'D')))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    frozen
}
