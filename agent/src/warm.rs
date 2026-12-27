//! Touches the machine's free memory, so that what is written there later is written at once.
//!
//! After a point is taken, machines share their memory, and the first write to each page of 4 KiB is slow: it leaves the
//! machine, for the host to copy the page. A copy has time for that while the person thinks.

use std::fs;

/// Left alone whatever is free, in KiB: the machine may want it at once.
const LEFT: u64 = 64 << 10;

/// The processes that touch. They are this program's own doing, never a change of the machine's, until the last trace of
/// them is gone: giving back much memory takes a killed one a while.
#[derive(Default)]
pub struct Warmers(Vec<i32>);

impl Warmers {
    /// Touches at most so many MiB of what is free now. It never makes the machine give up what it has cached.
    pub fn start(&mut self, most: u64) {
        let free = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| field(&text, "MemFree:"));
        let bytes = (free.unwrap_or(0).saturating_sub(LEFT).min(most << 10) << 10) as usize;
        if bytes == 0 {
            return;
        }
        // SAFETY: this program has one thread, and the child makes only plain system calls and never returns.
        unsafe {
            match libc::fork() {
                0 => {
                    touch(bytes);
                    libc::_exit(0)
                }
                pid if pid > 0 => self.0.push(pid),
                _ => {}
            }
        }
    }

    /// Ends them, without waiting until they are gone.
    pub fn stop(&mut self) {
        for pid in &self.0 {
            // SAFETY: a number in the list is still a child's: only `clear` waits for one.
            unsafe { libc::kill(*pid, libc::SIGKILL) };
        }
    }

    /// Lets go of those that are gone.
    pub fn clear(&mut self) {
        // SAFETY: no status is asked for.
        self.0
            .retain(|pid| unsafe { libc::waitpid(*pid, std::ptr::null_mut(), libc::WNOHANG) } == 0);
    }

    pub fn pids(&self) -> &[i32] {
        &self.0
    }
}

/// Only when nothing else has work, and first to go should memory run short.
unsafe fn touch(bytes: usize) {
    // SAFETY: plain system calls; the mapping is written only within its length.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
        let idle: libc::sched_param = std::mem::zeroed();
        libc::sched_setscheduler(0, libc::SCHED_IDLE, &raw const idle);
        let score = libc::open(c"/proc/self/oom_score_adj".as_ptr(), libc::O_WRONLY);
        libc::write(score, c"1000".as_ptr().cast(), 4);
        let memory = libc::mmap(
            std::ptr::null_mut(),
            bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
            -1,
            0,
        );
        if memory != libc::MAP_FAILED {
            libc::madvise(memory, bytes, libc::MADV_HUGEPAGE);
            for at in (0..bytes).step_by(4096) {
                memory.cast::<u8>().add(at).write_volatile(1);
            }
        }
    }
}

fn field(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.split_whitespace().next()?.parse().ok())
}
