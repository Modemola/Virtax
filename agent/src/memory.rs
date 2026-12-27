//! What a copy costs. Two machines share their memory after one was copied, and whichever first writes to a page pays for
//! it. How much depends on the host, so it is measured; how much a command writes to is counted by the kernel.

use std::fs;
use std::time::Instant;

const PAGE: usize = 4096;
const PAGES: usize = 256;

pub struct Memory(Vec<u8>);

impl Memory {
    pub fn new() -> Self {
        Self(vec![1; PAGE * PAGES])
    }

    /// What the first write to a page costs since this machine was last copied, or made as a copy, in nanoseconds. True once: the pages
    /// are this machine's own afterwards.
    pub fn cost(&mut self) -> u128 {
        let began = Instant::now();
        for page in self.0.chunks_mut(PAGE) {
            // SAFETY: a valid byte; volatile, so that the write is not left out.
            unsafe { page.as_mut_ptr().write_volatile(2) };
        }
        began.elapsed().as_nanos() / PAGES as u128
    }
}

/// How many pages were given out since the machine started, and how many it has.
pub fn pages() -> (u64, u64) {
    let sum = |path: &str, starts: &str| -> u64 {
        let text = fs::read_to_string(path).unwrap_or_default();
        let lines = text.lines().filter(|line| line.starts_with(starts));
        lines
            .filter_map(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
            .sum()
    };
    (sum("/proc/vmstat", "pgalloc_"), sum("/proc/meminfo", "MemTotal:") / 4)
}
