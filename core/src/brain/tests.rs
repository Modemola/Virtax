use super::*;

fn typed(text: &str) -> Event {
    Event::Typed(text.as_bytes().to_vec())
}
fn shown(text: &str) -> Event {
    Event::Shown(text.as_bytes().to_vec())
}
fn prompt(n: u64) -> Event {
    shown(&format!("$ \x1b]133;B;{n}\x07"))
}
fn says(n: u64, line: &str) -> String {
    format!("\x1b]7771;{n};{line}\x07")
}
fn screen(actions: &[Action]) -> String {
    let bytes = actions
        .iter()
        .filter_map(|a| if let Action::Show(b) = a { Some(b.clone()) } else { None });
    String::from_utf8(bytes.flatten().collect()).unwrap()
}
fn entered(actions: &[Action]) -> bool {
    actions.contains(&Action::Type(b"\r".to_vec()))
}

/// The copy kept to itself, and the original held still all the while.
fn agreed(brain: &mut Brain, copy: CopyId) -> Vec<Action> {
    assert_eq!(brain.on(Event::CopyKept(copy, true)), [Action::Condemn(copy)]);
    brain.on(Event::Condemned(copy, true))
}

fn later(brain: &mut Brain, milliseconds: u64) {
    brain.at(brain.now + milliseconds);
}

/// A brain at prompt 3, after `edit`, `test`, `edit`: it guesses `test`.
fn at_prompt() -> (Brain, Vec<Action>) {
    let mut brain = Brain::guessing(1, History::default(), true);
    let mut last = Vec::new();
    for (n, line) in ["edit", "test", "edit"].iter().enumerate() {
        let n = n as u64;
        let _ = brain.on(prompt(n + 1));
        later(&mut brain, 5000);
        let _ = brain.on(typed(&format!("{line}\r")));
        assert!(entered(&brain.on(shown(&says(n + 1, line)))));
        later(&mut brain, 1000);
        last = brain.on(prompt(n + 2));
    }
    (brain, last)
}

/// The same with the copy running `test`, which wrote "ok" and showed its next prompt.
fn running() -> Brain {
    let (mut brain, last) = at_prompt();
    assert!(last.contains(&Action::Fork { copy: 1, of: 0 }), "{last:?}");
    let ready = brain.on(Event::CopyReady(1));
    assert_eq!(ready, [Action::TypeInCopy(1, [CLEAR, b"test", ASK].concat())]);
    let said = brain.on(Event::CopyShown(1, format!("junk{}", says(4, "test")).into_bytes()));
    assert_eq!(said, [Action::TypeInCopy(1, b"\r".to_vec())]);
    let out = "$ test\r\n\x1b]133;C;4\x07ok\r\n$ \x1b]133;B;5\x07";
    assert!(
        brain.on(Event::CopyShown(1, out.into())).is_empty(),
        "nothing of a copy is seen before Enter"
    );
    brain
}

#[test]
fn a_right_guess_takes_over_where_the_original_stopped() {
    let mut brain = running();
    let asked = brain.on(typed("test\r"));
    assert_eq!(asked[0], Action::Type([b"test", ASK].concat()));
    let answer = brain.on(shown(&format!("\r\x1b[K{}original's redraw", says(4, "test"))));
    assert_eq!(answer, [Action::Show(b"\r\x1b[K".to_vec()), Action::Hold(1)]);
    assert_eq!(brain.on(Event::Held(1, true)), [Action::AskCopy(1)]);
    let taken = agreed(&mut brain, 1);
    assert_eq!(taken[0], Action::Adopt(1));
    assert!(screen(&taken).starts_with("$ test\r\n"));
    assert!(screen(&taken).contains("ok\r\n$ "));
    assert!(!screen(&taken).contains("redraw"));
    assert!(!entered(&taken), "the command is not run twice");
}

#[test]
fn the_time_a_copy_took_is_learned() {
    let mut brain = running();
    later(&mut brain, 100);
    assert_eq!(
        brain.on(Event::CopyShown(1, "\x1b]133;D;0\x07".into())),
        [Action::AskCopy(1)]
    );
    let _ = brain.on(Event::CopyKept(1, true));
    let _ = brain.on(typed("test\r"));
    let _ = brain.on(shown(&says(4, "test")));
    let _ = brain.on(Event::Held(1, true));
    let _ = agreed(&mut brain, 1);
    // `test` took 100 ms this time: after the next `edit` it is not worth a copy.
    let _ = brain.on(typed("edit\r"));
    let _ = brain.on(shown(&says(5, "edit")));
    let next = brain.on(prompt(6));
    assert!(!next.iter().any(|a| matches!(a, Action::Fork { .. })), "{next:?}");
}

#[test]
fn keys_typed_while_it_decides_go_to_the_copy() {
    let mut brain = running();
    let _ = brain.on(typed("test\rls"));
    let _ = brain.on(typed(" -l"));
    let _ = brain.on(shown(&says(4, "test")));
    let _ = brain.on(Event::Held(1, true));
    let taken = agreed(&mut brain, 1);
    let adopted = taken.iter().position(|a| *a == Action::Adopt(1)).unwrap();
    let given = taken
        .iter()
        .position(|a| *a == Action::Type(b"ls -l".to_vec()))
        .unwrap();
    assert!(adopted < given);
}

#[test]
fn another_command_runs_in_the_original() {
    let mut brain = running();
    let _ = brain.on(typed("ls\r"));
    let passed = brain.on(shown(&format!("{}redraw", says(4, "ls"))));
    assert_eq!(
        passed,
        [
            Action::Discard(1, Why::OtherCommand),
            Action::Type(b"\r".to_vec()),
            Action::Show(b"redraw".to_vec())
        ]
    );
}

#[test]
fn a_changed_original_or_a_copy_that_reached_out_is_refused() {
    for (same, kept, why) in [(false, true, Why::Changed), (true, false, Why::Outside)] {
        let mut brain = running();
        let _ = brain.on(typed("test\r"));
        let _ = brain.on(shown(&says(4, "test")));
        let mut done = brain.on(Event::Held(1, same));
        done.extend(brain.on(Event::CopyKept(1, kept)));
        assert!(done.contains(&Action::Release));
        assert!(done.contains(&Action::Discard(1, why)));
        assert!(entered(&done));
        assert!(!done.contains(&Action::Adopt(1)));
    }
}

#[test]
fn a_change_before_enter_makes_a_new_copy_once_it_is_quiet() {
    let mut brain = running();
    let changed = brain.on(Event::Changed(1));
    assert_eq!(
        changed,
        [Action::Discard(1, Why::Changed), Action::After(300, Timer::Quiet(4))]
    );
    assert_eq!(
        brain.on(Event::Timer(Timer::Quiet(4))),
        [Action::Fork { copy: 2, of: 0 }]
    );
    // A machine that never rests is copied less and less often.
    assert!(
        brain
            .on(Event::Changed(2))
            .contains(&Action::After(600, Timer::Quiet(4)))
    );
}

#[test]
fn a_machine_that_never_rests_is_left_alone_at_new_prompts_too() {
    let mut brain = running();
    let mut copy = 1;
    for quiet in [300, 600, 1200] {
        let changed = brain.on(Event::Changed(copy));
        assert!(changed.contains(&Action::After(quiet, Timer::Quiet(4))));
        copy += 1;
        assert_eq!(brain.on(Event::Timer(Timer::Quiet(4))).len(), 1);
    }
    let _ = brain.on(Event::Changed(copy));
    for (n, line) in [(4, "test"), (5, "edit")] {
        later(&mut brain, 5000);
        let _ = brain.on(typed(&format!("{line}\r")));
        let _ = brain.on(shown(&says(n, line)));
        later(&mut brain, 1000);
        let next = brain.on(prompt(n + 1));
        assert!(!next.iter().any(|a| matches!(a, Action::Fork { .. })), "{next:?}");
        assert!(next.contains(&Action::After(2400, Timer::Quiet(n + 1))));
    }
    // Once a copy lasts, all is as before.
    assert!(matches!(
        brain.on(Event::Timer(Timer::Quiet(6)))[0],
        Action::Fork { .. }
    ));
}

#[test]
fn silence_never_blocks_an_enter() {
    let mut brain = running();
    let _ = brain.on(typed("test\r"));
    assert!(entered(&brain.on(Event::Timer(Timer::Enter(4)))));
    let mut brain = running();
    let _ = brain.on(typed("test\r"));
    let _ = brain.on(shown(&says(4, "test")));
    let late = brain.on(Event::Timer(Timer::Enter(4)));
    assert!(late.contains(&Action::Release) && entered(&late));
    assert!(
        brain.on(Event::Held(1, true)).is_empty(),
        "an answer too late does nothing"
    );
}

/// Copy 1 runs `test` for so long, and an Enter is given: what is done when no answer came for a second.
fn unanswered(took: u64, line: &str) -> (Brain, Vec<Action>) {
    let (mut brain, _) = at_prompt();
    let _ = brain.on(Event::CopyReady(1));
    let _ = brain.on(Event::CopyShown(1, says(4, "test").into_bytes()));
    later(&mut brain, took);
    let _ = brain.on(Event::CopyShown(
        1,
        b"$ test\r\n\x1b]133;C;4\x07ok\r\n\x1b]133;D;0\x07$ \x1b]133;B;5\x07".to_vec(),
    ));
    let _ = brain.on(Event::CopyKept(1, true)); // asked as its command ended
    let _ = brain.on(typed(&format!("{line}\r")));
    if !line.is_empty() {
        let _ = brain.on(shown(&says(4, line)));
    }
    later(&mut brain, 1000);
    let done = brain.on(Event::Timer(Timer::Enter(4)));
    (brain, done)
}

#[test]
fn a_slow_answer_is_waited_for_as_long_as_the_command_took() {
    for (took, more) in [(3000, 2000), (60_000, 3000)] {
        let (mut brain, done) = unanswered(took, "test");
        assert_eq!(done, [Action::After(more, Timer::Enter(4))]);
        let _ = brain.on(Event::Held(1, true));
        assert_eq!(agreed(&mut brain, 1)[0], Action::Adopt(1));
        // Once, and then the command runs here.
        let (mut brain, _) = unanswered(took, "test");
        later(&mut brain, more);
        let late = brain.on(Event::Timer(Timer::Enter(4)));
        assert!(late.contains(&Action::Discard(1, Why::NoAnswer)) && entered(&late));
    }
    // A quick one is run again sooner than waited for, and a line not known to be the guess is given at once.
    assert!(entered(&unanswered(900, "test").1));
    assert!(entered(&unanswered(3000, "").1));
}

#[test]
fn an_original_that_went_on_meanwhile_is_not_left() {
    let mut brain = running();
    let _ = brain.on(typed("test\r"));
    let _ = brain.on(shown(&says(4, "test")));
    let _ = brain.on(Event::Held(1, true));
    assert!(brain.on(Event::Condemned(1, true)).is_empty(), "it was not asked yet");
    assert_eq!(brain.on(Event::CopyKept(1, true)), [Action::Condemn(1)]);
    let late = brain.on(Event::Condemned(1, false));
    assert!(late.contains(&Action::Release) && entered(&late));
    assert!(late.contains(&Action::Discard(1, Why::Changed)));
    // Its answer comes after the Enter was given to the original: it is let go, and stays.
    let mut brain = running();
    let _ = brain.on(typed("test\r"));
    let _ = brain.on(shown(&says(4, "test")));
    let _ = brain.on(Event::Held(1, true));
    let _ = brain.on(Event::CopyKept(1, true));
    let given = brain.on(Event::Timer(Timer::Enter(4)));
    assert!(given.contains(&Action::Release) && entered(&given));
    assert!(brain.on(Event::Condemned(1, true)).is_empty());
}

#[test]
fn an_unfinished_line_is_never_taken_for_the_guess() {
    let mut brain = running();
    let _ = brain.on(typed("cat <<E\r"));
    let _ = brain.on(shown(&says(4, "cat <<E")));
    // The shell waits for more of the same command: this Enter goes straight in.
    assert_eq!(brain.on(typed("test\r")), [Action::Type(b"test\r".to_vec())]);
}

#[test]
fn enters_in_a_paste_or_in_a_running_program_are_left_alone() {
    let mut brain = running();
    let paste = "\x1b[200~a\rb\x1b[201~";
    assert_eq!(brain.on(typed(paste)), [Action::Type(paste.into())]);
    let mut brain = running();
    let _ = brain.on(shown("\x1b]133;C;4\x07"));
    assert_eq!(brain.on(typed("\r")), [Action::Type(b"\r".to_vec())]);
}

/// Random orders of events: whatever happens, a copy is adopted only after both checks said yes for that very copy
/// during that very Enter, and each Enter is given exactly once, to one of the two.
#[test]
fn no_order_of_events_breaks_the_promises() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let mut adoptions = 0;
    for _ in 0..30_000 {
        let (mut brain, first) = at_prompt();
        let mut n = 4;
        let mut guess = first.iter().find_map(|a| {
            if let Action::Fork { copy, .. } = a {
                Some(*copy)
            } else {
                None
            }
        });
        let (mut asked, mut same, mut kept, mut still) = (false, None, None, None);
        let mut enters = (0, 0);
        for _ in 0..60 {
            let some = guess.unwrap_or(1);
            let line = if random(5) == 0 { "ls" } else { "test" };
            let event = match random(13) {
                6 if random(4) > 0 => continue,
                0 | 1 if !asked => {
                    enters.0 += 1;
                    asked = true;
                    (same, kept, still) = (None, None, None);
                    typed("x\r")
                }
                2 | 3 if asked => shown(&says(n, line)),
                4 => Event::CopyReady(some),
                5 => Event::CopyShown(some, says(n, "test").into()),
                6 => Event::Changed(some),
                7 | 8 => {
                    let yes = random(8) > 0;
                    same = Some((some, yes));
                    Event::Held(some, yes)
                }
                9 | 10 if asked || random(20) == 0 => {
                    let yes = random(8) > 0;
                    kept = Some((some, yes));
                    Event::CopyKept(some, yes)
                }
                11 if asked && random(4) == 0 => Event::Timer(Timer::Enter(brain.enters)),
                12 if asked => {
                    let yes = random(8) > 0;
                    still = Some((some, yes));
                    Event::Condemned(some, yes)
                }
                _ => continue,
            };
            let actions = brain.on(event);
            for action in &actions {
                match action {
                    Action::Fork { copy, .. } => guess = Some(*copy),
                    Action::Adopt(id) => {
                        adoptions += 1;
                        let yes = Some((*id, true));
                        assert_eq!((same, kept, still), (yes, yes, yes));
                        enters.1 += 1;
                        asked = false;
                    }
                    Action::Type(bytes) if bytes == b"\r" => {
                        enters.1 += 1;
                        asked = false;
                    }
                    _ => {}
                }
            }
            if !asked && !brain.fresh {
                n += 1;
                for action in brain.on(prompt(n)) {
                    if let Action::Fork { copy, .. } = action {
                        guess = Some(copy);
                    }
                }
            }
        }
        assert_eq!(enters.0, enters.1 + u64::from(asked));
    }
    assert!(adoptions > 500, "the test reaches the switch: {adoptions}");
}

/// A brain that guesses three ahead, at prompt 5, after `a`, `b`, `c`, `a`. The first answers are given too.
fn three_ahead() -> (Brain, Vec<Action>) {
    let mut brain = Brain::guessing(3, History::default(), true);
    let mut last = Vec::new();
    for (n, line) in (1..).zip(["a", "b", "c", "a"]) {
        let _ = brain.on(prompt(n));
        later(&mut brain, 5000);
        let _ = brain.on(typed(&format!("{line}\r")));
        let _ = brain.on(shown(&says(n, line)));
        later(&mut brain, 1000);
        last = brain.on(prompt(n + 1));
    }
    (brain, last)
}

/// A copy at prompt `n` runs `line` from start to end and shows the next prompt.
fn runs(brain: &mut Brain, copy: CopyId, n: u64, line: &str) -> Vec<Action> {
    let typed = Action::TypeInCopy(copy, [CLEAR, line.as_bytes(), ASK].concat());
    assert_eq!(brain.on(Event::CopyReady(copy)), [typed]);
    let _ = brain.on(Event::CopyShown(copy, says(n, line).into()));
    later(brain, 1000);
    let next = n + 1;
    let out = format!("$ {line}\r\n\x1b]133;C;{n}\x07did {line}\r\n\x1b]133;D;0\x07$ \x1b]133;B;{next}\x07");
    assert_eq!(brain.on(Event::CopyShown(copy, out.into())), [Action::AskCopy(copy)]);
    brain.on(Event::CopyKept(copy, true))
}

fn enters(brain: &mut Brain, copy: CopyId, n: u64, line: &str) -> Vec<Action> {
    later(brain, 5000);
    let _ = brain.on(typed(&format!("{line}\r")));
    assert_eq!(brain.on(shown(&says(n, line))), [Action::Hold(copy)]);
    assert_eq!(brain.on(Event::Held(copy, true)), [Action::AskCopy(copy)]);
    agreed(brain, copy)
}

#[test]
fn a_chain_is_walked_link_by_link() {
    let (mut brain, last) = three_ahead();
    assert!(last.contains(&Action::Fork { copy: 1, of: 0 }));
    // Each link is a copy of the one before, once that has ended; and there are never more than three.
    assert_eq!(runs(&mut brain, 1, 5, "b"), [Action::Fork { copy: 2, of: 1 }]);
    assert_eq!(runs(&mut brain, 2, 6, "c"), [Action::Fork { copy: 3, of: 2 }]);
    assert_eq!(runs(&mut brain, 3, 7, "a"), []);
    let first = enters(&mut brain, 1, 5, "b");
    assert_eq!(first[0], Action::Adopt(1));
    assert!(screen(&first).contains("did b") && !screen(&first).contains("did c"));
    // A link is gone, so there is room for another at the end.
    assert!(first.contains(&Action::Fork { copy: 4, of: 3 }));
    assert!(!first.iter().any(|a| matches!(a, Action::Discard(..))));
    let second = enters(&mut brain, 2, 6, "c");
    assert_eq!(second[0], Action::Adopt(2));
    assert!(screen(&second).contains("did c"));
}

#[test]
fn another_command_or_a_change_ends_the_chain_from_there_on() {
    let ready = || {
        let (mut brain, _) = three_ahead();
        let _ = runs(&mut brain, 1, 5, "b");
        let _ = runs(&mut brain, 2, 6, "c");
        brain
    };
    let discarded = |actions: &[Action]| -> Vec<CopyId> {
        let ids = actions.iter().filter_map(|a| {
            if let Action::Discard(id, _) = a {
                Some(*id)
            } else {
                None
            }
        });
        ids.collect()
    };
    let mut brain = ready();
    let _ = brain.on(typed("x\r"));
    assert_eq!(discarded(&brain.on(shown(&says(5, "x")))), [3, 2, 1]);
    // Something went on in the second copy after the third was made of it.
    let mut brain = ready();
    let changed = brain.on(Event::Changed(3));
    assert_eq!(discarded(&changed), [3]);
    assert_eq!(
        brain.on(Event::Timer(Timer::Quiet(5))),
        [Action::Fork { copy: 4, of: 2 }]
    );
    // Something went on in the original.
    let mut brain = ready();
    assert_eq!(discarded(&brain.on(Event::Changed(1))), [3, 2, 1]);
    // The person is one step on when what they are in now changes.
    let mut brain = ready();
    let _ = enters(&mut brain, 1, 5, "b");
    assert_eq!(discarded(&brain.on(Event::Changed(2))), [3, 2]);
    let _ = brain.on(typed("c\r"));
    assert!(entered(&brain.on(shown(&says(6, "c")))));
}

/// Random orders of events with a chain. Only the first link is adopted, only when it is a copy of the machine the
/// person is in, and only after both checks said yes for it during that Enter; no copy outlives what it was made of; and
/// a copy thrown away is never spoken to again.
#[test]
fn no_order_of_events_breaks_a_chain() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let (mut adoptions, mut in_a_row) = (0, 0);
    for _ in 0..10_000 {
        let (mut brain, first) = three_ahead();
        let commands = ["a", "b", "c"];
        // Each living copy: what it was made of, its prompt, and whether its command has ended.
        let mut living: Vec<(CopyId, CopyId, u64, bool)> = Vec::new();
        let (mut original, mut n, mut row) = (0, 5, 0);
        let (mut asked, mut same, mut kept, mut still) = (false, None, None, None);
        // The questions a copy has not answered, and whether each came after the original was held still.
        let mut asks: VecDeque<(CopyId, bool)> = VecDeque::new();
        let mut condemned = None;
        let mut actions = first;
        for _ in 0..250 {
            for action in actions.drain(..) {
                match action {
                    Action::Fork { copy, of } => {
                        let prompt = match living.last() {
                            None => {
                                assert_eq!(of, original);
                                n
                            }
                            Some((last, _, prompt, ended)) => {
                                assert!(of == *last && *ended);
                                prompt + 1
                            }
                        };
                        living.push((copy, of, prompt, false));
                        assert!(living.len() <= 3);
                    }
                    Action::Discard(id, _) => {
                        assert_eq!(living.pop().map(|it| it.0), Some(id), "the last made goes first");
                        row = 0;
                    }
                    Action::Adopt(id) => {
                        let (first, of, prompt, ended) = living.remove(0);
                        assert_eq!((first, of, prompt), (id, original, n));
                        let yes = Some((id, true));
                        assert_eq!((same, kept, still), (yes, yes, yes));
                        condemned = None;
                        original = id;
                        asked = false;
                        adoptions += 1;
                        row += 1;
                        in_a_row = in_a_row.max(row);
                        n += u64::from(ended);
                    }
                    Action::AskCopy(id) => {
                        assert!(living.iter().any(|it| it.0 == id));
                        asks.push_back((id, asked && same == Some((id, true))));
                    }
                    Action::TypeInCopy(id, _) => {
                        assert!(living.iter().any(|it| it.0 == id));
                    }
                    Action::Condemn(id) => {
                        assert_eq!((id, same, kept), (living[0].0, Some((id, true)), Some((id, true))));
                        condemned = Some(id);
                    }
                    Action::Type(bytes) if bytes == b"\r" => asked = false,
                    _ => {}
                }
            }
            // Mostly the one that matters: the first while an Enter waits, else the last.
            let which = match (random(3), asked) {
                (0, _) => random(3) as usize,
                (_, true) => 0,
                (_, false) => living.len().saturating_sub(1),
            };
            let some = living.get(which).copied();
            let right = commands[((n - 1) % 3) as usize];
            let event = match (random(10), some) {
                (0, _) if !asked && random(4) == 0 => {
                    asked = true;
                    later(&mut brain, 5000);
                    (same, kept, still) = (None, None, None);
                    typed("?\r")
                }
                (2, _) if asked => shown(&says(n, if random(20) == 0 { "x" } else { right })),
                (3, _) if !asked && !brain.fresh => {
                    n += 1;
                    later(&mut brain, 1000);
                    prompt(n)
                }
                (3, _) if asked && random(20) == 0 => Event::Timer(Timer::Enter(brain.enters)),
                (4, Some((id, ..))) => Event::CopyReady(id),
                (5 | 6, Some((id, _, at, _))) => {
                    let _ = brain.on(Event::CopyReady(id));
                    let said = brain.on(Event::CopyShown(id, says(at, commands[((at - 1) % 3) as usize]).into()));
                    let last = living.last().is_some_and(|it| it.0 == id);
                    if last && said.contains(&Action::TypeInCopy(id, b"\r".to_vec())) && random(6) > 0 {
                        living.last_mut().unwrap().3 = true;
                        later(&mut brain, 1000);
                        Event::CopyShown(id, format!("\x1b]133;D;0\x07$ \x1b]133;B;{}\x07", at + 1).into())
                    } else {
                        actions = said;
                        continue;
                    }
                }
                (7, Some((id, ..))) if random(40) == 0 => Event::Changed(id),
                (8, Some((id, ..))) if asked => {
                    let yes = random(12) > 0;
                    same = Some((id, yes));
                    Event::Held(id, yes)
                }
                (1, _) if condemned.is_some() => {
                    // Now and then the answer comes long after, for an Enter that is over.
                    let id = condemned.take().unwrap();
                    let yes = random(12) > 0;
                    still = Some((id, yes));
                    Event::Condemned(id, yes)
                }
                (9, _) if !asks.is_empty() => {
                    let (id, after) = asks.pop_front().unwrap();
                    let yes = random(60) > 0;
                    if after {
                        kept = Some((id, yes));
                    }
                    Event::CopyKept(id, yes)
                }
                _ => continue,
            };
            actions = brain.on(event);
        }
    }
    assert!(
        adoptions > 5000 && in_a_row >= 3,
        "it reaches the switch: {adoptions}, {in_a_row}"
    );
}

/// At a prompt where `test` was guessed; the copy says what is given, and kept to itself.
fn showing(said: &str) -> (Brain, Vec<Action>) {
    let (mut brain, _) = at_prompt();
    brain.silent = false;
    let _ = brain.on(Event::CopyReady(1));
    let mut all = brain.on(Event::CopyShown(1, says(4, "test").into_bytes()));
    later(&mut brain, 2100);
    all.extend(brain.on(Event::CopyShown(1, said.as_bytes().to_vec())));
    if said.contains("133;D") {
        assert!(all.contains(&Action::AskCopy(1)));
        assert!(
            !screen(&all).contains("2.1 s"),
            "not before it is known to have kept to itself"
        );
        all.extend(brain.on(Event::CopyKept(1, true)));
    }
    (brain, all)
}

const DONE: &str = "test\r\n\x1b]133;C;4\x07one\r\n\x1b[31m3 \x1b]0;x\x07failed\x1b[0m\t\x08!\r\n\r\n\x1b]133;D;1\x07$ \x1b]133;B;5\x07";

fn dim(text: &str) -> String {
    format!("\x1b7\x1b[?7l\x1b[2m{text}\x1b[0m\x1b[?7h\x1b8")
}

#[test]
fn the_guess_is_shown_with_how_it_went() {
    let (_, all) = showing("test\r\n\x1b]133;C;4\x07one\r\n");
    assert_eq!(screen(&all), dim("test  \u{2026}"));
    let (_, all) = showing(DONE);
    let wanted = [
        dim("test  \u{2026}"),
        "\x1b[K".into(),
        dim("test  \u{2717} 1 2.1 s  3 failed !"),
    ]
    .concat();
    assert_eq!(screen(&all), wanted);
}

#[test]
fn what_is_shown_goes_along_with_the_typing_and_leaves_no_trace() {
    let (mut brain, _) = showing(DONE);
    // Nothing is behind a key whose echo has not come yet.
    assert_eq!(screen(&brain.on(typed("t"))), "\x1b[K");
    assert_eq!(
        screen(&brain.on(shown("t"))),
        format!("t{}", dim("est  \u{2717} 1 2.1 s  3 failed !"))
    );
    assert_eq!(screen(&brain.on(typed("x"))), "\x1b[K");
    assert_eq!(screen(&brain.on(shown("x"))), "x");
    // Something else that writes finds the screen as it left it.
    let (mut brain, _) = showing(DONE);
    assert_eq!(screen(&brain.on(shown("\r\n[1] Done"))), "\x1b[K\r\n[1] Done");
    // A copy that is of no use any more is not shown.
    let (mut brain, _) = showing(DONE);
    assert_eq!(screen(&brain.on(Event::Changed(1))), "\x1b[K");
}

#[test]
fn the_right_arrow_takes_what_is_shown() {
    let (mut brain, _) = showing(DONE);
    let _ = brain.on(typed("te"));
    let _ = brain.on(shown("te"));
    assert!(brain.on(typed("\x1b[C")).contains(&Action::Type(b"st".to_vec())));
    assert!(screen(&brain.on(shown("st"))).contains("\u{2717} 1"));
    let asked = brain.on(typed("\r"));
    assert_eq!(asked[0], Action::Type(ASK.to_vec()));
    // Where nothing is shown it is the key it always was.
    let (mut brain, _) = showing(DONE);
    let _ = brain.on(typed("x"));
    let _ = brain.on(shown("x"));
    assert_eq!(brain.on(typed("\x1b[C")), [Action::Type(b"\x1b[C".to_vec())]);
}

#[test]
fn a_guess_that_needed_the_network_is_dropped_as_it_ends_and_not_made_again() {
    let (mut brain, _) = at_prompt();
    brain.silent = false;
    let _ = brain.on(Event::CopyReady(1));
    let _ = brain.on(Event::CopyShown(1, says(4, "test").into_bytes()));
    let _ = brain.on(Event::CopyShown(1, DONE.as_bytes().to_vec()));
    let dropped = brain.on(Event::CopyKept(1, false));
    assert!(dropped.contains(&Action::Discard(1, Why::Outside)));
    assert_eq!(screen(&dropped), "\x1b[K");
    let again = brain.on(Event::Timer(Timer::Quiet(4)));
    assert!(!again.iter().any(|a| matches!(a, Action::Fork { .. })), "{again:?}");
}

#[test]
fn only_the_answer_given_after_enter_counts() {
    let mut brain = running();
    let ended = brain.on(Event::CopyShown(1, "\x1b]133;D;0\x07".into()));
    assert_eq!(ended, [Action::AskCopy(1)]);
    let _ = brain.on(typed("test\r"));
    let _ = brain.on(shown(&says(4, "test")));
    assert_eq!(brain.on(Event::Held(1, true)), [Action::AskCopy(1)]);
    assert!(
        brain.on(Event::CopyKept(1, true)).is_empty(),
        "that one was asked before"
    );
    assert_eq!(agreed(&mut brain, 1)[0], Action::Adopt(1));
}

#[test]
fn a_screen_shown_again_is_not_a_session() {
    let (mut brain, _) = at_prompt();
    let _ = brain.on(Event::Changed(1));
    brain.replay();
    for n in 1..=4 {
        let _ = brain.on(shown(&format!("\x1b]133;D;0\x07$ \x1b]133;B;{n}\x07")));
    }
    assert!(brain.chain.is_empty());
    assert_eq!(
        brain.on(Event::Timer(Timer::Replayed)),
        [Action::Fork { copy: 2, of: 0 }]
    );
}

#[test]
fn an_enter_that_is_part_of_another_key_is_left_alone() {
    // Ctrl-V, Escape, Ctrl-X and Ctrl-] make one key of themselves and the next: the question for the line would be it.
    for before in ["\x16", "\x1b", "\x18", "\x1d"] {
        let (mut brain, _) = at_prompt();
        let _ = brain.on(typed(&format!("echo a{before}")));
        assert_eq!(brain.on(typed("\r")), [Action::Type(b"\r".to_vec())]);
        assert_eq!(
            brain.on(typed("\r"))[0],
            Action::Type(ASK.to_vec()),
            "the next one is an Enter"
        );
    }
}

#[test]
fn a_line_that_only_begins_like_the_guess_is_not_the_guess() {
    let mut brain = running();
    let _ = brain.on(typed("test\r"));
    // As the shell says a line with a bell in it.
    let said = brain.on(shown(&says(4, "test\x01; echo other")));
    assert!(entered(&said) && !said.contains(&Action::Hold(1)), "{said:?}");
}

#[test]
fn an_empty_line_says_nothing_of_the_command_before_it() {
    let mut brain = Brain::guessing(1, History::default(), true);
    let _ = brain.on(prompt(1));
    let _ = brain.on(typed("make\r"));
    let _ = brain.on(shown(&says(1, "make")));
    later(&mut brain, 4000);
    let _ = brain.on(prompt(2));
    let _ = brain.on(typed("\r"));
    assert!(entered(&brain.on(shown(&says(2, "")))));
    later(&mut brain, 5);
    let _ = brain.on(prompt(3));
    assert_eq!(brain.history.write(), "0 plainly 4000 - make\n");
}

#[test]
fn an_answer_about_a_later_step_counts_while_an_enter_waits() {
    for kept in [true, false] {
        let (mut brain, _) = three_ahead();
        let _ = runs(&mut brain, 1, 5, "b");
        let _ = brain.on(Event::CopyReady(2));
        let _ = brain.on(Event::CopyShown(2, says(6, "c").into()));
        later(&mut brain, 1000);
        let out = "c\r\n\x1b]133;C;6\x07x\r\n\x1b]133;D;0\x07$ \x1b]133;B;7\x07";
        let _ = brain.on(Event::CopyShown(2, out.into()));
        let _ = brain.on(typed("b\r"));
        let _ = brain.on(shown(&says(5, "b")));
        let _ = brain.on(Event::Held(1, true));
        let answered = brain.on(Event::CopyKept(2, kept));
        assert_eq!(answered.contains(&Action::Discard(2, Why::Outside)), !kept);
        let taken = agreed(&mut brain, 1);
        assert_eq!(taken[0], Action::Adopt(1));
        let next = taken.iter().any(|a| matches!(a, Action::Fork { of: 2, .. }));
        assert_eq!(next, kept, "{taken:?}");
    }
}

#[test]
fn what_is_written_at_a_prompt_left_alone_is_not_kept() {
    let mut brain = Brain::guessing(1, History::default(), true);
    let _ = brain.on(prompt(1));
    for _ in 0..100 {
        let _ = brain.on(Event::Shown(vec![b'x'; 65536]));
    }
    assert!(brain.echo.len() < 200_000, "{}", brain.echo.len());
}

#[test]
fn a_command_to_be_forgotten_is_not_guessed() {
    let mut brain = Brain::guessing(1, History::default(), false);
    for (n, line) in ["edit", " export KEY=s3cret; ./run", "edit"].iter().enumerate() {
        let n = n as u64;
        let _ = brain.on(prompt(n + 1));
        later(&mut brain, 5000);
        let _ = brain.on(typed(&format!("{line}\r")));
        let _ = brain.on(shown(&says(n + 1, line)));
        later(&mut brain, 2000);
        let next = brain.on(prompt(n + 2));
        assert!(!next.iter().any(|a| matches!(a, Action::Fork { .. })), "{next:?}");
    }
    assert!(!brain.history.write().contains("s3cret"));
}
