//! What the machine's processes did, and holding them still.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub parent: i32,
    pub state: char,
    pub kernel: bool,
    /// All of it has ended. One whose first thread ended while others go on calls itself a zombie, and is none.
    pub dead: bool,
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

pub fn one(pid: i32) -> Option<Process> {
    // A name may be cut in the middle of a letter.
    let stat = String::from_utf8_lossy(&fs::read(format!("/proc/{pid}/stat")).ok()?).into_owned();
    let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let io = fs::read_to_string(format!("/proc/{pid}/io")).unwrap_or_default();
    let count = |key: &str| {
        io.lines()
            .find_map(|line| line.strip_prefix(key)?.trim().parse().ok())
            .unwrap_or(0)
    };
    let state = fields.first()?.chars().next()?;
    let threads: u64 = fields.get(17)?.parse().ok()?;
    Some(Process {
        parent: fields.get(1)?.parse().ok()?,
        state,
        dead: state == 'X' || state == 'Z' && threads < 2,
        kernel: fields.get(6)?.parse::<u64>().ok()? & KERNEL_THREAD != 0,
        started: fields.get(19)?.parse().ok()?,
        name: name.to_owned(),
        wrote: [count("wchar:"), count("syscw:"), count("write_bytes:")],
    })
}

/// Whether every thread of a process stands still.
fn stands_still(pid: i32) -> bool {
    let Ok(threads) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return true;
    };
    threads.flatten().all(|thread| {
        let stat = fs::read(thread.path().join("stat")).unwrap_or_default();
        let state = stat.iter().rposition(|b| *b == b')').and_then(|at| stat.get(at + 2));
        // One that waits for a disk, or for a child it shares its memory with, may go on writing.
        state.is_none_or(|it| matches!(it, b'T' | b't' | b'Z' | b'X'))
    })
}

/// The process that lets the others go on when this one is killed, and where it is told of them.
static GUARD: AtomicI32 = AtomicI32::new(0);
static TOLD: AtomicI32 = AtomicI32::new(-1);
/// As many as it has room for.
const GUARDED: usize = 32768;

/// Starts it. To be called while there is a single thread.
pub fn guard() -> io::Result<()> {
    let mut ends = [0_i32; 2];
    // SAFETY: room for two descriptors.
    if unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: there is a single thread, so the child may go on as any program.
    match unsafe { libc::fork() } {
        -1 => Err(io::Error::last_os_error()),
        0 => {
            // SAFETY: plain calls. It holds nothing of the one it guards, whose end must be seen by who reads it.
            unsafe {
                libc::setsid();
                for fd in 0..256 {
                    if fd != ends[0] {
                        libc::close(fd);
                    }
                }
            }
            watch_over(ends[0])
        }
        child => {
            // SAFETY: its own end, no longer of use here.
            unsafe { libc::close(ends[0]) };
            GUARD.store(child, Ordering::Relaxed);
            TOLD.store(ends[1], Ordering::Relaxed);
            Ok(())
        }
    }
}

pub fn is_guard(pid: i32) -> bool {
    pid == GUARD.load(Ordering::Relaxed)
}

/// Reads numbers of processes held still, 0 for "none any more", until the writer is gone.
fn watch_over(from: i32) -> ! {
    let mut held: Vec<i32> = Vec::with_capacity(GUARDED);
    let mut number = [0_u8; 4];
    loop {
        // SAFETY: the buffer is valid for its length; so short a message comes whole.
        let got = unsafe { libc::read(from, number.as_mut_ptr().cast(), number.len()) };
        if got < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        if got != number.len() as isize {
            break;
        }
        match i32::from_ne_bytes(number) {
            0 => held.clear(),
            pid if held.len() < GUARDED => held.push(pid),
            _ => {}
        }
    }
    go_on(&held);
    std::process::exit(0)
}

fn tell_guard(pid: i32) {
    let number = pid.to_ne_bytes();
    // SAFETY: the buffer is valid for its length. Without a guard there is nobody to tell.
    unsafe { libc::write(TOLD.load(Ordering::Relaxed), number.as_ptr().cast(), number.len()) };
}

fn go_on(held: &[i32]) {
    // The shell was stopped first and goes on last, so that it does not see its children stop.
    for pid in held.iter().rev() {
        // SAFETY: a plain signal.
        unsafe { libc::kill(*pid, libc::SIGCONT) };
    }
}

/// The files of a disk that processes write to through a shared mapping.
pub fn mapped(all: &BTreeMap<i32, Process>) -> BTreeSet<PathBuf> {
    let mut files = BTreeSet::new();
    for pid in all.keys() {
        let maps = fs::read(format!("/proc/{pid}/maps")).unwrap_or_default();
        for line in maps.split(|b| *b == b'\n') {
            // FROM-TO PERMISSIONS OFFSET DEVICE INODE   PATH
            let mut words = line.splitn(6, |b| *b == b' ');
            let shared = words
                .nth(1)
                .is_some_and(|it| it.get(1) == Some(&b'w') && it.get(3) == Some(&b's'));
            let path = words.nth(3).map(<[u8]>::trim_ascii_start).unwrap_or_default();
            if shared && path.starts_with(b"/") && !path.starts_with(b"/dev/") {
                files.insert(PathBuf::from(OsStr::from_bytes(path)));
            }
        }
    }
    files
}

/// Processes held still; they go on when this is dropped, or this program ends.
pub struct Frozen {
    held: Vec<i32>,
    /// The first that would not stand still.
    pub moving: Option<i32>,
}

impl Frozen {
    /// They never go on.
    pub fn for_good(self) {
        tell_guard(0);
        std::mem::forget(self);
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        go_on(&self.held);
        tell_guard(0);
    }
}

/// Stops every process but the kernel's, init and this one, until none is left running. What was stopped already
/// stays so afterwards.
pub fn freeze(first: Option<i32>) -> Frozen {
    let own = std::process::id() as i32;
    let mut frozen = Frozen {
        held: Vec::new(),
        moving: None,
    };
    let mut stop = |pid: i32| {
        // Told first: a kill in between must not leave one behind.
        tell_guard(pid);
        // SAFETY: a plain signal.
        if unsafe { libc::kill(pid, libc::SIGSTOP) } == 0 {
            frozen.held.push(pid);
        }
    };
    let ours = |pid: i32, it: &Process| pid == 1 || pid == own || is_guard(pid) || it.kernel;
    if let Some(first) = first {
        stop(first);
    }
    let mut done: Vec<i32> = first.into_iter().collect();
    // A process may start another while it is being stopped: look until nothing new is found.
    loop {
        let mut news = false;
        for (pid, it) in all() {
            if !ours(pid, &it) && it.state != 'T' && !it.dead && !done.contains(&pid) {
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
        frozen.moving = done.iter().copied().find(|pid| !stands_still(*pid));
        if frozen.moving.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    frozen
}
