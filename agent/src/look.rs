//! What a command did: the files and processes of the machine before it and after.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::files;
use crate::processes;

/// How many of each kind are named.
const NAMED: usize = 5;

#[derive(PartialEq, Eq)]
struct File {
    size: u64,
    inode: u64,
    /// Mode and owner: all there is to compare of a directory, whose time changes with what is in it.
    kept: (u32, u32, u32),
    modified: (i64, i64),
    /// A program can set the time above to what it was, but not this one.
    touched: (i64, i64),
}

pub struct Look {
    files: BTreeMap<PathBuf, File>,
    /// By number and start, so that another of the same number is another.
    processes: BTreeMap<(i32, u64), String>,
}

impl Look {
    pub fn new(root: &Path, shell: Option<i32>) -> Self {
        let mut files = BTreeMap::new();
        let mut left = files::tops(root);
        while let Some(directory) = left.pop() {
            let Ok(entries) = fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries.flatten() {
                if files::not_the_persons(root, &directory, &entry.file_name()) {
                    continue;
                }
                // Of a link, itself.
                let Ok(it) = entry.metadata() else { continue };
                let path = entry.path();
                if it.is_dir() {
                    left.push(path.clone());
                }
                let of_file = |value: u64| if it.is_dir() { 0 } else { value };
                files.insert(
                    path,
                    File {
                        size: of_file(it.size()),
                        inode: it.ino(),
                        kept: (it.mode(), it.uid(), it.gid()),
                        modified: if it.is_dir() {
                            (0, 0)
                        } else {
                            (it.mtime(), it.mtime_nsec())
                        },
                        touched: if it.is_dir() {
                            (0, 0)
                        } else {
                            (it.ctime(), it.ctime_nsec())
                        },
                    },
                );
            }
        }
        let own = std::process::id() as i32;
        let mut all = processes::all();
        all.retain(|pid, it| {
            !it.kernel && *pid != 1 && *pid != own && !processes::is_guard(*pid) && Some(*pid) != shell && !it.dead
        });
        Self {
            files,
            processes: all.into_iter().map(|(pid, it)| ((pid, it.started), it.name)).collect(),
        }
    }

    /// `GONE BYTES CHANGED NEW STARTED ENDED`, then the largest of each: `KIND BEFORE AFTER NAME`, all parted by tabs.
    pub fn since(&self, was: &Self, known: &files::Files) -> String {
        let (mut gone, mut changed, mut new) = (Vec::new(), Vec::new(), Vec::new());
        for (path, before) in &was.files {
            match self.files.get(path) {
                None => gone.push((before.size, 0, path)),
                Some(after) if known.is_by_virtax(path, after.inode, after.modified) => {}
                Some(after) if after != before => changed.push((before.size, after.size, path)),
                Some(_) => {}
            }
        }
        for (path, after) in &self.files {
            if !was.files.contains_key(path) {
                new.push((0, after.size, path));
            }
        }
        // A directory goes without saying when something in it is told of.
        within(&mut gone);
        within(&mut new);
        let names = |of: &BTreeMap<(i32, u64), String>, not: &BTreeMap<(i32, u64), String>| -> Vec<String> {
            let mut names = Vec::new();
            names.extend(
                of.iter()
                    .filter(|(key, _)| !not.contains_key(key))
                    .map(|(_, name)| name.clone()),
            );
            names
        };
        let (started, ended) = (
            names(&self.processes, &was.processes),
            names(&was.processes, &self.processes),
        );
        let mut out = format!(
            "{} {} {} {} {} {}",
            gone.len(),
            gone.iter().map(|it| it.0).sum::<u64>(),
            changed.len(),
            new.len(),
            started.len(),
            ended.len()
        );
        for (kind, list) in [('-', &mut gone), ('~', &mut changed), ('+', &mut new)] {
            // What Python keeps for itself comes last, however large.
            let kept = |path: &Path| path.components().any(|it| it.as_os_str() == "__pycache__");
            list.sort_by_key(|(before, after, path)| (kept(path), std::cmp::Reverse(*before.max(after))));
            for (before, after, path) in list.iter().take(NAMED) {
                let _ = write!(
                    out,
                    "\t{kind} {before} {after} {}",
                    path.to_string_lossy().escape_debug()
                );
            }
        }
        for (kind, list) in [('>', &started), ('<', &ended)] {
            for name in list.iter().take(NAMED) {
                let _ = write!(out, "\t{kind} 0 0 {}", name.escape_debug());
            }
        }
        out
    }
}

/// Takes out each directory that has something else of the list in it. The list is in the order of its paths.
fn within(list: &mut Vec<(u64, u64, &PathBuf)>) {
    let paths: Vec<&PathBuf> = list.iter().map(|it| it.2).collect();
    let mut at = 0;
    list.retain(|_| {
        at += 1;
        // Paths are ordered part by part, so what is in a directory comes right after it.
        !paths.get(at).is_some_and(|next| next.starts_with(paths[at - 1]))
    });
}
