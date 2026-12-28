//! Changes to files, by inotify on every directory. Writes through a shared mapping make no event: the processes'
//! own counters tell of those.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const EVENTS: u32 = libc::IN_MODIFY
    | libc::IN_ATTRIB
    | libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_ONLYDIR
    | libc::IN_DONT_FOLLOW
    | libc::IN_EXCL_UNLINK;
/// What the kernel makes up, and Already's own directory.
const NOT: [&str; 4] = ["proc", "sys", "dev", OURS];
const OURS: &str = ".already";
/// But this one holds what programs put there.
const SHARED: &str = "dev/shm";

/// What Virtax's own init writes when it gives a machine its name and its name servers, then moves in place. It does so in
/// each copy as it starts, so it tells nothing of what the person's programs do.
const VIRTAX: [&str; 3] = ["hostname.virtax", "hosts.virtax", ".resolv.conf.virtax"];

/// Where to begin when everything is to be seen.
pub fn tops(root: &Path) -> Vec<PathBuf> {
    let shared = root.join(SHARED);
    let mut tops = vec![root.to_owned()];
    tops.extend(shared.is_dir().then_some(shared));
    tops
}

/// Whether something in a directory is the kernel's or Virtax's, or what Already writes there while a command runs. All
/// else of Already's is told of: a command has no business there.
pub fn not_the_persons(root: &Path, directory: &Path, name: &std::ffi::OsStr) -> bool {
    directory == root && NOT.iter().any(|not| name == *not && *not != OURS)
        || directory == root.join(OURS) && name == "cwd"
        || directory == root.join("etc") && VIRTAX.iter().any(|it| name == *it)
}

fn mounts() -> Vec<u8> {
    fs::read("/proc/self/mountinfo").unwrap_or_default()
}

/// Has the disk hold all of a file. Never waits for a pipe, and never follows a link.
pub fn sync(path: &Path) {
    let mut open = fs::OpenOptions::new();
    open.read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    if let Ok(file) = open.open(path)
        && file.metadata().is_ok_and(|it| it.is_file())
    {
        let _ = file.sync_data();
    }
}

const WRITTEN_MOST: usize = 4096;
const LARGE: u64 = 1 << 20;

pub struct Files {
    fd: OwnedFd,
    root: PathBuf,
    etc: PathBuf,
    names: HashMap<i32, PathBuf>,
    /// Files that were written to, for [`Files::let_go`].
    written: HashSet<PathBuf>,
    /// Files Virtax put in place, with the number and time they had then.
    by_virtax: HashMap<PathBuf, (u64, i64, i64)>,
    /// The file systems there were when all was watched last.
    mounts: Vec<u8>,
    /// A directory could not be watched, so nothing can be promised.
    blind: Option<String>,
}

impl Files {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        let _ = fs::write("/proc/sys/fs/inotify/max_user_watches", "4194304");
        let _ = fs::write("/proc/sys/fs/inotify/max_queued_events", "1048576");
        // SAFETY: plain call; the result is checked.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a new descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut files = Self {
            fd,
            etc: root.join("etc"),
            root,
            names: HashMap::new(),
            written: HashSet::new(),
            by_virtax: HashMap::new(),
            mounts: mounts(),
            blind: None,
        };
        files.watch_all();
        Ok(files)
    }

    pub fn fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    fn watch_all(&mut self) {
        self.watch_under(tops(&self.root));
    }

    /// Forgets what changed so far. Nothing tells of a new file system, so it is looked for.
    pub fn begin(&mut self) {
        let _ = self.changed();
        let mounts = mounts();
        if mounts != self.mounts {
            self.mounts = mounts;
            self.watch_all();
            let _ = self.changed();
        }
    }

    fn watch_under(&mut self, mut left: Vec<PathBuf>) {
        while let Some(directory) = left.pop() {
            if !self.watch(&directory) {
                continue;
            }
            // Watched first and listed second: what appears in between is seen by one of the two.
            let Ok(entries) = fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let skipped = directory == self.root && NOT.iter().any(|not| entry.file_name() == *not);
                if !skipped && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    left.push(entry.path());
                }
            }
        }
    }

    fn watch(&mut self, directory: &Path) -> bool {
        let Ok(name) = CString::new(directory.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a valid descriptor and a string that ends in a zero.
        let watch = unsafe { libc::inotify_add_watch(self.fd(), name.as_ptr(), EVENTS) };
        if watch < 0 {
            let error = io::Error::last_os_error();
            // It may be gone, or a file by now: that made an event of its own.
            if !matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) {
                self.blind = Some(format!("cannot watch {}: {error}", directory.display()));
            }
            return false;
        }
        self.names.insert(watch, directory.to_owned());
        true
    }

    /// Has the kernel forget what it keeps in memory of the larger files that were written to; the disk has it. To be done
    /// before the machine is copied: a program that writes to such a file again runs several times slower in both machines when its
    /// old pages are shared, and at its usual pace when they are gone (`measure/slowdown.py`).
    pub fn let_go(&mut self) {
        self.written.retain(|path| {
            let mut open = fs::OpenOptions::new();
            // Never waits, for a pipe, and never follows a link.
            open.read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
            let Ok(file) = open.open(path) else {
                return false;
            };
            if file.metadata().is_ok_and(|it| it.is_file() && it.len() >= LARGE) {
                // SAFETY: a valid descriptor. What has not reached the disk yet stays.
                unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
            }
            true
        });
    }

    /// Whether a file is as Virtax put it in place.
    pub fn is_by_virtax(&self, path: &Path, inode: u64, modified: (i64, i64)) -> bool {
        self.by_virtax.get(path) == Some(&(inode, modified.0, modified.1))
    }

    /// Reads all events there are; the first, in words. New directories are watched from here on.
    pub fn changed(&mut self) -> Option<String> {
        let mut first = None;
        let mut missed = false;
        let mut by_virtax = None;
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            // SAFETY: the buffer is valid for its length.
            let got = unsafe { libc::read(self.fd(), buffer.as_mut_ptr().cast(), buffer.len()) };
            if got <= 0 {
                break;
            }
            let mut at = 0;
            while at < got as usize {
                let number = |from: usize| u32::from_ne_bytes(buffer[from..from + 4].try_into().unwrap_or_default());
                let (watch, mask, length) = (number(at) as i32, number(at + 4), number(at + 12) as usize);
                let cookie = number(at + 8);
                let name = &buffer[at + 16..at + 16 + length];
                let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
                at += 16 + length;
                if mask & libc::IN_Q_OVERFLOW != 0 {
                    first.get_or_insert_with(|| "too many files changed to follow".to_owned());
                    missed = true;
                    continue;
                }
                let Some(directory) = self.names.get(&watch) else {
                    continue;
                };
                let path = directory.join(std::ffi::OsStr::from_bytes(name));
                if mask & libc::IN_IGNORED != 0 {
                    self.names.remove(&watch);
                    continue;
                }
                if directory == &self.root && NOT.iter().any(|not| name == not.as_bytes()) {
                    continue;
                }
                if directory == &self.etc && VIRTAX.iter().any(|it| name == it.as_bytes()) {
                    if mask & libc::IN_MOVED_FROM != 0 {
                        by_virtax = Some(cookie);
                    }
                    continue;
                }
                if mask & libc::IN_MOVED_TO != 0 && by_virtax.is_some_and(|it| it == cookie) {
                    if let Ok(it) = fs::symlink_metadata(&path) {
                        self.by_virtax.insert(path, (it.ino(), it.mtime(), it.mtime_nsec()));
                    }
                    continue;
                }
                first.get_or_insert_with(|| format!("file {}", path.display()));
                if mask & libc::IN_MODIFY != 0 && self.written.len() < WRITTEN_MOST {
                    self.written.insert(path.clone());
                }
                if mask & libc::IN_ISDIR != 0 && mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0 {
                    self.watch_under(vec![path]);
                }
            }
        }
        if missed {
            // Directories may have been made that nobody told of.
            self.watch_all();
        }
        if first.is_none() && mounts() != self.mounts {
            first = Some("a file system was mounted or taken away".to_owned());
        }
        first.or_else(|| self.blind.clone())
    }
}
