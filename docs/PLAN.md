# Already: plan for the switch and the safety check

Already runs your next command in a copy of your machine before you ask for it. When you press Enter on that very
command, your terminal goes on inside the copy, where it has already run. This plan covers the two parts that decide
whether the idea holds: **the switch** and **the safety check**.

## The two promises

1. **Nothing is lost.** After a switch the screen, folder, variables, background jobs and running programs are what they
   would have been had the command run here.
2. **A stale copy is never used.** If the original did anything of its own after the copy was made, or the copy tried
   to reach the outside, the copy is thrown away and the command runs normally.

When in doubt, Already runs the command normally. A wrong "no" costs time; a wrong "yes" would cost trust.

## How the switch works

- Virtax keeps a named terminal in the machine's own memory, so a copy has the same terminal, shell and history.
- The shell marks each prompt, and answers a private key with the line being edited. On Enter, Already sends that key
  first, to learn what the line really is after any editing, completion or history search.
- Answering the key clears the line in both terminals. That gives a point where both screens are the same: show the
  original up to its answer, and the copy from its own answer on.

## How the safety check works

An agent in the machine takes a baseline before the copy is made. On Enter it freezes the original's processes and
then compares, so nothing can change between the check and the switch:

| Seen | How |
|---|---|
| Files made, changed, moved or removed | inotify on every directory |
| Processes that wrote anything, started or ended | `/proc/*/io`, `/proc/*/stat` |
| Traffic with the outside | `/proc/net/dev` |

The copy starts with no way out, and one that tried to reach the outside is not used.

## Several steps ahead

Copies form a chain: each is made of the one before, once its command has ended. An Enter moves the person to the first
link, and the rest of the chain stands, since it was made of that very machine. Both promises are kept at every link: the
machine a copy was made of is watched from then on, whether the person is in it yet or not, and whatever makes a copy
useless makes all after it so.

## Pieces, each with its tests

1. `core`: marks in the terminal's output, guessing, and every decision, without any I/O. Unit tests, and random orders
   of events checked against the promises.
2. `agent`: the static program in the machine. Tested on real processes and files.
3. `shell`: the bash hooks. Tested by switching between two real shells and comparing screens.
4. `already`: the terminal, joined to Virtax.
5. End to end on a real Virtax cluster: right and wrong guesses, and each reason to refuse a copy.

## Not in this part

Holding a guessed command at the network until Enter (it is thrown away for now), guessing two
different commands at once, and shells other than bash.

## What comes next, in this order

| Day | What | Done when |
|---|---|---|
| 28 Dec | **Know the person from the start.** Read the shell's own history, and keep what was learned (order, times, pauses) from one session to the next. | The first command of a new session can be guessed |
| 28 Dec | **Realistic sessions.** Several kinds of work with natural pauses and wrong guesses, against a plain terminal. All waiting counts, also what copies cost. | A total for each kind, also where it loses. It decides whom this is for: people, or coding agents |
| 29 Dec | **Show the guess.** At the prompt, in grey: the command, whether it is done, how it ended and its last line. One key takes it; any other key and it is gone. | Tested on a cluster, and the screen is never left wrong |
| 29 Dec | A first hand-in, to be safe | Handed in |
| 30 Dec | **Easy to try, hard to break.** Built programs to download, one command that runs the demo, and copies left by a killed program cleared at the next start. The names a machine is found by on its network go with the switch. | It works on a clean host by the README alone; kill tests pass |
| 31 Dec | **One large piece, chosen by the sessions of 28 Dec:** hold a guess at the network until Enter, or a way in for coding agents. | It has its end-to-end tests by the end of the day, or it is left out |
| 1 Jan | Measurements on a real server if there is one, README, video, second hand-in | Handed in |
| 2 Jan | Fixes only, last hand-in well before 22:59 UTC | Handed in |

Left out unless time is left: sharing memory in larger pieces in the Virtax kernel module, and going back to the machine
as it was before a command.
