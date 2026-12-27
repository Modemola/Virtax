//! What is likely to be asked next, and whether it is worth running ahead.
//!
//! The guess is what followed the last command, the last time it was given. A copy is not free: afterwards both machines
//! pay for the first touch of each page they share, so a command may run much slower in a copy, by how much depends on the
//! host. So it is learned how long each command takes in a copy and otherwise, and how long the person takes to give it,
//! and a copy is made only for what should then come sooner.

#[derive(Default)]
pub struct History {
    lines: Vec<Given>,
}

struct Given {
    line: String,
    /// From the prompt to its Enter, in milliseconds, when known.
    pause: Option<u64>,
    ran: Option<Ran>,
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
    /// Winning less than this is not worth a copy.
    const WORTH: f64 = 300.0;
    /// How many of the last times count for how often a guess is right.
    const TIMES: usize = 4;

    /// A line was given.
    pub fn add(&mut self, line: &str, pause: Option<u64>) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.lines.len() == Self::KEPT {
            self.lines.remove(0);
        }
        self.lines.push(Given {
            line: line.to_owned(),
            pause,
            ran: None,
        });
    }

    /// How the line given last ran.
    pub fn ran(&mut self, ran: Ran) {
        if let Some(last) = self.lines.last_mut() {
            last.ran = Some(ran);
        }
    }

    /// What comes after the lines given, were those of `ahead` given too. Some, only if that or something at most
    /// `steps` steps from there is worth a copy, and all up to it is likelier right than wrong.
    ///
    /// `ahead` has run already; the person has been at the prompt for `waited` milliseconds.
    #[must_use]
    pub fn next(&self, ahead: &[&str], steps: usize, waited: u64) -> Option<&str> {
        let before = self.lines.iter().rev().take(2).rev().map(|it| it.line.as_str());
        let mut path: Vec<&str> = before.collect();
        // How long until the Enter of the step looked at. Unknown is taken for long: that is how it gets known.
        let mut until = Some(0);
        let mut pauses = |given: &Given, first: bool| {
            let pause = given.pause.map(|it| it.saturating_sub(if first { waited } else { 0 }));
            until = until.zip(pause).map(|(until, pause)| until + pause);
            until
        };
        for (at, line) in ahead.iter().enumerate() {
            pauses(self.follows(&path)?.0, at == 0);
            path.push(line);
        }
        let (mut first, mut odds) = (None, 1.0);
        for step in 0..steps {
            let (given, right) = self.follows(&path)?;
            odds *= right;
            if odds < 0.5 || !fit(&given.line) {
                return None;
            }
            let until = pauses(given, step == 0 && ahead.is_empty());
            let first = *first.get_or_insert(given.line.as_str());
            if self.wins(&given.line, until) {
                return Some(first);
            }
            path.push(&given.line);
        }
        None
    }

    /// Whether a line should come sooner for being run ahead, when its Enter comes in so many milliseconds.
    fn wins(&self, line: &str, until: Option<u64>) -> bool {
        let (plainly, ahead) = self.takes(line);
        let slower = self.slower();
        let Some(plainly) = plainly.or(ahead.map(|it| it / slower)) else {
            return true;
        };
        let ahead = ahead.unwrap_or(plainly * slower);
        // It takes no longer plainly than it did in a copy; if that says so, it has become quicker since.
        let plainly = plainly.min(ahead);
        let waits = until.map_or(0.0, |until| (ahead - until as f64).max(0.0));
        plainly - waits >= Self::WORTH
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

    /// How many times as long commands take in a copy here, by the last few that ran both ways.
    fn slower(&self) -> f64 {
        let mut seen: Vec<&str> = Vec::new();
        let mut all = Vec::new();
        for given in self.lines.iter().rev() {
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
}
