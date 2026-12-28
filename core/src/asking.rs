//! The decisions when an agent asks: its command runs in a copy, the person sees what it did, and says yes or no. Like
//! [`Brain`](crate::brain::Brain), [`Asker`] never waits and never does I/O.
//!
//! A yes is to what was seen. So it moves the session into that very copy, or, where a copy could not tell what the
//! command does, it runs the command in the machine itself, and the person was told so before.

use std::collections::VecDeque;

use crate::brain::{Action, CopyId, Event, Timer, Why};
use crate::marks::{ASK, CLEAR, Mark, Marks, Piece};

/// What the shell is given: a function of its own that runs the command written down in the machine.
const LINE: &str = " __already_ask";
/// How long a shell or an agent may take to answer.
const ANSWERS: u64 = 5_000;
/// How long making a copy may take: well under a second is usual, but before some the machine is to rest alone first.
const MAKING: u64 = 90_000;
/// How often a command is tried anew because the machine changed. Then a yes runs it in the machine itself.
const TRIES: u32 = 3;
/// More of what a command wrote is not kept: the first and the last of it are.
const SAID_MOST: usize = 30_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub number: u64,
    pub command: String,
}

/// What a command did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Did {
    pub status: i32,
    pub said: String,
    pub took: u64,
    pub files: Files,
}

/// What became of the files and processes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub gone: u64,
    pub gone_bytes: u64,
    pub changed: u64,
    pub new: u64,
    /// Processes that still run, and that no longer do.
    pub started: u64,
    pub ended: u64,
    /// The largest of each kind: `-`, `~`, `+`, `>` and `<`, sizes before and after, and the name.
    pub some: Vec<(char, u64, u64, String)>,
}

impl Files {
    /// Reads what the machine's agent answers: `GONE BYTES CHANGED NEW STARTED ENDED`, then `KIND BEFORE AFTER NAME` for
    /// each, all parted by tabs.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split('\t');
        let mut counts = parts.next()?.split(' ').map(str::parse);
        let mut count = || counts.next()?.ok();
        let mut files = Self {
            gone: count()?,
            gone_bytes: count()?,
            changed: count()?,
            new: count()?,
            started: count()?,
            ended: count()?,
            some: Vec::new(),
        };
        for part in parts {
            let mut words = part.splitn(4, ' ');
            let kind = words.next()?.chars().next()?;
            let (before, after) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
            files.some.push((kind, before, after, words.next()?.to_owned()));
        }
        Some(files)
    }

    #[must_use]
    pub fn none(&self) -> bool {
        self.gone + self.changed + self.new + self.started + self.ended == 0
    }

    /// Whether these are the same files and processes. How large they are by now does not count: a log grows.
    fn same(&self, other: &Self) -> bool {
        let counts = |it: &Self| (it.gone, it.changed, it.new, it.started, it.ended);
        let names = |it: &Self| {
            let mut names: Vec<_> = it.some.iter().map(|it| (it.0, it.3.clone())).collect();
            names.sort();
            names
        };
        counts(self) == counts(other) && names(self) == names(other)
    }
}

/// Why a yes will run the command in the machine itself, and not take over the copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsure {
    /// It tried to reach the network, which a copy cannot.
    Outside,
    /// The machine never held still for long enough.
    Restless,
    /// It could not be tried, or the copy was lost while it ran.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    /// With the person's reason, which may be empty.
    No(String),
}

/// What the person is to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    /// The shell is busy; the command is tried once it is not.
    Busy,
    Trying,
    /// The machine changed since the copy was made; what was seen no longer holds.
    Again,
    /// What it left running did more since it was shown, which is shown next.
    Meanwhile,
    /// This is what it did. The person is asked now.
    Tried(Did, Option<Unsure>),
    /// They are not asked: it changed nothing and kept to itself.
    Harmless(Did),
    /// It runs in the machine itself, after a yes.
    Running,
    Over(Reply),
}

/// What the agent is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub number: u64,
    /// What it did: in the session after a yes, only in a copy after a no.
    pub did: Option<Did>,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was allowed and has run.
    Ran,
    Refused(String),
    /// The machine or its shell did not do as asked.
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// For the shell's prompt.
    Waiting,
    Making,
    /// The files are looked at before.
    Looking,
    /// The line is typed, and the shell asked to say it.
    Checking,
    Running,
    /// The files are looked at after, and the copy asked whether it kept to itself.
    Judging,
    /// The person is asked.
    Asked,
    /// They said yes, and something it started still runs in the copy: did that do more than was shown?
    Rechecking,
    /// They said yes: is the machine as it was, did the copy keep to itself until now, does the machine hold still for
    /// good.
    Holding,
    Keeping,
    Condemning,
}

struct Now {
    request: Request,
    stage: Stage,
    /// The copy; or the machine itself, once it runs there.
    world: CopyId,
    /// After a yes, in the machine itself.
    itself: bool,
    tries: u32,
    /// How often it had done more since it was shown.
    more: u32,
    marks: Marks,
    /// What was written since the command began.
    said: Vec<u8>,
    began: u64,
    ended: Option<i32>,
    files: Option<Files>,
    kept: Option<bool>,
    did: Did,
    unsure: Option<Unsure>,
    /// The person began to say no.
    refusing: bool,
}

pub struct Asker {
    /// Do not ask about what changed nothing.
    only_changes: bool,
    now: u64,
    original: CopyId,
    copies: CopyId,
    marks: Marks,
    /// The original's shell is at a prompt.
    rests: bool,
    current: Option<Now>,
    queue: VecDeque<Request>,
    timers: u64,
    do_: Vec<Action>,
    say: Vec<Say>,
}

impl Asker {
    #[must_use]
    pub fn new(only_changes: bool) -> Self {
        Self {
            only_changes,
            now: 0,
            original: 0,
            copies: 0,
            marks: Marks::default(),
            rests: false,
            current: None,
            queue: VecDeque::new(),
            timers: 0,
            do_: Vec::new(),
            say: Vec::new(),
        }
    }

    pub fn at(&mut self, now: u64) {
        self.now = now;
    }

    /// What is to be shown since this was asked last.
    pub fn say(&mut self) -> Vec<Say> {
        std::mem::take(&mut self.say)
    }

    /// The request the person is asked about, when they are.
    #[must_use]
    pub fn asked(&self) -> Option<u64> {
        let now = self.current.as_ref()?;
        (now.stage == Stage::Asked).then_some(now.request.number)
    }

    #[must_use]
    pub fn current(&self) -> Option<&Request> {
        self.current.as_ref().map(|now| &now.request)
    }

    #[must_use]
    pub fn ask(&mut self, request: Request) -> Vec<Action> {
        self.queue.push_back(request);
        self.next();
        std::mem::take(&mut self.do_)
    }

    /// The agent no longer wants it. What a yes was said to is not taken back.
    #[must_use]
    pub fn forget(&mut self, number: u64) -> Vec<Action> {
        self.queue.retain(|it| it.number != number);
        let undecided =
            |now: &Now| !now.itself && !matches!(now.stage, Stage::Holding | Stage::Keeping | Stage::Condemning);
        if self
            .current
            .as_ref()
            .is_some_and(|now| now.request.number == number && undecided(now))
        {
            self.over(Outcome::Refused(String::new()));
        }
        std::mem::take(&mut self.do_)
    }

    /// The person says no, and is still typing why. Nothing that happens in the machine brings the question back.
    pub fn refusing(&mut self) {
        if let Some(now) = &mut self.current
            && now.stage == Stage::Asked
        {
            now.refusing = true;
        }
    }

    /// The person's answer. A yes counts only once they were asked; a no at any time before a yes, and also ends their
    /// interest in a command that takes too long to be tried.
    #[must_use]
    pub fn answer(&mut self, answer: Answer) -> Vec<Action> {
        let Some(now) = &mut self.current else {
            return Vec::new();
        };
        let asked = now.stage == Stage::Asked;
        match answer {
            Answer::Yes if now.refusing => {}
            Answer::Yes if asked && now.unsure.is_none() && now.did.files.started > 0 => {
                let world = now.world;
                self.stage(Stage::Rechecking);
                self.do_.push(Action::Seen(world));
            }
            Answer::Yes if asked && now.unsure.is_none() => self.hold(),
            Answer::Yes if asked => self.itself(),
            Answer::No(why)
                if !now.itself && !matches!(now.stage, Stage::Holding | Stage::Keeping | Stage::Condemning) =>
            {
                self.over(Outcome::Refused(why));
            }
            _ => {}
        }
        std::mem::take(&mut self.do_)
    }

    #[must_use]
    pub fn on(&mut self, event: Event) -> Vec<Action> {
        let about = |now: &Option<Now>, id: CopyId, stage: Stage| {
            now.as_ref().is_some_and(|now| now.world == id && now.stage == stage)
        };
        match event {
            Event::Shown(bytes) => {
                for piece in self.marks.read(&bytes) {
                    match &piece {
                        Piece::Mark(Mark::Prompt(_)) => self.rests = true,
                        Piece::Mark(Mark::Start(_)) => self.rests = false,
                        _ => {}
                    }
                    if self.current.as_ref().is_some_and(|now| now.itself) {
                        self.piece(piece);
                    }
                }
                self.next();
            }
            Event::CopyShown(id, bytes) => {
                if self.current.as_ref().is_some_and(|now| now.world == id && !now.itself) {
                    let pieces = self
                        .current
                        .as_mut()
                        .map(|now| now.marks.read(&bytes))
                        .unwrap_or_default();
                    for piece in pieces {
                        self.piece(piece);
                    }
                }
            }
            Event::CopyReady(id) if about(&self.current, id, Stage::Making) => self.look(),
            Event::Looked(id) if about(&self.current, id, Stage::Looking) => self.type_line(),
            Event::Files(id, files) if about(&self.current, id, Stage::Judging) => {
                if let Some(now) = &mut self.current {
                    now.files = Files::read(&files);
                    if now.files.is_none() {
                        self.unsure(Unsure::Failed);
                    } else {
                        self.judged();
                    }
                }
            }
            Event::Files(id, files) if about(&self.current, id, Stage::Rechecking) => {
                self.rechecked(Files::read(&files))
            }
            Event::CopyKept(id, kept) if about(&self.current, id, Stage::Judging) => {
                if let Some(now) = &mut self.current {
                    now.kept = Some(kept);
                    self.judged();
                }
            }
            Event::CopyFailed(id) => {
                if self
                    .current
                    .as_ref()
                    .is_some_and(|now| now.world == id && !now.itself && now.unsure.is_none() && !now.refusing)
                {
                    match self.current.as_ref().map(|now| now.stage) {
                        // It is lost with a yes said to it: nothing was moved yet, so the person is asked again.
                        Some(Stage::Holding | Stage::Keeping | Stage::Condemning) => {
                            self.do_.push(Action::Release);
                            self.again();
                        }
                        _ => self.unsure(Unsure::Failed),
                    }
                }
            }
            Event::Changed(id)
                if about(&self.current, id, Stage::Asked) || about(&self.current, id, Stage::Rechecking) =>
            {
                if self
                    .current
                    .as_ref()
                    .is_some_and(|now| now.unsure.is_none() && !now.refusing)
                {
                    self.again();
                }
            }
            Event::Held(id, same) if about(&self.current, id, Stage::Holding) => {
                if same {
                    self.stage(Stage::Keeping);
                    self.do_.push(Action::AskCopy(id));
                } else {
                    self.do_.push(Action::Release);
                    self.again();
                }
            }
            Event::CopyKept(id, kept) if about(&self.current, id, Stage::Keeping) => {
                if kept {
                    self.stage(Stage::Condemning);
                    self.do_.push(Action::Condemn(id));
                } else {
                    // Something it left running did, after it was seen.
                    self.do_.push(Action::Release);
                    self.unsure(Unsure::Outside);
                }
            }
            Event::Condemned(id, still) if about(&self.current, id, Stage::Condemning) => {
                if still {
                    self.do_.push(Action::Adopt(id));
                    self.original = id;
                    self.rests = true;
                    if let Some(now) = &mut self.current {
                        self.marks = std::mem::take(&mut now.marks);
                        now.itself = true;
                    }
                    self.over(Outcome::Ran);
                } else {
                    self.do_.push(Action::Release);
                    self.again();
                }
            }
            Event::Timer(Timer::Enter(number)) if number == self.timers => self.silent(),
            _ => {}
        }
        std::mem::take(&mut self.do_)
    }

    /// Takes up the next request, if there is one and nothing is going on.
    fn next(&mut self) {
        if self.current.is_none() {
            let Some(request) = self.queue.pop_front() else {
                return;
            };
            self.current = Some(Now {
                request,
                stage: Stage::Waiting,
                world: 0,
                itself: false,
                tries: 0,
                more: 0,
                marks: Marks::default(),
                said: Vec::new(),
                began: 0,
                ended: None,
                files: None,
                kept: None,
                did: Did::default(),
                unsure: None,
                refusing: false,
            });
            self.say.push(if self.rests { Say::Trying } else { Say::Busy });
            self.fork();
        } else if self.current.as_ref().is_some_and(|now| now.stage == Stage::Waiting) && self.rests {
            self.say.push(Say::Trying);
            self.fork();
        }
    }

    fn fork(&mut self) {
        let Some(now) = &mut self.current else {
            return;
        };
        if !self.rests {
            now.stage = Stage::Waiting;
            return;
        }
        self.copies += 1;
        now.world = self.copies;
        now.tries += 1;
        now.stage = Stage::Making;
        now.marks = Marks::default();
        now.fresh();
        self.do_.push(Action::Fork {
            copy: self.copies,
            of: self.original,
        });
        self.timers += 1;
        self.do_.push(Action::After(MAKING, Timer::Enter(self.timers)));
    }

    fn stage(&mut self, stage: Stage) {
        if let Some(now) = &mut self.current {
            now.stage = stage;
        }
        // Each stage has its own while; the timer of the one before is of no more account.
        self.timers += 1;
        self.do_.push(Action::After(ANSWERS, Timer::Enter(self.timers)));
    }

    fn look(&mut self) {
        self.stage(Stage::Looking);
        if let Some(now) = &self.current {
            self.do_.push(Action::Prepare(now.world, now.request.command.clone()));
        }
    }

    fn type_in(&mut self, bytes: Vec<u8>) {
        if let Some(now) = &self.current {
            self.do_.push(if now.itself {
                Action::Type(bytes)
            } else {
                Action::TypeInCopy(now.world, bytes)
            });
        }
    }

    fn type_line(&mut self) {
        self.stage(Stage::Checking);
        self.type_in([CLEAR, LINE.as_bytes(), ASK].concat());
    }

    fn piece(&mut self, piece: Piece) {
        let at = self.now;
        let Some(now) = &mut self.current else {
            return;
        };
        match (now.stage, piece) {
            (Stage::Checking, Piece::Mark(Mark::Line(_, line))) if line == LINE => {
                // A command may take as long as it likes.
                now.stage = Stage::Running;
                now.began = at;
                self.timers += 1;
                self.type_in(b"\r".to_vec());
            }
            (Stage::Running, Piece::Mark(Mark::Start(_))) => now.said.clear(),
            (Stage::Running, Piece::Bytes(bytes)) if now.ended.is_none() => {
                now.said.extend(bytes);
                // The first half stays as it is; of the rest, the last.
                if now.said.len() > 4 * SAID_MOST {
                    now.said.drain(2 * SAID_MOST..3 * SAID_MOST);
                }
            }
            (Stage::Running, Piece::Mark(Mark::End(status))) => {
                now.ended = Some(status);
                now.did.took = at.saturating_sub(now.began);
            }
            (Stage::Running, Piece::Mark(Mark::Prompt(_))) => {
                let (Some(status), world) = (now.ended, now.world) else {
                    return;
                };
                now.did.status = status;
                now.did.said = cut(&clean(&now.said));
                self.stage(Stage::Judging);
                self.do_.push(Action::Seen(world));
                if self.current.as_ref().is_some_and(|now| !now.itself) {
                    self.do_.push(Action::AskCopy(world));
                }
            }
            _ => {}
        }
    }

    /// Whether all is known of what it did.
    fn judged(&mut self) {
        let Some(now) = &mut self.current else {
            return;
        };
        let Some(files) = &now.files else {
            return;
        };
        now.did.files = files.clone();
        if now.itself {
            self.over(Outcome::Ran);
            return;
        }
        match now.kept {
            None => {}
            Some(false) => self.unsure(Unsure::Outside),
            Some(true) if self.only_changes && now.did.files.none() => {
                self.say.push(Say::Harmless(now.did.clone()));
                self.hold();
            }
            Some(true) => self.show(),
        }
    }

    /// A yes is to what was seen: is that still what it did?
    fn rechecked(&mut self, files: Option<Files>) {
        let Some(now) = &mut self.current else {
            return;
        };
        let Some(files) = files else {
            self.unsure(Unsure::Failed);
            return;
        };
        if files.same(&now.did.files) {
            self.hold();
            return;
        }
        now.did.files = files;
        now.more += 1;
        if now.more >= TRIES {
            self.unsure(Unsure::Restless);
        } else {
            self.say.push(Say::Meanwhile);
            self.show();
        }
    }

    fn show(&mut self) {
        // It is the person's turn, for as long as they like.
        self.timers += 1;
        if let Some(now) = &mut self.current {
            now.stage = Stage::Asked;
            self.say.push(Say::Tried(now.did.clone(), now.unsure));
        }
    }

    /// The copy does not tell what the command does. The person is asked all the same.
    fn unsure(&mut self, why: Unsure) {
        let Some(now) = &mut self.current else {
            return;
        };
        now.unsure = Some(why);
        if why == Unsure::Failed && now.ended.is_none() {
            now.did.said = cut(&clean(&now.said));
        }
        self.do_.push(Action::Discard(now.world, Why::Failed));
        self.show();
    }

    fn hold(&mut self) {
        self.stage(Stage::Holding);
        if let Some(now) = &self.current {
            self.do_.push(Action::Hold(now.world));
        }
    }

    fn again(&mut self) {
        let Some(now) = &mut self.current else {
            return;
        };
        if now.tries >= TRIES {
            self.unsure(Unsure::Restless);
            return;
        }
        self.timers += 1;
        self.do_.push(Action::Discard(now.world, Why::Changed));
        self.say.push(Say::Again);
        self.fork();
    }

    /// After a yes to a command no copy can tell of.
    fn itself(&mut self) {
        let Some(now) = &mut self.current else {
            return;
        };
        now.itself = true;
        now.world = self.original;
        now.fresh();
        self.say.push(Say::Running);
        self.look();
    }

    /// No answer came in time.
    fn silent(&mut self) {
        let Some(now) = &self.current else {
            return;
        };
        match now.stage {
            _ if now.itself => {
                if now.stage == Stage::Checking {
                    // Or the person's next Enter would run it after all.
                    self.do_.push(Action::Type(CLEAR.to_vec()));
                }
                self.over(Outcome::Lost);
            }
            Stage::Making | Stage::Looking | Stage::Checking | Stage::Judging | Stage::Rechecking => {
                self.unsure(Unsure::Failed);
            }
            Stage::Holding | Stage::Keeping | Stage::Condemning => {
                self.do_.push(Action::Release);
                self.again();
            }
            Stage::Waiting | Stage::Running | Stage::Asked => {}
        }
    }

    fn over(&mut self, outcome: Outcome) {
        let Some(now) = self.current.take() else {
            return;
        };
        self.timers += 1;
        let in_copy = !now.itself && now.unsure.is_none() && now.stage != Stage::Waiting;
        if in_copy {
            self.do_.push(Action::Discard(now.world, Why::OtherCommand));
        }
        let seen = now.itself || matches!(now.stage, Stage::Asked | Stage::Rechecking);
        self.say.push(Say::Over(Reply {
            number: now.request.number,
            did: (seen && now.unsure != Some(Unsure::Failed) || outcome == Outcome::Ran).then_some(now.did),
            outcome,
        }));
        self.next();
    }
}

impl Now {
    fn fresh(&mut self) {
        self.said.clear();
        (self.ended, self.files, self.kept) = (None, None, None);
        self.did = Did::default();
    }
}

/// A command as it is written, for the person who allows it: nothing is left out, and nothing moves the cursor or hides.
/// What does not show, or shows as something else, is written out by its number.
#[must_use]
pub fn written(command: &str) -> String {
    let mut out = String::new();
    for c in command.chars() {
        // These count as letters or signs, and show as nothing.
        let blank = matches!(c, '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}');
        let shows = matches!(c, '\n' | '\t' | ' ' | '\\' | '\'' | '"') || !blank && c.escape_debug().len() == 1;
        if shows {
            out.push(c);
        } else {
            out.extend(c.escape_unicode());
        }
    }
    out
}

/// Without the sequences that colour it and move the cursor, and of a line written over, only the last.
#[must_use]
pub fn clean(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || c == '\x1b' && chars.next_if_eq(&'\\').is_some() {
                            break;
                        }
                    }
                }
                Some('(' | ')') => {
                    chars.next();
                }
                _ => {}
            },
            '\r' if chars.peek().is_none_or(|c| matches!(c, '\n' | '\r')) => {}
            '\r' => out.truncate(out.rfind('\n').map_or(0, |at| at + 1)),
            '\n' | '\t' => out.push(c),
            // Those that turn the direction of what is read, too: what is shown must be what it is.
            c if c.is_control()
                || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}') =>
                {}
            c => out.push(c),
        }
    }
    out
}

fn cut(text: &str) -> String {
    if text.len() <= SAID_MOST {
        return text.to_owned();
    }
    let edge = |mut at: usize| {
        while !text.is_char_boundary(at) {
            at += 1;
        }
        at
    };
    let (first, last) = (edge(SAID_MOST / 2), edge(text.len() - SAID_MOST / 2));
    format!("{}\n[...]\n{}", &text[..first], &text[last..])
}

#[cfg(test)]
mod tests;
