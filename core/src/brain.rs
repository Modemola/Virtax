//! The decisions. [`Brain`] is told what happens and answers with what to do; it never waits and never does I/O.
//!
//! Guesses form a chain. The first is run in a copy of the machine the person is in; the next in a copy of that copy,
//! taken when its command had ended; and so on. A right Enter moves the person one link along, and the rest of the chain
//! stands: its first link is a copy of the machine they are in now. Whatever makes a link useless makes all after it so.

use std::collections::VecDeque;

use crate::guess::{History, Ran};
use crate::marks::{ASK, CLEAR, Mark, Marks, Piece};

/// Which copy, counted from 1 over a session.
pub type CopyId = u64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The person typed.
    Typed(Vec<u8>),
    /// The original wrote.
    Shown(Vec<u8>),
    /// The copy runs, its terminal joined.
    CopyReady(CopyId),
    /// The copy wrote.
    CopyShown(CopyId, Vec<u8>),
    /// The copy could not be made, or is lost.
    CopyFailed(CopyId),
    /// The original did something of its own since this copy's baseline.
    Changed(CopyId),
    /// The answer to [`Action::Hold`]: whether the original, now held still, is as it was at the copy's baseline.
    Held(CopyId, bool),
    /// The answer to [`Action::AskCopy`]: whether the copy kept to itself.
    CopyKept(CopyId, bool),
    /// The terminal's size changed.
    Resized,
    /// A timer of [`Action::After`] is over.
    Timer(Timer),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    /// An Enter, by its number, has waited long enough for answers.
    Enter(u64),
    /// The original may be quiet again at this prompt.
    Quiet(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Give these bytes to the original.
    Type(Vec<u8>),
    /// Show these bytes to the person.
    Show(Vec<u8>),
    /// Take a baseline of a machine, then copy it: the original, called 0 or by the copy it was, or another copy.
    Fork { copy: CopyId, of: CopyId },
    /// Give these bytes to the copy.
    TypeInCopy(CopyId, Vec<u8>),
    /// Throw the copy away.
    Discard(CopyId, Why),
    /// Freeze the original and compare it with the copy's baseline.
    Hold(CopyId),
    /// Let the original go on.
    Release,
    /// Ask whether the copy tried to reach the outside.
    AskCopy(CopyId),
    /// The copy is the original from now on, and the one before ends.
    Adopt(CopyId),
    /// Say [`Event::Timer`] after so many milliseconds.
    After(u64, Timer),
}

/// Why a copy was not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Another command was given.
    OtherCommand,
    /// Enter came before the copy had started the command.
    TooLate,
    /// The original changed.
    Changed,
    /// The copy tried to reach the outside.
    Outside,
    /// An answer did not come in time.
    NoAnswer,
    /// The terminal has another size.
    Resized,
    /// It wrote more than is kept.
    TooMuch,
    /// It could not be made, or did not take the command.
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Making,
    /// The line is typed in the copy, which is asked to say it.
    Checking,
    Running,
}

struct Guess {
    id: CopyId,
    prompt: u64,
    line: String,
    stage: Stage,
    marks: Marks,
    /// What the copy wrote after its answer: what the person sees after a switch.
    pieces: Vec<Piece>,
    bytes: usize,
    /// When the command began in the copy, and when it ended.
    began: u64,
    ended: Option<u64>,
    /// The prompt it rests at once its command has ended: it can be copied there.
    rests: Option<u64>,
}

/// An Enter that waits for its answers.
struct Enter {
    number: u64,
    line: Option<(u64, String)>,
    /// Typed after it.
    queued: Vec<u8>,
    /// Written by the original after its answer.
    unshown: Vec<Piece>,
    /// The original is asked to hold still, or does.
    held: bool,
    /// It held still unchanged, and the copy is asked. Only then does the copy's answer count.
    same: bool,
}

const ENTER_WAITS: u64 = 1_000;
const QUIET_LEAST: u64 = 300;
const QUIET_MOST: u64 = 60_000;
/// From here on the machine is taken for one that does not rest, and is not copied at once at a new prompt either: a copy
/// that is thrown away still slows down what the person does next.
const RESTLESS: u64 = 1_200;
const KEPT_MOST: usize = 8 << 20;
const PASTE: &[u8] = b"\x1b[200~";
const PASTED: &[u8] = b"\x1b[201~";

#[derive(Default)]
pub struct Brain {
    marks: Marks,
    history: History,
    /// The last prompt seen, and whether its line is still being typed.
    prompt: u64,
    fresh: bool,
    pasting: bool,
    last_typed: VecDeque<u8>,
    enter: Option<Enter>,
    /// Which copy the original is; 0 before the first switch.
    original: CopyId,
    chain: VecDeque<Guess>,
    /// The most links the chain may have.
    steps: usize,
    copies: CopyId,
    enters: u64,
    quiet: u64,
    /// The time, in milliseconds.
    now: u64,
    /// When the command that runs now began, and whether that was in a copy.
    ran: Option<(u64, bool)>,
    /// When the prompt came, and the Enter that is waiting or was last given.
    asked: u64,
    given: u64,
    /// The original was copied since its last command: it is slower for a while.
    slowed: bool,
    do_: Vec<Action>,
}

impl Brain {
    /// Guesses at most so many commands ahead, and at least one.
    #[must_use]
    pub fn guessing(steps: usize) -> Self {
        Self {
            steps,
            ..Self::default()
        }
    }

    /// What time it is, in milliseconds since any moment. To be said before [`Brain::on`].
    pub fn at(&mut self, now: u64) {
        self.now = now;
    }

    #[must_use]
    pub fn on(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::Typed(bytes) => self.typed(&bytes),
            Event::Shown(bytes) => {
                let pieces = self.marks.read(&bytes);
                self.shown(pieces);
            }
            Event::CopyReady(id) => self.copy_ready(id),
            Event::CopyShown(id, bytes) => self.copy_shown(id, &bytes),
            Event::CopyFailed(id) => self.discard(id, Why::Failed),
            Event::Changed(id) => {
                if self.link(id).is_some() {
                    self.discard(id, Why::Changed);
                    self.quiet = (self.quiet * 2).clamp(QUIET_LEAST, QUIET_MOST);
                    self.do_.push(Action::After(self.quiet, Timer::Quiet(self.prompt)));
                }
            }
            Event::Held(id, same) => self.held(id, same),
            Event::CopyKept(id, kept) => self.copy_kept(id, kept),
            Event::Resized => self.discard_all(Why::Resized),
            Event::Timer(Timer::Enter(number)) => {
                if self.enter.as_ref().is_some_and(|enter| enter.number == number) {
                    self.pass(Why::NoAnswer);
                }
            }
            Event::Timer(Timer::Quiet(prompt)) => {
                if prompt == self.prompt {
                    self.extend();
                }
            }
        }
        std::mem::take(&mut self.do_)
    }

    /// Where in the chain a copy is.
    fn link(&self, id: CopyId) -> Option<usize> {
        self.chain.iter().position(|guess| guess.id == id)
    }

    /// Whether it is the copy the next Enter may switch to.
    fn is_first(&self, id: CopyId) -> bool {
        self.link(id) == Some(0)
    }

    fn typed(&mut self, bytes: &[u8]) {
        if let Some(enter) = &mut self.enter {
            enter.queued.extend_from_slice(bytes);
            return;
        }
        for (at, byte) in bytes.iter().enumerate() {
            if *byte == b'\r' && self.fresh && !self.pasting {
                let mut out = bytes[..at].to_vec();
                out.extend_from_slice(ASK);
                self.do_.push(Action::Type(out));
                self.enters += 1;
                self.given = self.now;
                self.enter = Some(Enter {
                    number: self.enters,
                    line: None,
                    queued: bytes[at + 1..].to_vec(),
                    unshown: Vec::new(),
                    held: false,
                    same: false,
                });
                self.do_.push(Action::After(ENTER_WAITS, Timer::Enter(self.enters)));
                return;
            }
            if self.last_typed.len() == PASTE.len() {
                self.last_typed.pop_front();
            }
            self.last_typed.push_back(*byte);
            if self.last_typed.iter().eq(PASTE) {
                self.pasting = true;
            } else if self.last_typed.iter().eq(PASTED) {
                self.pasting = false;
            }
        }
        if !bytes.is_empty() {
            self.do_.push(Action::Type(bytes.to_vec()));
        }
    }

    fn shown(&mut self, pieces: Vec<Piece>) {
        let mut pieces = pieces.into_iter();
        while let Some(piece) = pieces.next() {
            if let Some(enter) = self.enter.as_mut().filter(|enter| enter.line.is_some()) {
                enter.unshown.push(piece);
                enter.unshown.extend(pieces);
                return;
            }
            match piece {
                Piece::Bytes(bytes) => self.do_.push(Action::Show(bytes)),
                Piece::Mark(Mark::Prompt(prompt)) if prompt != self.prompt => {
                    self.prompt = prompt;
                    self.fresh = true;
                    self.asked = self.now;
                    if let Some((began, ahead)) = self.ran.take() {
                        let took = self.now.saturating_sub(began);
                        self.history.ran(match (ahead, self.slowed) {
                            (true, _) => Ran::Ahead(took),
                            (false, true) => Ran::Slowed(took),
                            (false, false) => Ran::Plainly(took),
                        });
                        self.slowed = false;
                    }
                    if self.chain.front().is_some_and(|guess| guess.prompt != prompt) {
                        self.discard_all(Why::OtherCommand);
                    }
                    if self.quiet < RESTLESS || !self.chain.is_empty() {
                        self.extend();
                    } else {
                        self.do_.push(Action::After(self.quiet, Timer::Quiet(prompt)));
                    }
                }
                Piece::Mark(Mark::Start(_)) => self.fresh = false,
                Piece::Mark(Mark::Line(prompt, line)) => self.line(prompt, line),
                Piece::Mark(_) => {}
            }
        }
    }

    /// The original said its line.
    fn line(&mut self, prompt: u64, line: String) {
        let Some(enter) = &mut self.enter else {
            return;
        };
        enter.line = Some((prompt, line.clone()));
        match self.chain.front() {
            None => self.pass(Why::OtherCommand),
            Some(guess) if guess.prompt != prompt || guess.line != line => {
                // A copy that ran lasted until an Enter: the machine rests.
                if guess.stage == Stage::Running {
                    self.quiet = 0;
                }
                self.pass(Why::OtherCommand);
            }
            Some(guess) if guess.stage != Stage::Running => self.pass(Why::TooLate),
            Some(guess) => {
                enter.held = true;
                self.do_.push(Action::Hold(guess.id));
            }
        }
    }

    fn held(&mut self, id: CopyId, same: bool) {
        if !self.enter.as_ref().is_some_and(|enter| enter.held) {
            return;
        }
        if !self.is_first(id) || !same {
            self.pass(Why::Changed);
        } else if let Some(enter) = &mut self.enter {
            enter.same = true;
            self.do_.push(Action::AskCopy(id));
        }
    }

    fn copy_kept(&mut self, id: CopyId, kept: bool) {
        if !self.is_first(id) || !self.enter.as_ref().is_some_and(|enter| enter.same) {
            return;
        }
        if !kept {
            self.pass(Why::Outside);
            return;
        }
        let (Some(guess), Some(enter)) = (self.chain.pop_front(), self.enter.take()) else {
            return;
        };
        self.do_.push(Action::Adopt(id));
        self.original = id;
        self.quiet = 0;
        self.history
            .add(&guess.line, Some(self.given.saturating_sub(self.asked)));
        match guess.ended {
            Some(ended) => {
                self.history.ran(Ran::Ahead(ended.saturating_sub(guess.began)));
                self.ran = None;
            }
            None => self.ran = Some((guess.began, true)),
        }
        self.fresh = false;
        self.marks = guess.marks;
        self.shown(guess.pieces);
        self.extend();
        self.typed(&enter.queued);
    }

    /// The command runs in the original, as if there were no Already.
    fn pass(&mut self, why: Why) {
        let Some(enter) = self.enter.take() else {
            return;
        };
        if enter.held {
            self.do_.push(Action::Release);
        }
        self.discard_all(why);
        if let Some((_, line)) = &enter.line {
            self.history.add(line, Some(self.given.saturating_sub(self.asked)));
            self.ran = Some((self.now, false));
        }
        // Until a new prompt, an Enter is not asked about: it may go on an unfinished line.
        self.fresh = false;
        self.do_.push(Action::Type(b"\r".to_vec()));
        self.shown(enter.unshown);
        self.typed(&enter.queued);
    }

    /// Throws a copy away, and all that were made of it.
    fn discard(&mut self, id: CopyId, why: Why) {
        if let Some(at) = self.link(id) {
            for guess in self.chain.drain(at..).rev() {
                self.do_.push(Action::Discard(guess.id, why));
            }
        }
    }

    fn discard_all(&mut self, why: Why) {
        if let Some(first) = self.chain.front() {
            self.discard(first.id, why);
        }
    }

    /// Makes the chain a link longer, if its end is at rest and what comes next is worth it.
    fn extend(&mut self) {
        let steps = self.steps.max(1);
        if self.enter.is_some() || self.chain.len() >= steps {
            return;
        }
        let (of, prompt) = match self.chain.back() {
            None if self.fresh => (self.original, self.prompt),
            Some(Guess {
                id,
                rests: Some(prompt),
                ..
            }) => (*id, *prompt),
            _ => return,
        };
        let ahead: Vec<&str> = self.chain.iter().map(|guess| guess.line.as_str()).collect();
        let Some(line) = self
            .history
            .next(&ahead, steps - ahead.len(), self.now.saturating_sub(self.asked))
        else {
            return;
        };
        let line = line.to_owned();
        self.slowed |= of == self.original;
        self.copies += 1;
        self.chain.push_back(Guess {
            id: self.copies,
            prompt,
            line,
            stage: Stage::Making,
            marks: Marks::default(),
            pieces: Vec::new(),
            bytes: 0,
            began: 0,
            ended: None,
            rests: None,
        });
        self.do_.push(Action::Fork { copy: self.copies, of });
    }

    fn copy_ready(&mut self, id: CopyId) {
        let Some(guess) = self.chain.iter_mut().find(|guess| guess.id == id) else {
            return;
        };
        if guess.stage == Stage::Making {
            guess.stage = Stage::Checking;
            // The person may have typed a little before the copy was made.
            let typed = [CLEAR, guess.line.as_bytes(), ASK].concat();
            self.do_.push(Action::TypeInCopy(id, typed));
        }
    }

    fn copy_shown(&mut self, id: CopyId, bytes: &[u8]) {
        let Some(guess) = self.chain.iter_mut().find(|guess| guess.id == id) else {
            return;
        };
        let mut failed = false;
        for piece in guess.marks.read(bytes) {
            match (guess.stage, piece) {
                (Stage::Checking, Piece::Mark(Mark::Line(prompt, line))) => {
                    if prompt == guess.prompt && line == guess.line {
                        guess.stage = Stage::Running;
                        guess.began = self.now;
                        self.do_.push(Action::TypeInCopy(id, b"\r".to_vec()));
                    } else {
                        failed = true;
                    }
                }
                (Stage::Running, piece) => {
                    if let Piece::Bytes(bytes) = &piece {
                        guess.bytes += bytes.len();
                    }
                    if piece == Piece::Mark(Mark::End) && guess.ended.is_none() {
                        guess.ended = Some(self.now);
                    }
                    if let Piece::Mark(Mark::Prompt(prompt)) = piece
                        && guess.ended.is_some()
                        && prompt != guess.prompt
                    {
                        guess.rests = Some(prompt);
                    }
                    guess.pieces.push(piece);
                }
                _ => {}
            }
        }
        let (much, rests) = (guess.bytes > KEPT_MOST, guess.rests.is_some());
        if failed {
            self.discard(id, Why::Failed);
        } else if much {
            self.discard(id, Why::TooMuch);
        } else if rests {
            self.extend();
        }
    }
}

#[cfg(test)]
mod tests;
