use super::*;

fn request(number: u64) -> Request {
    Request {
        number,
        command: format!("do {number}"),
    }
}

fn at_prompt(only_changes: bool) -> Asker {
    let mut asker = Asker::new(only_changes);
    let _ = asker.on(Event::Shown(b"$ \x1b]133;B;1\x07".to_vec()));
    asker
}

const RAN: &str = "\x1b]133;C;2\x07\x1b[31mdid\x1b[0m it\r\n\x1b]133;D;0\x07$ \x1b]133;B;2\x07";
const SOME: &str = "1 500 0 2 0 0\t- 500 0 /shop/shop.db\t+ 0 7 /a b";
const NONE: &str = "0 0 0 0 0 0";

fn line() -> Vec<u8> {
    format!("\x1b]7771;1;{LINE}\x07").into_bytes()
}

/// Up to what the command did, in the copy of this number.
fn tried(asker: &mut Asker, copy: CopyId, files: &str, kept: bool) -> Vec<Action> {
    let ready = asker.on(Event::CopyReady(copy));
    assert!(
        matches!(ready.last(), Some(Action::Prepare(id, _)) if *id == copy),
        "{ready:?}"
    );
    assert!(
        asker
            .on(Event::Looked(copy))
            .contains(&Action::TypeInCopy(copy, [CLEAR, LINE.as_bytes(), ASK].concat()))
    );
    assert_eq!(
        asker.on(Event::CopyShown(copy, line())),
        [Action::TypeInCopy(copy, b"\r".to_vec())]
    );
    let seen = asker.on(Event::CopyShown(copy, RAN.into()));
    assert!(seen.contains(&Action::Seen(copy)) && seen.contains(&Action::AskCopy(copy)));
    let _ = asker.on(Event::Files(copy, files.into()));
    asker.on(Event::CopyKept(copy, kept))
}

fn agreed(asker: &mut Asker, copy: CopyId) -> Vec<Action> {
    assert!(asker.on(Event::Held(copy, true)).contains(&Action::AskCopy(copy)));
    assert!(asker.on(Event::CopyKept(copy, true)).contains(&Action::Condemn(copy)));
    asker.on(Event::Condemned(copy, true))
}

/// A copy, and not for longer than it may take.
fn forks(copy: CopyId, of: CopyId, timer: u64) -> [Action; 2] {
    [Action::Fork { copy, of }, Action::After(MAKING, Timer::Enter(timer))]
}

#[test]
fn a_yes_moves_into_the_copy_that_was_seen() {
    let mut asker = at_prompt(false);
    assert_eq!(asker.ask(request(1)), forks(1, 0, asker.timers));
    assert!(asker.answer(Answer::Yes).is_empty(), "nothing was seen yet");
    let _ = tried(&mut asker, 1, SOME, true);
    assert_eq!(asker.asked(), Some(1));
    let said = asker.say();
    let Some(Say::Tried(did, None)) = said.last() else {
        panic!("{said:?}")
    };
    assert_eq!((did.said.as_str(), did.files.gone, did.files.new), ("did it\n", 1, 2));
    assert_eq!(did.files.some[1], ('+', 0, 7, "/a b".to_owned()));
    assert!(asker.answer(Answer::Yes).contains(&Action::Hold(1)));
    assert!(
        asker.answer(Answer::No(String::new())).is_empty(),
        "a yes is not taken back halfway"
    );
    assert_eq!(agreed(&mut asker, 1)[0], Action::Adopt(1));
    assert!(matches!(
        asker.say().last(),
        Some(Say::Over(Reply {
            outcome: Outcome::Ran,
            did: Some(_),
            ..
        }))
    ));
    // The next is tried in a copy of where the session is now.
    assert_eq!(asker.ask(request(2)), forks(2, 1, asker.timers));
}

#[test]
fn a_no_leaves_nothing_and_the_agent_hears_what_it_would_have_done() {
    let mut asker = at_prompt(false);
    let _ = asker.ask(request(1));
    let _ = asker.ask(request(2));
    let _ = tried(&mut asker, 1, SOME, true);
    let done = asker.answer(Answer::No("not the database".into()));
    assert_eq!(done[0], Action::Discard(1, Why::OtherCommand));
    assert_eq!(done[1..], forks(2, 0, asker.timers));
    let over = asker
        .say()
        .into_iter()
        .find_map(|say| if let Say::Over(reply) = say { Some(reply) } else { None })
        .unwrap();
    assert_eq!((over.number, over.did.unwrap().files.gone), (1, 1));
    assert_eq!(over.outcome, Outcome::Refused("not the database".into()));
}

#[test]
fn a_changed_machine_is_tried_anew_and_needs_a_new_yes() {
    let mut asker = at_prompt(false);
    let _ = asker.ask(request(1));
    let _ = tried(&mut asker, 1, SOME, true);
    let _ = asker.answer(Answer::Yes);
    let changed = asker.on(Event::Held(1, false));
    assert!(changed.contains(&Action::Release) && changed.contains(&Action::Fork { copy: 2, of: 0 }));
    let _ = tried(&mut asker, 2, NONE, true);
    assert_eq!(asker.asked(), Some(1));
    // While they read, too.
    assert!(asker.on(Event::Changed(2)).contains(&Action::Fork { copy: 3, of: 0 }));
    let _ = tried(&mut asker, 3, NONE, true);
    let _ = asker.on(Event::Changed(3));
    assert!(matches!(
        asker.say().last(),
        Some(Say::Tried(_, Some(Unsure::Restless)))
    ));
}

#[test]
fn a_no_that_is_being_explained_stays_a_no() {
    for event in [Event::Changed(1), Event::CopyFailed(1)] {
        let mut asker = at_prompt(false);
        let _ = asker.ask(request(1));
        let _ = tried(&mut asker, 1, SOME, true);
        let _ = asker.say();
        asker.refusing();
        assert!(asker.on(event).is_empty() && asker.say().is_empty());
        assert!(asker.answer(Answer::Yes).is_empty());
        assert_eq!(
            asker.answer(Answer::No("why".into())),
            [Action::Discard(1, Why::OtherCommand)]
        );
    }
}

#[test]
fn what_needs_the_network_runs_in_the_machine_after_a_yes() {
    let mut asker = at_prompt(true);
    let _ = asker.ask(request(1));
    assert_eq!(tried(&mut asker, 1, NONE, false)[0], Action::Discard(1, Why::Failed));
    assert!(matches!(asker.say().last(), Some(Say::Tried(_, Some(Unsure::Outside)))));
    assert!(asker.answer(Answer::Yes).contains(&Action::Prepare(0, "do 1".into())));
    assert!(
        asker
            .on(Event::Looked(0))
            .contains(&Action::Type([CLEAR, LINE.as_bytes(), ASK].concat()))
    );
    assert_eq!(asker.on(Event::Shown(line())), [Action::Type(b"\r".to_vec())]);
    assert!(asker.on(Event::Shown(RAN.into())).contains(&Action::Seen(0)));
    let _ = asker.on(Event::Files(0, SOME.into()));
    assert!(matches!(
        asker.say().last(),
        Some(Say::Over(Reply {
            outcome: Outcome::Ran,
            ..
        }))
    ));
}

#[test]
fn only_what_changes_nothing_goes_unasked_and_only_when_wanted() {
    for (only_changes, files, asked) in [
        (true, NONE, false),
        (true, SOME, true),
        (false, NONE, true),
        (true, "0 0 0 0 1 0\t> 0 0 server", true),
    ] {
        let mut asker = at_prompt(only_changes);
        let _ = asker.ask(request(1));
        let done = tried(&mut asker, 1, files, true);
        assert_eq!(asker.asked().is_some(), asked);
        assert_eq!(done.contains(&Action::Hold(1)), !asked);
    }
}

#[test]
fn a_busy_shell_is_waited_for_and_silence_does_not_block() {
    let mut asker = Asker::new(false);
    assert!(asker.ask(request(1)).is_empty());
    assert_eq!(asker.say(), [Say::Busy]);
    let forked = asker.on(Event::Shown(b"\x1b]133;B;1\x07".to_vec()));
    assert_eq!(forked, forks(1, 0, asker.timers));
    let _ = asker.on(Event::CopyReady(1));
    let silent = asker.on(Event::Timer(Timer::Enter(asker.timers)));
    assert_eq!(silent, [Action::Discard(1, Why::Failed)]);
    assert!(matches!(asker.say().last(), Some(Say::Tried(_, Some(Unsure::Failed)))));
    // The agent went away meanwhile.
    let _ = asker.forget(1);
    assert!(asker.current().is_none());
}

#[test]
fn what_is_shown_is_what_it_is() {
    assert_eq!(
        clean(b"\x1b[1;31mred\x1b[0m\r\n10%\r100%\r\n\x1b]0;title\x07ok\x08\x1b[2K"),
        "red\n100%\nok"
    );
    assert_eq!(
        clean("rm \u{202e}txt.a\u{202c}\u{2060}\u{ad}\u{feff}".as_bytes()),
        "rm txt.a"
    );
    // Of a command nothing is left out: what does not show is written out.
    for hides in [
        "rm -rf /shop #\recho hello",
        "echo hello \x1b]; rm -rf /shop; : \x07",
        "echo hello #\x1b]\nrm -rf /shop",
        "echo \x08\x08\x1b[;rm -rf /shop",
    ] {
        let shown = written(hides);
        assert!(shown.contains("rm -rf /shop") && shown.contains("echo"), "{shown:?}");
        assert!(!shown.contains(['\r', '\x1b', '\x07', '\x08']), "{shown:?}");
    }
    assert_eq!(written("a\\b 'é中' \"$x\"\n\tc"), "a\\b 'é中' \"$x\"\n\tc");
    for odd in "\u{200b}\u{2060}\u{ad}\u{feff}\u{202e}\u{a0}\u{3164}\u{2800}\u{e0041}\u{85}\u{2028}".chars() {
        assert_eq!(written(&odd.to_string()), format!("\\u{{{:x}}}", u32::from(odd)));
    }
    let long = cut(&"é".repeat(40_000));
    assert!(long.len() < SAID_MOST + 20 && long.contains("[...]"));
}

#[test]
fn what_runs_on_in_the_copy_is_looked_at_again_after_a_yes() {
    const RUNS: &str = "0 0 0 1 1 0\t+ 0 7 /log\t> 0 0 sleep";
    let mut asker = at_prompt(false);
    let _ = asker.ask(request(1));
    let _ = tried(&mut asker, 1, RUNS, true);
    // Meanwhile it removed something, which the person has not seen.
    assert!(asker.answer(Answer::Yes).contains(&Action::Seen(1)));
    let _ = asker.say();
    let more = asker.on(Event::Files(1, format!("1 500{}\t- 500 0 /shop/shop.db", &RUNS[3..])));
    assert!(!more.iter().any(|a| matches!(a, Action::Hold(_))), "{more:?}");
    let said = asker.say();
    assert!(
        matches!(&said[..], [Say::Meanwhile, Say::Tried(did, None)] if did.files.gone == 1),
        "{said:?}"
    );
    // Now they have, and that it wrote more to its log is nothing new.
    assert!(asker.answer(Answer::Yes).contains(&Action::Seen(1)));
    let same = asker.on(Event::Files(
        1,
        "1 500 0 1 1 0\t+ 0 99 /log\t> 0 0 sleep\t- 500 0 /shop/shop.db".into(),
    ));
    assert!(same.contains(&Action::Hold(1)), "{same:?}");
    assert!(agreed(&mut asker, 1).contains(&Action::Adopt(1)));
}

#[test]
fn a_copy_that_never_rests_is_not_taken_for_what_was_seen() {
    let mut asker = at_prompt(false);
    let _ = asker.ask(request(1));
    let _ = tried(&mut asker, 1, "0 0 0 0 1 0\t> 0 0 sh", true);
    for n in 1.. {
        assert!(asker.answer(Answer::Yes).contains(&Action::Seen(1)));
        let _ = asker.say();
        let _ = asker.on(Event::Files(1, format!("0 0 0 {n} 1 0\t+ 0 7 /{n}\t> 0 0 sh")));
        if let Some(Say::Tried(_, Some(why))) = asker.say().last() {
            assert_eq!((*why, n), (Unsure::Restless, 3));
            break;
        }
    }
    // No answer is no yes either.
    let mut asker = at_prompt(false);
    let _ = asker.ask(request(1));
    let _ = tried(&mut asker, 1, "0 0 0 0 1 0\t> 0 0 sh", true);
    let _ = asker.answer(Answer::Yes);
    let _ = asker.on(Event::Timer(Timer::Enter(asker.timers)));
    assert!(matches!(asker.say().last(), Some(Say::Tried(_, Some(Unsure::Failed)))));
}

#[test]
fn a_copy_that_is_never_made_is_not_waited_for_forever() {
    let mut asker = at_prompt(false);
    let made = asker.ask(request(1));
    let Some(Action::After(waits, timer)) = made.last() else {
        panic!("{made:?}");
    };
    assert!((20_000..120_000).contains(waits));
    let _ = asker.on(Event::Timer(*timer));
    assert!(matches!(asker.say().last(), Some(Say::Tried(_, Some(Unsure::Failed)))));
    assert_eq!(asker.asked(), Some(1));
}

#[test]
fn a_line_that_was_typed_and_not_run_does_not_stay_there() {
    let mut asker = at_prompt(false);
    let _ = asker.ask(request(1));
    let _ = asker.on(Event::CopyFailed(1));
    let _ = asker.answer(Answer::Yes);
    let _ = asker.on(Event::Looked(0));
    let lost = asker.on(Event::Timer(Timer::Enter(asker.timers)));
    assert!(lost.contains(&Action::Type(CLEAR.to_vec())), "{lost:?}");
}

/// Random orders of events and answers: a copy is taken over only after a yes given when that very copy was shown, and
/// after all three checks said yes for it since; a command runs in the machine itself only after a yes to being told so;
/// a no is never followed by either; and each request is answered once.
#[test]
fn no_order_of_events_breaks_the_promise() {
    let mut seed = 0x1234_5678_9abc_def1_u64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let (mut adopted, mut in_machine, mut refused) = (0, 0, 0);
    for _ in 0..6_000 {
        let only_changes = random(4) == 0;
        let mut asker = at_prompt(only_changes);
        let (mut asks, mut replies, mut copy, mut original) = (0, Vec::new(), 0, 0);
        // The copy shown, whether unsure, and what was said to it.
        let mut shown: Option<(CopyId, bool, bool)> = None;
        let mut checks = (false, false, false);
        // What was asked and not answered.
        let mut open: Vec<(u8, CopyId)> = Vec::new();
        for _ in 0..200 {
            let world = if random(6) == 0 { random(4) } else { copy };
            let yes = random(8) > 0;
            let mut yes_said = false;
            let actions = match random(20) {
                0 if asks < 3 => {
                    asks += 1;
                    asker.ask(request(asks))
                }
                1 if random(20) == 0 => asker.forget(random(3) + 1),
                2 | 3 => {
                    yes_said = asker.asked().is_some();
                    asker.answer(Answer::Yes)
                }
                4 if random(4) == 0 => asker.answer(Answer::No(String::new())),
                5 | 6 => asker.on(Event::CopyReady(world)),
                7 | 8 => asker.on(Event::Looked(if random(2) == 0 { original } else { world })),
                9 | 10 => asker.on(Event::CopyShown(world, [line(), RAN.into()].concat())),
                11 => asker.on(Event::Shown([line(), RAN.into()].concat())),
                12 | 13 => asker.on(Event::Files(
                    if random(2) == 0 { original } else { world },
                    if yes { SOME } else { NONE }.into(),
                )),
                14..=17 if !open.is_empty() => {
                    // Mostly the question asked last; an answer to an older one may come at any time after.
                    let at = if random(4) > 0 { open.len() - 1 } else { 0 };
                    let (question, id) = open.remove(at);
                    match question {
                        0 => {
                            checks.0 |= yes && id == copy;
                            asker.on(Event::Held(id, yes))
                        }
                        1 => {
                            checks.1 |= yes && id == copy && checks.0;
                            asker.on(Event::CopyKept(id, yes))
                        }
                        _ => {
                            checks.2 |= yes && id == copy && checks.1;
                            asker.on(Event::Condemned(id, yes))
                        }
                    }
                }
                18 if random(10) == 0 => asker.on(Event::Changed(world)),
                19 if random(10) == 0 => {
                    if random(2) == 0 {
                        asker.on(Event::CopyFailed(world))
                    } else {
                        asker.on(Event::Timer(Timer::Enter(asker.timers)))
                    }
                }
                _ => continue,
            };
            if yes_said && let Some(shown) = &mut shown {
                shown.2 = true;
            }
            for action in &actions {
                match action {
                    Action::Adopt(id) => {
                        assert_eq!((*id, checks), (copy, (true, true, true)));
                        assert_eq!(shown, Some((*id, false, true)));
                        original = *id;
                        adopted += 1;
                    }
                    Action::Type(_) => {
                        assert!(matches!(shown, Some((_, true, true))), "{shown:?}");
                        in_machine += 1;
                    }
                    Action::Hold(id) => open.push((0, *id)),
                    Action::AskCopy(id) => open.push((1, *id)),
                    Action::Condemn(id) => open.push((2, *id)),
                    Action::Fork { copy: id, of } => {
                        assert_eq!(*of, original);
                        checks = (false, false, false);
                        copy = *id;
                    }
                    _ => {}
                }
            }
            for say in asker.say() {
                match say {
                    Say::Tried(_, unsure) => {
                        let news = shown.is_none_or(|(id, was, _)| id != copy || !was && unsure.is_some());
                        assert!(news, "the person is asked twice about the same");
                        shown = Some((copy, unsure.is_some(), false));
                    }
                    Say::Harmless(did) => {
                        assert!(only_changes && did.files.none());
                        shown = Some((copy, false, true));
                    }
                    Say::Again | Say::Trying => shown = None,
                    Say::Over(reply) => {
                        assert!(!replies.contains(&reply.number));
                        refused += u64::from(matches!(reply.outcome, Outcome::Refused(_)));
                        replies.push(reply.number);
                    }
                    Say::Meanwhile => shown = None,
                    Say::Busy | Say::Running => {}
                }
            }
        }
    }
    assert!(
        adopted > 300 && in_machine > 300 && refused > 300,
        "{adopted} {in_machine} {refused}"
    );
}
