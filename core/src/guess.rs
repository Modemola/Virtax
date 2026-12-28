//! What is likely to be asked next, and whether it is worth running ahead.
//!
//! The guess is what followed the last command, the last time it was given. A copy is not free: afterwards both machines
//! pay for the first touch of each page they share, so a command may run much slower in a copy, by how much depends on the
//! host. So it is learned how long each command takes in a copy and otherwise, and how long the person takes to give it,
//! and a copy is made only for what should then come sooner.

use std::collections::HashMap;

#[derive(Default)]
pub struct History {
    lines: Vec<Given>,
    /// Lines that need the network, which a copy has not, and how many commands long they are not tried again.
    reaching: HashMap<String, usize>,
    /// What the first write to a page costs in a machine that was copied, in milliseconds, once known.
    page_costs: Option<f64>,
}

struct Given {
    line: String,
    /// Begun with a space, which asks a shell to forget it. It is never written down.
    secret: bool,
    /// From the prompt to its Enter, in milliseconds, when known.
    pause: Option<u64>,
    ran: Option<Ran>,
    /// How many pages of memory it was given.
    pages: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ran {
    /// As in any terminal, for so many milliseconds.
    Plainly(u64),
    /// In a copy.
    Ahead(u64),
    /// After a copy was made for nothing, which made it slower: it says nothing of either.
    Slowed(u64),
}

impl Ran {
    fn milliseconds(self) -> u64 {
        match self {
            Self::Plainly(it) | Self::Ahead(it) | Self::Slowed(it) => it,
        }
    }
}

impl History {
    const KEPT: usize = 2000;
    /// So much of a win is counted on.
    const SURE: f64 = 0.7;
    /// Making a copy takes about so long.
    const COPYING: f64 = 300.0;
    /// Winning less than this is not worth a copy.
    const WORTH: f64 = 300.0;
    /// After so many commands one that needed the network is tried again.
    const TRIED_AGAIN: usize = 50;
    /// How many of the last times count for how often a guess is right.
    const TIMES: usize = 4;
    /// How far back is looked for commands that ran both ways: this is asked at every prompt.
    const RECENT: usize = 200;

    /// A line was given.
    pub fn add(&mut self, line: &str, pause: Option<u64>) {
        let secret = line.starts_with(' ');
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        self.reaching.retain(|_, left| {
            *left -= 1;
            *left > 0
        });
        if self.lines.len() == Self::KEPT {
            self.lines.remove(0);
        }
        self.lines.push(Given {
            line: line.to_owned(),
            secret,
            pause,
            ran: None,
            pages: None,
        });
    }

    /// How many pages of memory the line given last took, of a machine that has so many.
    pub fn pages(&mut self, given: u64, all: u64) {
        if let Some(last) = self.lines.last_mut() {
            // A page it gave back and was given again is paid for once.
            last.pages = Some(given.min(all));
        }
    }

    /// What the first write to a page costs in a copy here, in nanoseconds.
    pub fn page_costs(&mut self, nanoseconds: u64) {
        // The least there was: the rest is from a host that had other things to do.
        let costs = nanoseconds as f64 / 1e6;
        self.page_costs = Some(self.page_costs.map_or(costs, |it| it.min(costs)));
    }

    /// A copy found that this line needs the network.
    pub fn reaches(&mut self, line: &str) {
        self.reaching.insert(line.to_owned(), Self::TRIED_AGAIN);
    }

    /// Takes what the shell remembers, when nothing better is known.
    pub fn past(&mut self, said: &str) {
        if self.lines.is_empty() {
            for line in said.replace('\r', "").split("\n\t") {
                self.add(line.strip_prefix(' ').unwrap_or(line), None);
            }
        }
    }

    /// All of it, to be kept for the next session: a line for each command.
    #[must_use]
    pub fn write(&self) -> String {
        let mut out = self
            .page_costs
            .map_or_else(String::new, |it| format!("page {:.0}\n", it * 1e6));
        for given in self
            .lines
            .iter()
            .filter(|it| !it.secret && !it.line.contains(['\n', '\r']))
        {
            let pause = given.pause.map_or("-".to_owned(), |it| it.to_string());
            let (how, took) = match given.ran {
                None => ("-", 0),
                Some(Ran::Plainly(it)) => ("plainly", it),
                Some(Ran::Ahead(it)) => ("ahead", it),
                Some(Ran::Slowed(it)) => ("slowed", it),
            };
            let pages = given.pages.map_or("-".to_owned(), |it| it.to_string());
            out += &format!("{pause} {how} {took} {pages} {}\n", given.line);
        }
        out
    }

    /// What [`History::write`] gave. A line that cannot be read is left out.
    #[must_use]
    pub fn read(said: &str) -> Self {
        let mut history = Self::default();
        for line in said.lines() {
            let mut words = line.splitn(5, ' ');
            if let Some(Ok(costs)) = line.strip_prefix("page ").map(str::parse) {
                history.page_costs(costs);
            }
            let (Some(pause), Some(how), Some(Ok(took)), Some(pages), Some(line)) = (
                words.next(),
                words.next(),
                words.next().map(str::parse),
                words.next(),
                words.next(),
            ) else {
                continue;
            };
            history.add(line, pause.parse().ok());
            match how {
                "plainly" => history.ran(Ran::Plainly(took)),
                "ahead" => history.ran(Ran::Ahead(took)),
                "slowed" => history.ran(Ran::Slowed(took)),
                _ => {}
            }
            if let (Ok(pages), Some(last)) = (pages.parse(), history.lines.last_mut()) {
                last.pages = Some(pages);
            }
        }
        history
    }

    /// How the line given last ran.
    pub fn ran(&mut self, ran: Ran) {
        if let Some(last) = self.lines.last_mut() {
            last.ran = Some(ran);
        }
    }

    /// What comes after the lines given, were those of `ahead` given too. Some, only if that, or the steps from
    /// there on to one at most `steps` away, should come sooner altogether, and all of them are likelier right than wrong.
    ///
    /// `ahead` has run already; the person has been at the prompt for `waited` milliseconds.
    #[must_use]
    pub fn next(&self, ahead: &[&str], steps: usize, waited: u64) -> Option<&str> {
        let before = self.lines.iter().rev().take(2).rev().map(|it| it.line.as_str());
        let mut path: Vec<&str> = before.collect();
        let before_ahead = path.len();
        // Both from the prompt on: when the person is done with a step if all goes on as thought, and when its copy is.
        // A pause nobody knows is taken for long: that is how it gets known.
        let (mut person, mut copy) = (0.0_f64, waited as f64);
        let pause = |given: &Given| given.pause.map_or(f64::INFINITY, |it| it as f64);
        for (at, line) in ahead.iter().enumerate() {
            person += pause(self.follows(&path)?.0);
            if at == 0 {
                person = person.max(waited as f64);
            }
            path.push(line);
        }
        let slower = self.slower();
        let (mut first, mut odds, mut won) = (None, 1.0, 0.0);
        for step in 0..steps {
            let (given, right) = self.follows(&path)?;
            odds *= right;
            // One to be forgotten is not even shown.
            if odds < 0.5
                || given.secret
                || !fit(&given.line)
                || waits(&given.line)
                || self.reaching.contains_key(&given.line)
            {
                return None;
            }
            let first = *first.get_or_insert(given.line.as_str());
            let (plainly, ahead) = match self.takes(&given.line) {
                (None, None) if quick(&given.line) => (0.0, 0.0),
                // Never timed: worth finding out.
                (None, None) => return Some(first),
                (Some(plainly), None) => (
                    plainly,
                    self.in_a_copy(&given.line, plainly).unwrap_or(plainly * slower),
                ),
                (None, Some(ahead)) => (ahead / slower, ahead),
                // It takes no longer plainly than it did in a copy; if that says so, it has become quicker since.
                (Some(plainly), Some(ahead)) => (plainly.min(ahead), ahead),
            };
            let mut enter = person + pause(given);
            if step == 0 && path.len() == before_ahead {
                enter = enter.max(waited as f64);
            }
            copy += Self::COPYING + ahead;
            person = enter.max(copy);
            // An early step may lose what a later one wins; what counts is all of it.
            let wins = plainly - if enter.is_infinite() { 0.0 } else { person - enter };
            // What is lost is lost at the next Enter; what is won lies further off, and is only thought.
            won += if wins > 0.0 { wins * Self::SURE } else { wins };
            if won * odds >= Self::WORTH {
                return Some(first);
            }
            path.push(&given.line);
        }
        None
    }

    /// How long a line took last, plainly and in a copy. If it never ran undisturbed, what is known is better than nothing.
    fn takes(&self, line: &str) -> (Option<f64>, Option<f64>) {
        let last = |which: fn(Ran) -> bool| {
            let times = self.lines.iter().rev().filter(|it| it.line == line);
            let mut times = times.filter_map(|it| it.ran).filter(|ran| which(*ran));
            times.next().map(|ran| ran.milliseconds() as f64)
        };
        let plainly = last(|ran| matches!(ran, Ran::Plainly(_)));
        let ahead = last(|ran| matches!(ran, Ran::Ahead(_)));
        match (plainly, ahead) {
            (None, None) => (last(|_| true), None),
            known => known,
        }
    }

    /// How long a line should take in a copy, by the memory it was given before and what a page costs here.
    fn in_a_copy(&self, line: &str, plainly: f64) -> Option<f64> {
        let pages = self
            .lines
            .iter()
            .rev()
            .filter(|it| it.line == line)
            .find_map(|it| it.pages)?;
        Some(plainly + pages as f64 * self.page_costs?)
    }

    /// How many times as long commands take in a copy here, by the last few that ran both ways.
    fn slower(&self) -> f64 {
        let mut seen: Vec<&str> = Vec::new();
        let mut all = Vec::new();
        for given in self.lines.iter().rev().take(Self::RECENT) {
            if all.len() == Self::TIMES {
                break;
            }
            if seen.contains(&given.line.as_str()) {
                continue;
            }
            seen.push(&given.line);
            if let (Some(plainly), Some(ahead)) = self.takes(&given.line)
                && plainly >= Self::WORTH
            {
                all.push((ahead / plainly).max(1.0));
            }
        }
        if all.is_empty() {
            1.0
        } else {
            all.iter().sum::<f64>() / all.len() as f64
        }
    }

    /// What followed the end of `path` the last time, and how often it did. Two commands say more than one, if they
    /// were given in this order before.
    fn follows(&self, path: &[&str]) -> Option<(&Given, f64)> {
        let last = path.last()?;
        let at = |at: usize| self.lines[at].line.as_str();
        let once: Vec<usize> = (1..self.lines.len()).rev().filter(|it| at(it - 1) == *last).collect();
        let twice: Vec<usize> = once
            .iter()
            .copied()
            .filter(|it| *it > 1 && path.len() > 1 && at(it - 2) == path[path.len() - 2])
            .collect();
        let mut times = if twice.is_empty() { once } else { twice };
        times.truncate(Self::TIMES);
        let next = &self.lines[*times.first()?];
        let right = times.iter().filter(|it| self.lines[**it].line == next.line).count();
        Some((next, right as f64 / times.len() as f64))
    }
}

/// Whether a line opens something that waits for its person, however long it took them: run ahead, it wins nothing.
fn waits(line: &str) -> bool {
    const WAITS: &[&str] = &[
        "emacs", "htop", "less", "man", "more", "mysql", "nano", "nvim", "psql", "screen", "sleep", "ssh", "sudoedit",
        "tig", "tmux", "top", "vi", "view", "vim", "watch",
    ];
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["sudo", first, ..] | [first, ..] if WAITS.contains(first) => true,
        // Without a program to run they ask for one.
        [first] => ["bash", "irb", "node", "python", "python3", "sh", "su", "zsh"].contains(first),
        _ => false,
    }
}

/// Whether a command nothing is known of is most likely quick.
fn quick(line: &str) -> bool {
    const QUICK: &[&str] = &[
        "alias", "cat", "cd", "chmod", "clear", "cp", "date", "echo", "env", "export", "file", "fg", "head", "help",
        "history", "jobs", "kill", "l", "la", "ll", "ln", "ls", "mkdir", "mv", "popd", "printf", "ps", "pushd", "pwd",
        "rm", "rmdir", "set", "source", "stat", "tail", "touch", "type", "unset", "which", "whoami",
    ];
    let mut words = line.split_whitespace();
    let first = words.next().unwrap_or_default();
    // Two commands in a line may be anything.
    !line.contains([';', '&', '|'])
        && (QUICK.contains(&first) || first.contains('=') || (first == "git" && words.next() != Some("clone")))
}

/// Whether a line can be typed ahead: plain text, and not one that ends the session.
fn fit(line: &str) -> bool {
    let first = line.split_whitespace().next().unwrap_or_default();
    !line.chars().any(char::is_control) && !["exit", "logout", "exec"].contains(&first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(lines: &[&str]) -> Option<String> {
        let mut history = History::default();
        for line in lines {
            history.add(line, None);
        }
        history.next(&[], 1, 0).map(Into::into)
    }

    #[test]
    fn the_latest_follower_is_guessed() {
        assert_eq!(after(&["edit", "test", "edit"]).as_deref(), Some("test"));
        assert_eq!(
            after(&["edit", "test", "edit", "build", "edit"]).as_deref(),
            Some("build")
        );
        assert_eq!(after(&["test", "test"]).as_deref(), Some("test"));
    }

    #[test]
    fn nothing_is_guessed_without_a_reason() {
        assert_eq!(after(&[]), None);
        assert_eq!(after(&["edit", "test"]), None);
        assert_eq!(after(&["edit", "exit", "edit"]), None);
        assert_eq!(after(&["edit", "a\tb", "edit"]), None);
    }

    #[test]
    fn nothing_is_guessed_that_is_not_worth_a_copy() {
        let mut history = History::default();
        for (line, took) in [("edit", 10), ("clear", 5), ("edit", 10)] {
            history.add(line, None);
            history.ran(Ran::Plainly(took));
        }
        assert_eq!(history.next(&[], 3, 0), None);
        for (line, took) in [("build", 4000), ("edit", 10)] {
            history.add(line, None);
            history.ran(Ran::Plainly(took));
        }
        assert_eq!(history.next(&[], 1, 0), Some("build"));
    }

    #[test]
    fn a_guess_wrong_more_often_than_right_is_not_made() {
        assert_eq!(after(&["edit", "a", "edit", "b", "edit", "c", "edit"]), None);
        assert_eq!(
            after(&["edit", "a", "edit", "b", "edit", "c", "edit", "c", "edit"]).as_deref(),
            Some("c")
        );
    }

    #[test]
    fn a_quick_step_is_taken_for_the_slow_one_behind_it() {
        let mut history = History::default();
        for (line, took) in [
            ("fetch", 900),
            ("status", 5),
            ("diff", 5),
            ("build", 4000),
            ("fetch", 900),
        ] {
            history.add(line, None);
            history.ran(Ran::Plainly(took));
        }
        assert_eq!(history.next(&[], 2, 0), None, "the build is three steps away");
        assert_eq!(history.next(&[], 3, 0), Some("status"));
        assert_eq!(history.next(&["status"], 2, 0), Some("diff"));
        assert_eq!(history.next(&["status", "diff"], 1, 0), Some("build"));
        assert_eq!(history.next(&["status", "diff", "other"], 1, 0), None);
    }

    #[test]
    fn two_commands_say_more_than_one() {
        // `make` is followed by `test` after `edit`, and by `ship` after `tag`.
        let lines = ["edit", "make", "test", "tag", "make", "ship", "edit", "make"];
        assert_eq!(after(&lines).as_deref(), Some("test"));
    }

    #[test]
    fn a_copy_that_would_come_later_is_not_made() {
        let mut history = History::default();
        let round = |history: &mut History, pause, ran| {
            history.add("build", Some(pause));
            history.ran(ran);
            history.add("edit", Some(1000));
        };
        history.add("edit", Some(1000));
        // Not yet known to be slower in a copy: 2 s of 4 are won.
        round(&mut history, 2000, Ran::Plainly(4000));
        assert_eq!(history.next(&[], 1, 0), Some("build"));
        // It took 9 s there. With 2 s to run ahead, 7 are left, and plainly it takes 4.
        round(&mut history, 2000, Ran::Ahead(9000));
        assert_eq!(history.next(&[], 1, 0), None);
        // Given 7 s, 2 are left.
        round(&mut history, 7000, Ran::Plainly(4000));
        assert_eq!(history.next(&[], 1, 0), Some("build"));
        // What is known of one command serves for another that never ran in a copy.
        history.add("other", Some(2000));
        history.ran(Ran::Plainly(4000));
        history.add("edit", Some(1000));
        history.add("other", Some(2000));
        history.add("edit", Some(1000));
        assert_eq!(history.next(&[], 1, 0), None);
    }

    #[test]
    fn the_pauses_on_the_way_count_for_a_later_step() {
        let mut history = History::default();
        for (line, pause, ran) in [
            ("b", 1000, Ran::Ahead(9000)),
            ("z", 0, Ran::Plainly(5)),
            ("a", 9000, Ran::Plainly(2000)),
            ("b", 1000, Ran::Plainly(4000)),
            ("z", 0, Ran::Plainly(5)),
        ] {
            history.add(line, Some(pause));
            history.ran(ran);
        }
        // `a` was done at once: 9 + 1 s are left for `b`.
        assert_eq!(history.next(&["a"], 2, 100), Some("b"));
        // The person has thought for 8 s already: 1 + 1 s are left, too few.
        assert_eq!(history.next(&["a"], 1, 8000), None);
    }

    #[test]
    fn what_was_learned_is_kept_but_not_what_was_to_be_forgotten() {
        let mut history = History::default();
        for (line, pause, ran) in [
            ("make  all", Some(900), Some(Ran::Plainly(4000))),
            (" export KEY=secret", Some(5), Some(Ran::Plainly(1))),
            ("make test", None, Some(Ran::Ahead(7000))),
            ("ls", Some(1), None),
        ] {
            history.add(line, pause);
            if let Some(ran) = ran {
                history.ran(ran);
            }
        }
        history.pages(70, 50);
        history.page_costs(21_000);
        let written = history.write();
        assert_eq!(
            written,
            "page 21000\n900 plainly 4000 - make  all\n- ahead 7000 - make test\n1 - 0 50 ls\n"
        );
        assert_eq!(History::read(&written).write(), written);
        assert_eq!(
            History::read("nonsense\n5 plainly x - y\n1 - 0 - ls\n").write(),
            "1 - 0 - ls\n"
        );
    }

    #[test]
    fn the_shells_memory_serves_a_first_session() {
        let mut history = History::default();
        history.past("\t vim a.c\r\n\t make\r\n\t cat <<X\r\nmore\r\n\t vim a.c\r\n\t make\r\n\t vim a.c");
        assert_eq!(history.next(&[], 1, 0), Some("make"));
        // Once something is known, it is not overwritten.
        history.past("\t vim a.c\n\t other\n\t vim a.c");
        assert_eq!(history.next(&[], 1, 0), Some("make"));
    }

    #[test]
    fn neither_the_quick_nor_what_needs_the_network_is_tried() {
        let mut history = History::default();
        history.past("\t a\n\t ls -l\n\t a\n\t ls -l\n\t b\n\t npm install\n\t a");
        assert_eq!(history.next(&[], 1, 0), None);
        history.add("b", None);
        assert_eq!(history.next(&[], 1, 0), Some("npm install"));
        history.reaches("npm install");
        assert_eq!(history.next(&[], 1, 0), None);
        for _ in 0..History::TRIED_AGAIN {
            history.add("b", None);
        }
        assert!(history.reaching.is_empty());
    }

    #[test]
    fn an_editor_is_not_opened_ahead_however_long_it_was_open() {
        let mut history = History::default();
        for line in ["make", "vim a.c", "make", "vim a.c", "make"] {
            history.add(line, Some(5000));
            history.ran(Ran::Plainly(20_000));
        }
        assert_eq!(history.next(&[], 1, 0), None);
        history.add("vim a.c", Some(5000));
        assert_eq!(history.next(&[], 1, 0), Some("make"));
    }

    #[test]
    fn a_step_that_loses_more_than_the_next_one_wins_is_not_made() {
        let mut history = History::default();
        for (line, pause, ran) in [
            ("migrate", 3000, Ran::Ahead(5400)),
            ("restore", 900, Ran::Plainly(2200)),
            ("edit", 1000, Ran::Plainly(5)),
            ("restore", 900, Ran::Ahead(8500)),
            ("migrate", 3000, Ran::Plainly(5400)),
            ("edit", 1000, Ran::Plainly(5)),
        ] {
            history.add(line, Some(pause));
            history.ran(ran);
        }
        // `restore` comes 5.7 s later than plainly, and `migrate` wins its 5.4 at the most.
        assert_eq!(history.next(&[], 3, 0), None);
        // With 6 s before it the two win.
        history.lines[3].pause = Some(6000);
        assert_eq!(history.next(&[], 3, 0), Some("restore"));
    }

    #[test]
    fn what_a_copy_costs_is_known_before_the_first() {
        let mut history = History::default();
        for (line, pause, took, pages) in [
            ("edit", 1000, 5, 100),
            ("restore", 3000, 2200, 200_000),
            ("edit", 1000, 5, 100),
        ] {
            history.add(line, Some(pause));
            history.ran(Ran::Plainly(took));
            history.pages(pages, 262_144);
        }
        assert_eq!(history.next(&[], 1, 0), Some("restore"));
        // At 25 microseconds a page it would take 5 s more.
        history.page_costs(90_000);
        history.page_costs(25_000);
        assert_eq!(history.next(&[], 1, 0), None);
        // On a host where a page costs 2 it takes 0.4 s more, while the person thinks for 3.
        history.page_costs(2_000);
        assert_eq!(history.next(&[], 1, 0), Some("restore"));
    }
}
