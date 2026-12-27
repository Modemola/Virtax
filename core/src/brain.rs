//! The decisions. [`Brain`] is told what happens and answers with what to do; it never waits and never does I/O.

use std::collections::VecDeque;

use crate::guess::History;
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
    /// Take a baseline of the original, then copy it.
    Fork(CopyId),
    /// Give these bytes to the copy.
    TypeInCopy(CopyId, Vec<u8>),
    /// Throw the copy away.
    Discard(CopyId, Why),
    /// The copy has done its command: use the time until Enter to make what comes after it fast.
    Warm(CopyId),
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
const QUIET_MOST: u64 = 10_000;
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
    guess: Option<Guess>,
    copies: CopyId,
    enters: u64,
    quiet: u64,
    /// The time, in milliseconds.
    now: u64,
    /// When the command that runs in the original began.
    ran: Option<u64>,
    do_: Vec<Action>,
}

impl Brain {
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
            Event::CopyFailed(id) => {
                if self.is_guess(id) {
                    self.discard(Why::Failed);
                }
            }
            Event::Changed(id) => {
                if self.is_guess(id) {
                    self.discard(Why::Changed);
                    self.quiet = (self.quiet * 2).clamp(QUIET_LEAST, QUIET_MOST);
                    self.do_.push(Action::After(self.quiet, Timer::Quiet(self.prompt)));
                }
            }
            Event::Held(id, same) => self.held(id, same),
            Event::CopyKept(id, kept) => self.copy_kept(id, kept),
            Event::Resized => self.discard(Why::Resized),
            Event::Timer(Timer::Enter(number)) => {
                if self.enter.as_ref().is_some_and(|enter| enter.number == number) {
                    self.pass(Why::NoAnswer);
                }
            }
            Event::Timer(Timer::Quiet(prompt)) => {
                if prompt == self.prompt {
                    self.fork();
                }
            }
        }
        std::mem::take(&mut self.do_)
    }

    fn is_guess(&self, id: CopyId) -> bool {
        self.guess.as_ref().is_some_and(|guess| guess.id == id)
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
                    self.quiet = 0;
                    if let Some(ran) = self.ran.take() {
                        self.history.took(self.now.saturating_sub(ran));
                    }
                    self.discard(Why::OtherCommand);
                    self.fork();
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
        match &self.guess {
            None => self.pass(Why::OtherCommand),
            Some(guess) if guess.prompt != prompt || guess.line != line => self.pass(Why::OtherCommand),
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
        if !self.is_guess(id) || !same {
            self.pass(Why::Changed);
        } else if let Some(enter) = &mut self.enter {
            enter.same = true;
            self.do_.push(Action::AskCopy(id));
        }
    }

    fn copy_kept(&mut self, id: CopyId, kept: bool) {
        if !self.is_guess(id) || !self.enter.as_ref().is_some_and(|enter| enter.same) {
            return;
        }
        if !kept {
            self.pass(Why::Outside);
            return;
        }
        let (Some(guess), Some(enter)) = (self.guess.take(), self.enter.take()) else {
            return;
        };
        self.do_.push(Action::Adopt(id));
        self.history.add(&guess.line);
        match guess.ended {
            Some(ended) => {
                self.history.took(ended.saturating_sub(guess.began));
                self.ran = None;
            }
            None => self.ran = Some(guess.began),
        }
        self.fresh = false;
        self.marks = guess.marks;
        self.shown(guess.pieces);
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
        self.discard(why);
        if let Some((_, line)) = &enter.line {
            self.history.add(line);
            self.ran = Some(self.now);
        }
        // Until a new prompt, an Enter is not asked about: it may go on an unfinished line.
        self.fresh = false;
        self.do_.push(Action::Type(b"\r".to_vec()));
        self.shown(enter.unshown);
        self.typed(&enter.queued);
    }

    fn discard(&mut self, why: Why) {
        if let Some(guess) = self.guess.take() {
            self.do_.push(Action::Discard(guess.id, why));
        }
    }

    fn fork(&mut self) {
        if !self.fresh || self.guess.is_some() || self.enter.is_some() {
            return;
        }
        let Some(line) = self.history.next() else {
            return;
        };
        self.copies += 1;
        self.guess = Some(Guess {
            id: self.copies,
            prompt: self.prompt,
            line: line.to_owned(),
            stage: Stage::Making,
            marks: Marks::default(),
            pieces: Vec::new(),
            bytes: 0,
            began: 0,
            ended: None,
        });
        self.do_.push(Action::Fork(self.copies));
    }

    fn copy_ready(&mut self, id: CopyId) {
        let Some(guess) = self.guess.as_mut().filter(|guess| guess.id == id) else {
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
        let Some(guess) = self.guess.as_mut().filter(|guess| guess.id == id) else {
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
                        self.do_.push(Action::Warm(id));
                    }
                    guess.pieces.push(piece);
                }
                _ => {}
            }
        }
        if failed {
            self.discard(Why::Failed);
        } else if guess.bytes > KEPT_MOST {
            self.discard(Why::TooMuch);
        }
    }
}

#[cfg(test)]
mod tests;
