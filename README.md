# Already

**An undo button you press before the command runs.** Already runs it in a copy of your live
[virtax](https://github.com/boxd-sh/virtax) machine first, and shows you what it did there. Say yes, and the copy becomes your
machine, some 15 ms later. Say no, and nothing happened.

### [▶ Try it in your browser](https://modemola.github.io/Virtax/site/): say yes or no to a recorded AI agent

<a href="https://modemola.github.io/Virtax/site/"><img src="demo/page.gif" width="390" alt="An AI agent asks to clean up old build files. In the copy its command removes 5,138 files. You say no, and nothing happened."></a>

It works for [an AI agent's commands](#for-an-ai-agent-see-what-it-did-before-you-say-yes) and for
[your own typing](#for-your-own-typing-done-before-you-press-enter).

## What is new here

Everything in this repository was written during the hackathon, from 26 December on. What we have not found elsewhere:

- **The copy becomes the machine.** A command runs once, in a copy of the running machine, and on a yes the copy takes over: your
  terminal, its shell, its name and its network move, some 15 ms later. Nothing is run again.
- **It proves that nothing changed before it does so.** Every process is stopped and compared with how it was when the copy was
  made; otherwise the copy is thrown away.
- **Copies of copies**, up to three commands ahead, and a way round the 64 layers a machine's memory may have.

It is some 1,000 lines of Rust in the machine, more beside you, and [tests that kill it halfway](#two-promises).
[What we learned about virtax](#what-we-learned-about-virtax) may be of use to who builds it.

## How it works

![Your running machine is copied and the command runs in the copy. On a yes your machine is held still and compared; if nothing changed, your terminal, name and network move to the copy.](docs/how.svg)

A sandbox tells you what a command did somewhere else, and then you run it again for real. Here it runs once: the machine it ran
in, with its shell, programs, memory and files, is the one you go on with.

## For an AI agent: see what it did before you say yes

An agent asks whether it may run a command, and you decide by reading it. This one, from a real model asked to clean up old
build files, looks harmless:

    ● Agent: Clean up old build files using clean.sh.
      wants to run  cd /shop && ./clean.sh
      ✗ it ran and failed in a copy, 1.1 s (your machine is as it was)
      - removes 5138 files, 142.9 MB: /shop/shop.db, /usr/local/lib/libpython3.12.so.1.0, ...
      │ (what it wrote)
      keep it? [y/n]

`already ask MACHINE` runs each command in a copy of the machine while you read, and shows what it did there: what it wrote, the
files it made, changed and removed, the programs it ended or left running. **Yes** makes that copy the machine, some 10 to
20 ms later. **No** leaves nothing of it, and tells the agent what its command would have done, and why you said no.

    already ask shop                              # you, in a terminal
    claude mcp add shop -- already mcp shop       # your agent: any that speaks MCP; this is Claude Code

- The agent's side has no key to your cluster. All it can do is ask.
- A yes is to what you saw. If the machine changed since, it is not used: the command is tried anew, and you are asked again.
- A command that needs the network cannot be tried in a copy. You are told so, and yes runs it in the machine itself.
- `--only-changes` asks only about commands that changed something in the copy, tried the network, or left a program running.
  The agent then reads whatever it likes in the machine unasked.
- What it finds is files and processes. What a program does only in its own memory, a database server for one, it does not show.

![The whole recorded session, the agent on the left and you on the right](demo/agent.gif)

`demo/agent.py` is that session: a small open model (Qwen3), free to choose its commands, in a shop whose `clean.sh` has a trap
in it, made like [a real one](https://github.com/ValveSoftware/steam-for-linux/issues/3671). The person in it is scripted.

We first tried to guess an agent's next command, as Already does a person's. On some 530 public sessions of coding agents that
would have saved 0 to 3% of the waiting: they hardly ever give the same command twice (`docs/PLAN.md`).

## For your own typing: done before you press Enter

    shop# python3 migrate.py  ✓ 6.3 s
          migrated 1000000 orders, vat total 32850918.27

All of that is in grey: you have typed nothing yet. The right arrow takes it, Enter runs it, and it has already run.

At each prompt it guesses what you will type, makes a copy of the whole running machine, and runs the guess there. When
you press Enter and the guess was right, your terminal goes on in the copy, where the command has already run: the same
shell with the same variables, jobs and files, and the result on the screen. When the guess was wrong, or anything in
your machine changed in the meantime, the copy is thrown away and the command runs as in any terminal.

Because it is the machine that is copied, it works for commands that *change* things: a migration, a build, a restart.
And it goes on from there: the copy is itself copied and the command after it runs in that one, up to three ahead.

![The same work in a plain terminal and with Already](demo/already.gif)

## Run it on your cluster

You need a virtax cluster, and `vx` and Already on the computer in front of you: Linux on x86-64 or arm64, or a Mac with Apple
silicon. A spare host becomes a cluster of one with `tests/cluster.sh`, which is how our tests make theirs. All of them
pass on virtax 0.1.28.

    curl -fsSL https://raw.githubusercontent.com/Modemola/Virtax/main/install.sh | sh
    export VIRTAX_API=... VIRTAX_API_KEY=...
    git clone https://github.com/Modemola/Virtax && Virtax/demo/try.sh

`try.sh` makes a machine with a small shop database, opens Already in it, and removes all of it when you leave. Wait a few
seconds at the first prompt. For a machine of your own that runs and has bash: `already MACHINE`.

After a switch the session goes on in a copy. The machine you named is stopped and kept, never removed. Give the same
name again to come back to the session.

To build it: `cargo build --release --target x86_64-unknown-linux-musl -p already-agent`, then the same with `-p already` and
`ALREADY_AGENT` set to the path of the first. For arm64 machines there is `ALREADY_AGENT_ARM64`;
[the workflow](.github/workflows/build.yml) builds all of it.

## What it is worth

Whole sessions of work, about 20 commands each, on machines of GitHub's (`measure/sessions.py`). Nothing is known at the start,
guesses go wrong, and all waiting counts, also what copies cost. The scripts and pauses are ours: a person's vary the same
way, but yours are not these.

| | waited in a plain terminal | with Already, over twelve runs, each on a machine of its own |
|---|---|---|
| change code, run its tests | 4.8 to 8.8 s | **49 to 53% less** |
| change C, build it, run it | 18 to 30 s | **22 to 28% less** |
| try a database migration until it is right | 35 to 50 s | **19 to 43% less** |
| look around, hardly anything twice | 15 to 18 s | 4% less to 3% more over four runs: noise, no copy was made |

The recording of the two terminals is the kindest case, three commands given one right after the other after a pause of 12 s. Over twelve
runs, two rounds of it took 17.8 to 24.1 s of waiting plainly, 16.4 to 20.6 s with one step ahead, and 7.7 to 13.3 s
with three.

These are machines within GitHub's machines, where a copy costs far more than on a server of your own: see below.

## Two promises

1. **Nothing is lost.** What you typed and what was on the screen carry over the switch.
2. **An outdated copy is never used.** On Enter every process of your machine is stopped, and it is compared with how it
   was when the copy was made. Only when it says it was held still all along does the terminal move. A copy cannot reach the network; one that tried is not
   used, and what it said is not shown.

How both work is in [docs/PLAN.md](docs/PLAN.md). In the tests something writes a file at about the moment of Enter, from
150 ms before it to 190 ms after: every write that was seen was kept. And Already is killed at nine steps of making a copy
and of a switch, and at six moments around Enter: each time the command had run once or not at all, the shell went on,
and the next start cleared what was left. If all of it is killed for good, copies stay until then: `vx machine list`
shows them, with `-already-` in their names.

## What it uses of virtax

virtax's roadmap plans [Apps](https://virtax.dev/roadmap/): higher abstractions on the same compute layer, AI sandboxes among them.
Already is a tool of that kind. It is not installed in the cluster: it runs beside you, reaches virtax only through the public
Rust SDK, and uses:

- **Points of a running machine**, some 0.2 s each here. A copy is started before the point's memory is saved to the pool:
  virtax allows that on the same worker, and it saves seconds.
- **Commands the machine keeps**: the shell and the agent live in the machine's memory, so a copy has them too, and Already
  joins the copy's own.
- **Egress for each net**: a copy starts with none, and gets the original's with the switch, and its names on the network.
- **Labels**, to find what a killed Already left behind, and where a session went on.

## What we learned about virtax

Making and throwing away a copy for nearly every command, thousands of times in our tests on 0.1.22, showed these. Each has its answer
in the code.

- **A copy need not wait for its point.** A point is ready once its memory is in the pool, seconds after much was written. On the same
  worker a machine starts from it before that.
- **Copies of copies run into a wall at 64.** Each capture adds a layer to the memory of the machine and of the copy. Virtax merges
  them, but only those no other machine shares, and a chain of copies always shares them. After some 80 commands captures failed for
  good. Only the worker's log said why; to a client the point just never got ready. Already counts, and lets the machine be the only
  one for some seconds in time: 81 commands and 80 requests in a row now go through (`test_c6`, `test_9`).
- **A full pool stops the machine, not the copy.** Copies that are kept hold on to about 150 MiB each. When a pool of 20 GiB was full, the next
  write in the live machine waited, and was still waiting when we gave up. By virtax's docs it waits until there is room again,
  and `vx machine get` says so on its `Waiting for` line; we did not try freeing any. Already looks before each copy and stops
  making them in time.
- **A capture holds the machine still for a moment**, and other calls to it are refused just then (`WrongPhase`). Whoever starts
  while an earlier program's copy is still being made has to ask again.

## What it does not do

- **A copy is not free.** Machines share their memory after one is made, and the first write to each page of 4 KiB leaves
  the machine: 20 to 45 µs each on our test machines, where leaving one costs 6 to 18 times what it costs on the server
  itself (`measure/cost.c`). We have had no server to measure on.
- One thing cost far more than that: a program that rewrites a file the machine has cached. On one machine it took 5.8 s
  before a copy was made and 10.3 s after; on another, with the cache dropped just before the copy, 2.6 s and 3.7 s
  (`measure/slowdown.py`; one run each, and such machines vary). So just before each copy the agent has the kernel forget the
  larger files that were written to in the session. They are read from disk again when needed.
- Already learns how long each command takes in a copy and otherwise, how much memory it is given, what a page costs on this
  host, and how long you pause, and makes copies only when the whole chain should come sooner. If you never pause, it does
  nothing. If your machine is never at rest, it soon stops trying. It can still be wrong: single commands in the sessions
  above took up to 2.1 s longer than plainly.
- From Enter to the result it is mostly 10 to 40 ms here. While the copy for the next step is being made it is longer: 101 ms in
  the middle of 60, and 0.6 s at most. A computer that is very busy can take longer still: 1.8 s at most in 54.
- It guesses what followed the last command or two before, from what it saw and from the shell's own history. What it
  learned is kept in `~/.local/state/already`, for you alone to read; a command begun with a space is not kept.
- **A command that needs the network runs when you press Enter**, not before. We tried to hold one at the network until then:
  a name lookup in a sealed copy fails at once, and a paused machine's timeouts go on, so it could fail where the plain
  command would not.
- A command that asks for the time gives the time it was run ahead.
- After a switch the machine has another identity and another address, and connections from outside are gone. Whatever
  is sent to the old machine through the virtax API during a switch does not reach the new one.
- A program that only changes its own memory does not count as a change; the copy goes on with that program as it was
  when the copy was made.
- A program that writes to a file in memory (`/dev/shm`, a tmpfs) through a mapping, to a page it had written before, is not
  seen to have changed it. On a disk it is.
- After about 40 copies the machine is left alone for some seconds before the next: Virtax holds at most 64 layers of a
  machine's memory, each copy adds one, and it puts them together only while no copy shares them.
- Each copy that was kept holds some of the cluster's storage, about 150 MiB in our test (8 GiB after 53), and we have not seen it given back. Already makes none any more when that would leave less than
  2 GiB free (`ALREADY_ROOM`, in GiB), and says so: a machine whose storage runs out waits at its next write.
- Each step ahead is a machine that runs, up to three at once; `ALREADY_STEPS=1` keeps it to one.
- One disk, and bash. Whole sessions were only run on x86-64 clusters. For arm64 and Macs the program and its tests without a cluster
  run on such computers, but we had no arm64 host with KVM to try a session on.

## Tests

`cargo test -p already-core`, `tests/shell_test.py`, `tests/agent_test.py`, `tests/mcp_test.py` (with the official MCP client), and on
a real cluster `tests/e2e_test.py`, `tests/ask_test.py`, `tests/try_test.py` and `tests/soak_test.py`, a bot that uses it at random
for eight minutes. [The workflow](.github/workflows/already.yml) runs all of them whenever the program changes. The demo page has
`tests/site_test.js` and `tests/site_soak.js`, five more bots, run by [its own](.github/workflows/site.yml).

## What came before

Running ahead of the user is old: Speculator (2005) did it in the kernel. In this hackathon, MITOSIS runs predicted
requests to a service in copies of its machine. Already does it for the terminal a person types in.

Made for the virtax Holiday Hackathon, all of it during the hackathon. Apache 2.0.
