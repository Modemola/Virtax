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

## How the session moves

When both checks have said yes, the machine is told never to go on, and answers whether it had been held still until then.
It lets go by itself after 5 s, in case Already is gone; had Already only been slow, a laptop asleep for instance, it would
otherwise leave behind what was done since. That answer in hand, the new place is written down in one step, and that is
the switch. What comes after can be done again: the way out, the names, stopping the machine before it.

An answer is waited for a second. When the line given is known to be the guess, it is waited for as long as the command took,
four seconds at most: while the next copy is made the machine answers slowly (101 ms in the middle of 60 Enters, against
18 ms). On computers kept busy on purpose the slowest of 54 Enters took 10.1 s before this rule, and 1.8 s with it.

Killed before that step, the machine is let go at the next start and the session goes on there. Killed after it, the
session is in the copy, and the next start does what was missing. Should the agent be killed while it holds the machine, a
process of its own lets everything go on.

## Several steps ahead

Copies form a chain: each is made of the one before, once its command has ended. An Enter moves the person to the first
link, and the rest of the chain stands, since it was made of that very machine. Both promises are kept at every link: the
machine a copy was made of is watched from then on, whether the person is in it yet or not, and whatever makes a copy
useless makes all after it so.
- Virtax holds at most 64 layers of a machine's memory, and each copy adds one, to the machine and to the copy. It puts them
  together by itself, but only those no other machine shares, and here the next copy nearly always shares them. So Already
  counts. From 40 on it makes no new copy until the machine has been the only one for 6 seconds, also without the point it was
  started from. The soak test found this: after some 80 copies no more could be made, and Virtax says so only in its own log.
- The machine is held still while it is copied. Who opens a session at that moment waits until it runs again.

## When an agent asks

`core/src/asking.rs` decides, and the rest is shared: the same copy, the same checks, the same way the session moves. The
command is written down in the copy and run by its shell, in a shell of its own. Before and after, the agent in the machine
looks at every file and process. It is shown with its worst first, and with nothing in it that could hide the rest: no colours or
moves of the cursor, no characters that turn the direction of the text. A y counts only once the question has stood for
0.4 s, and a no that was begun stays one.

| Then | What a yes does |
|---|---|
| The copy kept to itself | Compares, holds and moves as an Enter does; if the machine changed, tries again and asks again |
| It tried the network | Runs the command in the machine itself |
| The machine changed three times | The same |
| It could not be tried, or the copy did not survive | The same, and says that it is unseen |

guess that knew every command given before in its session would have saved 0 to 3% of the waiting. 25% was the mark set before.

## Pieces, each with its tests

1. `core`: marks in the terminal's output, guessing, and every decision, without any I/O. Unit tests, and random orders
   of events checked against the promises.
2. `agent`: the static program in the machine. Tested on real processes and files.
3. `shell`: the bash hooks. Tested by switching between two real shells and comparing screens.
4. `already`: the terminal, joined to Virtax.
5. End to end on a real Virtax cluster: right and wrong guesses, and each reason to refuse a copy.

## Not in this part

Guessing two different commands at once, and shells other than bash.

## What comes next

| | What | Done when |
|---|---|---|
| 1 | Measurements on a real server, once there is one | The table in the README has a column for it |
| 2 | A video of three minutes, the README read by someone new to it | Handed in, well before 2 January, 22:59 UTC |

Tried and left out: holding a guess at the network until Enter. Lookups fail at once where nothing may leave, and in a
paused machine a program's own timeouts go on (6.3 s passed for a connection that was to wait 2). Hibernating does stop the
machine's clock, but saves all its memory first. A guess that needed the network is dropped as it ends, is not shown, and
is not tried again for a while.
