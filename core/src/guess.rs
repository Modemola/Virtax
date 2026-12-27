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

    #[must_use]
    pub fn next(&self) -> Option<&str> {
        let ((last, _), before) = self.lines.split_last()?;
        let followers: Vec<&(String, Option<u64>)> = (0..before.len())
            .rev()
            .filter(|at| before[*at].0 == *last)
            .map(|at| &self.lines[at + 1])
            .take(Self::TIMES)
            .collect();
        let (next, took) = followers.first()?;
        let right = followers.iter().filter(|(line, _)| line == next).count();
        let worth = took.is_none_or(|took| took >= Self::WORTH);
        (right * 2 >= followers.len() && worth && fit(next)).then_some(next.as_str())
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
        history.next().map(Into::into)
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
        assert_eq!(history.next(), None);
        for (line, took) in [("build", 4000), ("edit", 10)] {
            history.add(line);
            history.took(took);
        }
        assert_eq!(history.next(), Some("build"));
    }

    #[test]
    fn a_guess_wrong_more_often_than_right_is_not_made() {
        assert_eq!(after(&["edit", "a", "edit", "b", "edit", "c", "edit"]), None);
        assert_eq!(
            after(&["edit", "a", "edit", "b", "edit", "c", "edit", "c", "edit"]).as_deref(),
            Some("c")
        );
    }
}
