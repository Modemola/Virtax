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
    /// The answer to [`Action::Condemn`]: whether the original held still until now, and does for good.
    Condemned(CopyId, bool),
    /// The answer to [`Action::AskCopy`]: whether the copy kept to itself.
    CopyKept(CopyId, bool),
    /// The answer to [`Action::Count`]: how many pages the original was given so far, of how many.
    Counted(u64, u64),
    /// What the first write to a page costs in a copy, in nanoseconds.
    PageCosts(u64),
    /// What a machine is before a command is known: see [`Action::Prepare`].
    Looked(CopyId),
    /// The answer to [`Action::Seen`], for [`Files::read`](crate::asking::Files::read).
    Files(CopyId, String),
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
    /// All that was written before the session was taken up again has been shown: see [`Brain::replay`].
    Replayed,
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
    /// Have the original, held still, never go on, unless [`Action::Release`] comes.
    Condemn(CopyId),
    /// Let the original go on.
    Release,
    /// Ask whether the copy tried to reach the outside.
    AskCopy(CopyId),
    /// The copy is the original from now on, and the one before ends.
    Adopt(CopyId),
    /// Ask how many pages of memory the original was given so far.
    Count,
    /// Write a command down in a machine, for its shell to run, and look at its files as they are before.
    Prepare(CopyId, String),
    /// Ask what became of the files and processes since.
    Seen(CopyId),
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
    /// How the command ended, and that it kept to itself until then.
    status: i32,
    kept: bool,
    /// The last line it wrote, to be shown before Enter.
    last: String,
    /// How often it was asked whether it kept to itself, and has not answered.
    asks: u32,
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
    /// The copy may be used, and the original is asked never to go on. It is let go by itself after a while, in case this
    /// program is gone: had this program only been slow, what the original did since would be lost.
    condemned: bool,
    /// It was given more time than [`ENTER_WAITS`].
    longer: bool,
}

const ENTER_WAITS: u64 = 1_000;
/// The most an Enter waits, when the guess is the command given and took that long: less than the original is held still
/// before it goes on by itself.
const ENTER_WAITS_MOST: u64 = 4_000;
const QUIET_LEAST: u64 = 300;
const QUIET_MOST: u64 = 60_000;
/// From here on the machine is taken for one that does not rest, and is not copied at once at a new prompt either: a copy
/// that is thrown away still slows down what the person does next.
const RESTLESS: u64 = 1_200;
const KEPT_MOST: usize = 8 << 20;
const ECHO_MOST: usize = 4096;
/// Escape, and Ctrl-V, -Q, -X and -]: with the key after them they are one, so nothing may come in between.
const HALF_A_KEY: &[u8] = b"\x1b\x16\x11\x18\x1d";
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
    /// How many pages the original had been given at the last prompt, and that a command was given since.
    pages: Option<u64>,
    history_grew: bool,
    silent: bool,
    replay: bool,
    learned: bool,
    /// What was typed at this prompt, and what the shell showed since it. While both are the same the cursor stands
    /// behind them, at the end of the line, and a guess can be shown there.
    typed: Vec<u8>,
    echo: Vec<u8>,
    /// The guess as it is shown now.
    hint: Option<String>,
    do_: Vec<Action>,
}

impl Brain {
    /// Guesses at most so many commands ahead, and at least one; shows what it guessed, unless silent.
    #[must_use]
    pub fn guessing(steps: usize, history: History, silent: bool) -> Self {
        Self {
            steps,
            history,
            silent,
            ..Self::default()
        }
    }

    /// What the original writes until [`Timer::Replayed`] is a session's earlier screen, shown once more: nothing is
    /// learned from it, and nothing guessed.
    pub fn replay(&mut self) {
        self.replay = true;
    }

    /// What is known of the commands given, if there is more of it than at the last call.
    pub fn learned(&mut self) -> Option<String> {
        std::mem::take(&mut self.learned).then(|| self.history.write())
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
            Event::Condemned(id, still) => self.condemned(id, still),
            Event::CopyKept(id, kept) => self.copy_kept(id, kept),
            Event::Counted(given, all) => {
                if let Some(before) = self.pages.replace(given)
                    && self.history_grew
                {
                    self.history.pages(given.saturating_sub(before), all);
                }
                self.history_grew = false;
            }
            Event::PageCosts(nanoseconds) => self.history.page_costs(nanoseconds),
            // For an agent's requests alone.
            Event::Looked(_) | Event::Files(..) => {}
            Event::Resized => self.discard_all(Why::Resized),
            Event::Timer(Timer::Enter(number)) => {
                if self.enter.as_ref().is_some_and(|enter| enter.number == number) {
                    match self.worth_waiting() {
                        Some(more) => self.do_.push(Action::After(more, Timer::Enter(number))),
                        None => self.pass(Why::NoAnswer),
                    }
                }
            }
            Event::Timer(Timer::Replayed) => {
                self.replay = false;
                self.asked = self.now;
                self.extend();
            }
            Event::Timer(Timer::Quiet(prompt)) => {
                if prompt == self.prompt {
                    self.extend();
                }
            }
        }
        let hint = self.hint();
        if hint != self.hint {
            self.wipe();
            if let Some(hint) = hint {
                // From the cursor to the edge at most, dim, and the cursor back where it was.
                let shown = format!("\x1b7\x1b[?7l\x1b[2m{hint}\x1b[0m\x1b[?7h\x1b8");
                self.do_.push(Action::Show(shown.into_bytes()));
                self.hint = Some(hint);
            }
        }
        std::mem::take(&mut self.do_)
    }

    /// Takes the guess off the screen: it is all there is behind the cursor.
    fn wipe(&mut self) {
        if self.hint.take().is_some() {
            self.do_.push(Action::Show(b"\x1b[K".to_vec()));
        }
    }

    fn show(&mut self, bytes: Vec<u8>) {
        self.wipe();
        // Once it is much longer than what was typed it will never be the same, however long this prompt is left alone.
        if self.fresh && self.enter.is_none() && self.echo.len() <= self.typed.len() + ECHO_MOST {
            self.echo.extend(&bytes);
        }
        self.do_.push(Action::Show(bytes));
    }

    /// What is still to be typed of the guess, when it runs and what was typed so far is its beginning.
    fn rest(&self) -> Option<&str> {
        let guess = self.chain.front()?;
        let there = self.fresh && self.enter.is_none() && guess.prompt == self.prompt && self.typed == self.echo;
        let rest = guess.line.as_bytes().strip_prefix(self.typed.as_slice())?;
        (there && guess.stage == Stage::Running).then(|| std::str::from_utf8(rest).ok())?
    }

    /// The guess as it is to be shown behind the cursor: the rest of the line and how it went.
    fn hint(&self) -> Option<String> {
        if self.silent {
            return None;
        }
        let (rest, guess) = (self.rest()?, self.chain.front()?);
        let Some(ended) = guess.ended.filter(|_| guess.kept) else {
            return Some(format!("{rest}  \u{2026}"));
        };
        let how = match guess.status {
            0 => "\u{2713}".to_owned(),
            status => format!("\u{2717} {status}"),
        };
        let took = ended.saturating_sub(guess.began) as f64 / 1000.0;
        Some(format!("{rest}  {how} {took:.1} s  {}", guess.last))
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
        // The right arrow has nowhere to go at the end of a line: it takes what is shown there.
        if self.hint.is_some()
            && [b"\x1b[C", b"\x1bOC"].iter().any(|key| *key == bytes)
            && let Some(rest) = self.rest().map(str::to_owned)
        {
            return self.typed(rest.as_bytes());
        }
        for (at, byte) in bytes.iter().enumerate() {
            let half = self.last_typed.back().is_some_and(|before| HALF_A_KEY.contains(before));
            if *byte == b'\r' && self.fresh && !self.pasting && !half {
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
                    condemned: false,
                    longer: false,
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
            if self.fresh {
                self.typed.extend(bytes);
            }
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
                Piece::Bytes(bytes) => self.show(bytes),
                Piece::Mark(Mark::Past(said)) => self.history.past(&said),
                Piece::Mark(Mark::Prompt(prompt)) if prompt != self.prompt => {
                    self.prompt = prompt;
                    self.fresh = true;
                    self.learned = true;
                    self.typed.clear();
                    self.echo.clear();
                    self.asked = self.now;
                    if !self.replay {
                        self.do_.push(Action::Count);
                    }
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
        } else if let Some(enter) = &mut self.enter
            && !enter.same
        {
            enter.same = true;
            self.ask(id);
        }
    }

    fn copy_kept(&mut self, id: CopyId, kept: bool) {
        let Some(guess) = self.chain.iter_mut().find(|guess| guess.id == id) else {
            return;
        };
        guess.asks = guess.asks.saturating_sub(1);
        // It was asked when its command ended, and may have been again at an Enter: that answer is the one that counts.
        if guess.asks > 0 {
            return;
        }
        if !kept {
            let line = guess.line.clone();
            self.history.reaches(&line);
        }
        if kept {
            guess.kept = guess.ended.is_some();
        }
        if self.enter.is_none() {
            if kept {
                self.extend();
            } else {
                self.discard(id, Why::Outside);
            }
            return;
        }
        if !self.is_first(id) {
            if !kept {
                self.discard(id, Why::Outside);
            }
            return;
        }
        if !self.enter.as_ref().is_some_and(|enter| enter.same) {
            return;
        }
        if !kept {
            self.pass(Why::Outside);
            return;
        }
        if let Some(enter) = &mut self.enter
            && !enter.condemned
        {
            enter.condemned = true;
            self.do_.push(Action::Condemn(id));
        }
    }

    fn condemned(&mut self, id: CopyId, still: bool) {
        if !self.enter.as_ref().is_some_and(|enter| enter.condemned) {
            return;
        }
        if !self.is_first(id) || !still {
            self.pass(Why::Changed);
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
        self.history_grew = true;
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

    fn ask(&mut self, id: CopyId) {
        if let Some(guess) = self.chain.iter_mut().find(|guess| guess.id == id) {
            guess.asks += 1;
            self.do_.push(Action::AskCopy(id));
        }
    }

    /// How much longer to wait for a slow answer, once. The machine is slow while the next copy is made, and to run a
    /// command of seconds again would take longer: it is worth as long as the command took. Only when what was given is
    /// known to be the guess: any other command goes on at once.
    fn worth_waiting(&mut self) -> Option<u64> {
        let (enter, guess) = (self.enter.as_mut()?, self.chain.front()?);
        if !enter.held || std::mem::replace(&mut enter.longer, true) {
            return None;
        }
        let took = guess.ended.unwrap_or(self.now).saturating_sub(guess.began);
        took.min(ENTER_WAITS_MOST)
            .checked_sub(ENTER_WAITS)
            .filter(|more| *more > 0)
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
        // An empty line is no command: what is known is of the one before it.
        if let Some((_, line)) = enter.line.as_ref().filter(|(_, line)| !line.trim().is_empty()) {
            self.history.add(line, Some(self.given.saturating_sub(self.asked)));
            self.history_grew = true;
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
        if self.replay || self.enter.is_some() || self.chain.len() >= steps {
            return;
        }
        let (of, prompt) = match self.chain.back() {
            None if self.fresh => (self.original, self.prompt),
            Some(Guess {
                id,
                rests: Some(prompt),
                kept: true,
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
            status: 0,
            last: String::new(),
            kept: false,
            asks: 0,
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
        let (mut failed, was) = (false, guess.ended);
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
                    if let Piece::Mark(Mark::End(status)) = piece
                        && guess.ended.is_none()
                    {
                        (guess.ended, guess.status) = (Some(self.now), status);
                        guess.last = last_line(&guess.pieces);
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
        let (much, ended) = (guess.bytes > KEPT_MOST, was.is_none() && guess.ended.is_some());
        if failed {
            self.discard(id, Why::Failed);
        } else if much {
            self.discard(id, Why::TooMuch);
        } else {
            if ended {
                self.ask(id);
            }
            self.extend();
        }
    }
}

/// The last line a command wrote that is not empty, as plain text: nothing in it can move a cursor.
fn last_line(pieces: &[Piece]) -> String {
    let mut wrote = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Bytes(bytes) => wrote.extend_from_slice(bytes),
            // What came before was the line itself.
            Piece::Mark(Mark::Start(_)) => wrote.clear(),
            Piece::Mark(Mark::End(_)) => break,
            Piece::Mark(_) => {}
        }
    }
    let wrote = String::from_utf8_lossy(&wrote);
    wrote
        .rsplit(['\n', '\r'])
        .map(plain)
        .map(|line| line.trim().to_owned())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// Without control characters and the sequences they begin.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut all = text.chars();
    while let Some(it) = all.next() {
        match it {
            '\x1b' => match all.next() {
                Some('[') => {
                    all.by_ref().find(|it| ('@'..='~').contains(it));
                }
                // A title or a link: until its end, which is a bell or an escape and a backslash.
                Some(']') => {
                    let end = all.by_ref().find(|it| matches!(it, '\x07' | '\x1b'));
                    if end == Some('\x1b') {
                        all.next();
                    }
                }
                _ => {}
            },
            '\t' => out.push(' '),
            it if it.is_control()
                || matches!(it, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') => {}
            it => out.push(it),
        }
    }
    out
}

#[cfg(test)]
mod tests;
