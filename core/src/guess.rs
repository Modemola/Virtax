//! What is likely to be asked next: what followed the last command, the last time it was given.

#[derive(Default)]
pub struct History {
    lines: Vec<String>,
}

impl History {
    const KEPT: usize = 2000;

    pub fn add(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.lines.len() == Self::KEPT {
            self.lines.remove(0);
        }
        self.lines.push(line.to_owned());
    }

    pub fn next(&self) -> Option<&str> {
        let last = self.lines.last()?;
        let before = &self.lines[..self.lines.len() - 1];
        let at = before.iter().rposition(|line| line == last)?;
        let next = self.lines[at + 1].as_str();
        fit(next).then_some(next)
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
}
