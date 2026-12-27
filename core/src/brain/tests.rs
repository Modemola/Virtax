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

/// A brain at prompt 3, after `edit`, `test`, `edit`: it guesses `test`.
fn at_prompt() -> (Brain, Vec<Action>) {
    let mut brain = Brain::default();
    let mut last = Vec::new();
    for (n, line) in ["edit", "test", "edit"].iter().enumerate() {
        let n = n as u64;
        let _ = brain.on(prompt(n + 1));
        let _ = brain.on(typed(&format!("{line}\r")));
        assert!(entered(&brain.on(shown(&says(n + 1, line)))));
        brain.at((n + 1) * 1000);
        last = brain.on(prompt(n + 2));
    }
    (brain, last)
}

/// The same with the copy running `test`, which wrote "ok" and showed its next prompt.
fn running() -> Brain {
    let (mut brain, last) = at_prompt();
    assert!(last.contains(&Action::Fork(1)), "{last:?}");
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
    let taken = brain.on(Event::CopyKept(1, true));
    assert_eq!(taken[0], Action::Adopt(1));
    assert!(screen(&taken).starts_with("$ test\r\n"));
    assert!(screen(&taken).contains("ok\r\n$ "));
    assert!(!screen(&taken).contains("redraw"));
    assert!(!entered(&taken), "the command is not run twice");
}

#[test]
fn a_copy_that_is_done_is_warmed_once_and_its_time_is_learned() {
    let mut brain = running();
    brain.at(3100);
    let done = brain.on(Event::CopyShown(1, "\x1b]133;D;0\x07".into()));
    assert_eq!(done, [Action::Warm(1)]);
    assert!(brain.on(Event::CopyShown(1, "\x1b]133;D;0\x07".into())).is_empty());
    let _ = brain.on(typed("test\r"));
    let _ = brain.on(shown(&says(4, "test")));
    let _ = brain.on(Event::Held(1, true));
    let _ = brain.on(Event::CopyKept(1, true));
    // `test` took 100 ms this time: after the next `edit` it is not worth a copy.
    let _ = brain.on(typed("edit\r"));
    let _ = brain.on(shown(&says(5, "edit")));
    let next = brain.on(prompt(6));
    assert!(!next.iter().any(|a| matches!(a, Action::Fork(_))), "{next:?}");
}

#[test]
fn keys_typed_while_it_decides_go_to_the_copy() {
    let mut brain = running();
    let _ = brain.on(typed("test\rls"));
    let _ = brain.on(typed(" -l"));
    let _ = brain.on(shown(&says(4, "test")));
    let _ = brain.on(Event::Held(1, true));
    let taken = brain.on(Event::CopyKept(1, true));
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
    assert_eq!(brain.on(Event::Timer(Timer::Quiet(4))), [Action::Fork(2)]);
    // A machine that never rests is copied less and less often.
    assert!(
        brain
            .on(Event::Changed(2))
            .contains(&Action::After(600, Timer::Quiet(4)))
    );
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
    for _ in 0..20_000 {
        let (mut brain, first) = at_prompt();
        let mut n = 4;
        let mut guess = first
            .iter()
            .find_map(|a| if let Action::Fork(id) = a { Some(*id) } else { None });
        let (mut asked, mut same, mut kept) = (false, None, None);
        let mut enters = (0, 0);
        for _ in 0..60 {
            let some = guess.unwrap_or(1);
            let line = if random(5) == 0 { "ls" } else { "test" };
            let event = match random(12) {
                6 if random(4) > 0 => continue,
                0 | 1 if !asked => {
                    enters.0 += 1;
                    asked = true;
                    (same, kept) = (None, None);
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
                9 | 10 => {
                    let yes = random(8) > 0;
                    kept = Some((some, yes));
                    Event::CopyKept(some, yes)
                }
                11 if asked => Event::Timer(Timer::Enter(brain.enters)),
                _ => continue,
            };
            let actions = brain.on(event);
            for action in &actions {
                match action {
                    Action::Fork(id) => guess = Some(*id),
                    Action::Adopt(id) => {
                        adoptions += 1;
                        assert_eq!((same, kept), (Some((*id, true)), Some((*id, true))));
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
                    if let Action::Fork(id) = action {
                        guess = Some(id);
                    }
                }
            }
        }
        assert_eq!(enters.0, enters.1 + u64::from(asked));
    }
    assert!(adoptions > 500, "the test reaches the switch: {adoptions}");
}
