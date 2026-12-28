//! The marks the shell puts in what it writes, found in a stream that may be cut anywhere.

/// A mark of the shell's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The prompt of this number is shown, and a line can be typed.
    Prompt(u64),
    /// The command given at the prompt of this number starts.
    Start(u64),
    /// The last command ended, with this status.
    End(i32),
    /// The answer to [`ASK`]: the prompt's number and the line as it stands.
    Line(u64, String),
    /// What the shell remembers of earlier sessions, oldest first: each command after a line's end and a tab.
    Past(String),
}

/// The keys that have the shell say the line being edited. The first does nothing but end a history search, in which
/// bash cannot run the second.
pub const ASK: &[u8] = b"\x1b[7773~\x1b[7771~";
/// The key that has the shell empty the line being edited.
pub const CLEAR: &[u8] = b"\x1b[7772~";

const OURS: [&[u8]; 3] = [b"\x1b]133;", b"\x1b]7771;", b"\x1b]7770;"];

/// The longest mark looked for; what is longer is not one of ours.
const LONGEST: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Bytes(Vec<u8>),
    Mark(Mark),
}

/// Finds marks. Other sequences pass through untouched, and so do the prompt's marks' bytes (terminals know them); only
/// what the shell says to Already alone is taken out.
#[derive(Default)]
pub struct Marks {
    held: Vec<u8>,
}

impl Marks {
    pub fn read(&mut self, bytes: &[u8]) -> Vec<Piece> {
        self.held.extend_from_slice(bytes);
        let held = std::mem::take(&mut self.held);
        let mut pieces = Vec::new();
        let mut plain = Vec::new();
        let mut at = 0;
        while at < held.len() {
            let rest = &held[at..];
            let Some(escape) = rest.iter().position(|b| *b == 0x1b) else {
                plain.extend_from_slice(rest);
                break;
            };
            plain.extend_from_slice(&rest[..escape]);
            at += escape;
            let rest = &held[at..];
            if !OURS.iter().any(|ours| rest.starts_with(ours)) {
                if OURS.iter().any(|ours| ours.starts_with(rest)) {
                    // It may yet become a mark.
                    self.held = rest.to_vec();
                    break;
                }
                plain.push(0x1b);
                at += 1;
                continue;
            }
            let end = rest[1..].iter().position(|b| matches!(b, 0x07 | 0x1b)).map(|at| at + 1);
            if let Some(end) = end.filter(|end| rest[*end] == 0x1b) {
                // Not one of ours, which end with a bell: another shell's, or cut short.
                plain.extend_from_slice(&rest[..end]);
                at += end;
                continue;
            }
            let Some(end) = end else {
                if rest.len() > LONGEST {
                    plain.push(0x1b);
                    at += 1;
                    continue;
                }
                self.held = rest.to_vec();
                break;
            };
            let mark = parse(&rest[2..end]);
            if !matches!(mark, Some(Mark::Line(..) | Mark::Past(_))) {
                plain.extend_from_slice(&rest[..=end]);
            }
            if let Some(mark) = mark {
                if !plain.is_empty() {
                    pieces.push(Piece::Bytes(std::mem::take(&mut plain)));
                }
                pieces.push(Piece::Mark(mark));
            }
            at += end + 1;
        }
        if !plain.is_empty() {
            pieces.push(Piece::Bytes(plain));
        }
        pieces
    }
}

fn parse(body: &[u8]) -> Option<Mark> {
    let body = std::str::from_utf8(body).ok()?;
    if let Some(said) = body.strip_prefix("7771;") {
        let (number, line) = said.split_once(';')?;
        return Some(Mark::Line(number.parse().ok()?, line.to_owned()));
    }
    if let Some(said) = body.strip_prefix("7770;") {
        return Some(Mark::Past(said.to_owned()));
    }
    let said = body.strip_prefix("133;")?;
    if let Some(status) = said.strip_prefix('D') {
        return Some(Mark::End(
            status.strip_prefix(';').and_then(|it| it.parse().ok()).unwrap_or(0),
        ));
    }
    let (kind, number) = said.split_once(';')?;
    let number = number.parse().ok()?;
    match kind {
        "B" => Some(Mark::Prompt(number)),
        "C" => Some(Mark::Start(number)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[u8] = b"hi\x1b[1mbold\x1b]0;title\x07\x1b]133;D;3\x07$ \x1b]133;B;4\x07ls\x1b]7771;4;ls ;x\x07\r\n\x1b]133;C;4\x07out";

    fn joined(pieces: Vec<Piece>) -> (Vec<u8>, Vec<Mark>) {
        let (mut bytes, mut marks) = (Vec::new(), Vec::new());
        for piece in pieces {
            match piece {
                Piece::Bytes(b) => bytes.extend(b),
                Piece::Mark(m) => marks.push(m),
            }
        }
        (bytes, marks)
    }

    #[test]
    fn marks_are_found_however_the_stream_is_cut() {
        let whole = joined(Marks::default().read(ALL));
        assert_eq!(
            whole.1,
            [
                Mark::End(3),
                Mark::Prompt(4),
                Mark::Line(4, "ls ;x".into()),
                Mark::Start(4)
            ]
        );
        for first in 0..ALL.len() {
            for second in first..ALL.len() {
                let mut marks = Marks::default();
                let mut pieces = marks.read(&ALL[..first]);
                pieces.extend(marks.read(&ALL[first..second]));
                pieces.extend(marks.read(&ALL[second..]));
                assert_eq!(joined(pieces), whole, "cut at {first} and {second}");
            }
        }
    }

    #[test]
    fn only_the_answer_is_taken_out() {
        let (bytes, _) = joined(Marks::default().read(ALL));
        let answer = b"\x1b]7771;4;ls ;x\x07";
        let at = ALL.windows(answer.len()).position(|w| w == answer).unwrap();
        let mut wanted = ALL.to_vec();
        wanted.drain(at..at + answer.len());
        assert_eq!(bytes, wanted);
    }

    #[test]
    fn a_mark_of_another_shell_holds_nothing_up() {
        // Some end theirs with an escape and a backslash.
        let said = b"\x1b]133;A\x1b\\$ \x1b]133;B;1\x07";
        let (bytes, marks) = joined(Marks::default().read(said));
        assert_eq!((bytes.as_slice(), marks), (said.as_slice(), vec![Mark::Prompt(1)]));
        let (bytes, _) = joined(Marks::default().read(b"\x1b]133;A\x1b\\nested$ "));
        assert_eq!(bytes, b"\x1b]133;A\x1b\\nested$ ");
    }

    #[test]
    fn an_escape_key_alone_is_not_swallowed_for_good() {
        let mut marks = Marks::default();
        assert!(marks.read(b"\x1b").is_empty());
        assert_eq!(marks.read(b"[A"), [Piece::Bytes(b"\x1b[A".to_vec())]);
    }
}
