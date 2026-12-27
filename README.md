# Already

A terminal for [virtax](https://github.com/boxd-sh/virtax) machines that has often run your next command before you
press Enter.

At each prompt it guesses what you will type, makes a copy of the whole running machine, and runs the guess there. When
you press Enter and the guess was right, your terminal goes on in the copy, where the command has already run: the same
shell with the same variables, jobs and files, and the result on the screen. When the guess was wrong, or anything in
your machine changed in the meantime, the copy is thrown away and the command runs as in any terminal.

Because it is the machine that is copied, it works for commands that *change* things: a migration, a build, a restart.

![The same work in a plain terminal and with Already](demo/already.gif)

The keys and pauses are scripted (`demo/record.py`) and the same on both sides; machine, database and times are real.
Watch `migrate.py`. How much is won depends on how long the person thinks: here 6 s before each migration.

## Two promises

1. **Nothing is lost.** What you typed and what was on the screen carry over the switch.
2. **An outdated copy is never used.** On Enter every process of your machine is stopped, and it is compared with how it
   was when the copy was made. Only then does the terminal move. A copy cannot reach the network; one that tried is not used.

How both work is in [docs/PLAN.md](docs/PLAN.md).

## Run it

You need a virtax cluster and a running machine with bash in it. `tests/cluster.sh` makes one of a spare Linux host.

    cargo build --release -p already
    cargo build --release --target x86_64-unknown-linux-musl -p already-agent
    export VIRTAX_API=... VIRTAX_API_KEY=...
    target/release/already MACHINE --agent target/x86_64-unknown-linux-musl/release/already-agent

After a switch the session goes on in a copy. The machine you named is stopped and kept, never removed. Give the same
name again to come back to the session.

## What it does not do

- **A copy is not free.** Machines share their memory after one is made, and the first write to each page of 4 KiB is
  slow: on our test machines (GitHub's, themselves virtual) the first 100 MB written after a switch took 0.5 s and not
  0.1 s. So a copy is made only for a guess that took 0.3 s or more last time and is right at least half the time.
- A command runs slower in the copy than it would have in your machine. Press Enter before it is done, and you wait for
  what is left.
- It guesses one command, the one that followed the last one before. It guesses nothing it has not seen in the session.
- A guess that needs the network runs only when you press Enter.
- A command that asks for the time gives the time it was run ahead.
- After a switch the machine has another identity and another address, and connections from outside are gone. Whatever
  is sent to the old machine through the virtax API during a switch does not reach the new one.
- A program that only changes its own memory does not count as a change; the copy goes on with that program as it was
  when the copy was made.
- Killed (not left), it leaves the copy it was working with; those are labelled `already=copy`. So is the machine a
  session goes on in: look before removing.
- One disk, bash, x86-64.

## Tests

`cargo test -p already-core`, `tests/shell_test.py`, `tests/agent_test.py`, and `tests/e2e_test.py` on a real cluster; see
[the workflow](.github/workflows/already.yml).

## What came before

Running ahead of the user is old: Speculator (2005) did it in the kernel. In this hackathon, MITOSIS runs predicted
requests to a service in copies of its machine. Already does it for the terminal a person types in.

Made for the virtax Holiday Hackathon; everything here was written during it.
