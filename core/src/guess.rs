//! What is likely to be asked next, and whether it is worth running ahead.
//!
//! The guess is what followed the last command, the last time it was given. A copy is not free: afterwards both machines
//! pay for the first write to each page they shared. So a guess that would save next to nothing is not made, nor one
//! that is wrong more often than right.

#[derive(Default)]
pub struct History {
    /// Each command, with how long it ran, in milliseconds, once that is known.
    lines: Vec<(String, Option<u64>)>,
}

impl History {
    const KEPT: usize = 2000;
    /// A command that ran shorter than this is not worth a copy.
    const WORTH: u64 = 300;
    /// How many of the last times count for how often a guess is right.
    const TIMES: usize = 4;

    /// A line was given.
    pub fn add(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.lines.len() == Self::KEPT {
            self.lines.remove(0);
        }
        self.lines.push((line.to_owned(), None));
    }

    /// The line given last ran so many milliseconds.
    pub fn took(&mut self, milliseconds: u64) {
        if let Some(last) = self.lines.last_mut() {
            last.1 = Some(milliseconds);
        }
    }

    /// What comes after the lines given, were those of `ahead` given too. Some, only if that or something at most
    /// `steps` steps from there is worth a copy, and all up to it is likelier right than wrong.
    #[must_use]
    pub fn next(&self, ahead: &[&str], steps: usize) -> Option<&str> {
        let mut path: Vec<&str> = self.lines.iter().rev().take(2).rev().map(|it| it.0.as_str()).collect();
        path.extend(ahead);
        let (mut first, mut odds) = (None, 1.0);
        for _ in 0..steps {
            let ((line, took), right) = self.follows(&path)?;
            odds *= right;
            if odds < 0.5 || !fit(line) {
                return None;
            }
            let first = *first.get_or_insert(line.as_str());
            if took.is_none_or(|took| took >= Self::WORTH) {
                return Some(first);
            }
            path.push(line);
        }
        None
    }

    /// What followed the end of `path` the last time, and how often it did. Two commands say more than one, if they
    /// were given in this order before.
    fn follows(&self, path: &[&str]) -> Option<(&(String, Option<u64>), f64)> {
        let last = path.last()?;
        let at = |at: usize| self.lines[at].0.as_str();
        let once: Vec<usize> = (1..self.lines.len()).rev().filter(|it| at(it - 1) == *last).collect();
        let twice: Vec<usize> = once
            .iter()
            .copied()
            .filter(|it| *it > 1 && path.len() > 1 && at(it - 2) == path[path.len() - 2])
            .collect();
        let mut times = if twice.is_empty() { once } else { twice };
        times.truncate(Self::TIMES);
        let next = &self.lines[*times.first()?];
        let right = times.iter().filter(|it| self.lines[**it].0 == next.0).count();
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
            history.add(line);
        }
        history.next(&[], 1).map(Into::into)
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
            history.add(line);
            history.took(took);
        }
        assert_eq!(history.next(&[], 3), None);
        for (line, took) in [("build", 4000), ("edit", 10)] {
            history.add(line);
            history.took(took);
        }
        assert_eq!(history.next(&[], 1), Some("build"));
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
            history.add(line);
            history.took(took);
        }
        assert_eq!(history.next(&[], 2), None, "the build is three steps away");
        assert_eq!(history.next(&[], 3), Some("status"));
        assert_eq!(history.next(&["status"], 2), Some("diff"));
        assert_eq!(history.next(&["status", "diff"], 1), Some("build"));
        assert_eq!(history.next(&["status", "diff", "other"], 1), None);
    }

    #[test]
    fn two_commands_say_more_than_one() {
        // `make` is followed by `test` after `edit`, and by `ship` after `tag`.
        let lines = ["edit", "make", "test", "tag", "make", "ship", "edit", "make"];
        assert_eq!(after(&lines).as_deref(), Some("test"));
    }
}
