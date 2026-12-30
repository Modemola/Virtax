"""A bot that uses Already at random for some minutes on a real cluster, as a person in the terminal and as an agent with its
person. Each command it gives leaves a line in a ledger in the machine: in the end that says that each ran once, in order,
and that nothing was lost. Meanwhile the program must not take ever more memory, files, threads or machines.

    ALREADY=... AGENT=... DISK=dsk_... MINUTES=8 SEED=1 python3 tests/soak_test.py -k typing
"""
import fcntl, json, os, random, re, signal, socket, struct, subprocess, termios, time, unittest

import e2e_test
from ask_test import Agent, Pane
from e2e_test import Terminal, vx

MINUTES = float(os.environ.get("MINUTES", 3))
SEED = int(os.environ.get("SEED", time.time() % 100000))
# `a` and `c` take long enough to be worth running ahead.
WORK = ("cd /root; touch ledger; n=0; did() { n=$((n+1)); echo $1 $n >> /root/ledger; printf '\\ndid %s %s.\\n' $1 $n; }; "
        "a() { sleep 0.9; did a; }; b() { did b; }; c() { sleep 0.6; did c; }")
WATCH = ("for p in /proc/[0-9]*; do read c < $p/comm; [ \"$c\" = agent ] && grep VmRSS $p/status && ls $p/fd | wc -l; done 2>/dev/null; echo; cat /root/ledger")


def whats_wrong(machine, pid):
    """When it hangs: whether the machine answers past Already, and how the cluster is."""
    for words in (f"cd /proc/{pid}/task; for t in *; do echo $t $(cat $t/comm $t/wchan; grep State $t/status); done; ss -tnp | grep already", f"timeout 15 vx machine show {machine}", f"timeout 15 vx machine exec {machine} -- sh -c 'cat /proc/loadavg; ps -ef 2>/dev/null || ls /proc'", "vx machine list", "vx point list", "vx disk list",
                  "df -h / /var/lib/virtax", "sudo du -sh /var/lib/virtax", "free -m", "sudo dmesg | tail -25", "systemctl list-units 'virtax*' --no-pager --no-legend",
                  "sudo journalctl --no-pager -n 150 -o cat -u 'virtax*'"):
        done = subprocess.run(["bash", "-c", words], capture_output=True, text=True, errors="replace")
        print(f"--- {words} ({done.returncode})\n{(done.stdout + done.stderr)[-9000:]}", flush=True)


def takes(pid):
    """What a program takes: kB of memory, open files, threads."""
    status = open(f"/proc/{pid}/status").read()
    return int(re.search(r"VmRSS:\s+(\d+)", status)[1]), len(os.listdir(f"/proc/{pid}/fd")), int(re.search(r"Threads:\s+(\d+)", status)[1])


class Test(unittest.TestCase):
    def setUp(self):
        print(f"seed {SEED}, {MINUTES} minutes", flush=True)
        self.random = random.Random(SEED); self.done = {}; self.acts = []; self.seen = []; self.inside = []; self.most = 0
        self.base = e2e_test.Test("test_1_right_guesses_one_after_another"); self.base._testMethodName = self._testMethodName
        self.base.setUp(); self.machine, self.state = self.base.machine, self.base.state

    def tearDown(self):
        print("did:", ", ".join(f"{k} {v}" for k, v in sorted(self.done.items())))
        print("the program, kB/files/threads:", *("/".join(map(str, it)) for it in self.seen))
        print("in the machine, kB/files:", *("/".join(map(str, it)) for it in self.inside), "\nmost copies at once:", self.most, flush=True)
        self.base.tearDown()

    def now(self):
        return self.base.now() if os.path.exists(f"{self.state}/already/{self.machine}") else self.machine

    def look(self, given, pid):
        """The ledger against what was given, from outside, and what everything takes."""
        said = vx("machine", "exec", self.now(), "--", "sh", "-c", WATCH).replace("\r", "")
        watch, ledger = said.split("\n\n", 1) if "\n\n" in said else (said, "")
        self.assertEqual(ledger.split("\n")[:-1], given)
        kept = re.findall(r"VmRSS:\s+(\d+) kB\n(\d+)", watch)
        self.assertTrue(kept, "the agent is gone"); self.inside.append((sum(int(it[0]) for it in kept), sum(int(it[1]) for it in kept)))
        self.seen.append(takes(pid)); self.most = max(self.most, len(self.base.made()["machine"]))
        # The one the session is in, three ahead, and those that are being made or cleared away.
        self.assertLess(self.most, 14, "machines pile up")

    def steady(self):
        """What is taken late is not more than what was taken early, but for a little."""
        for kind, all_, spare in ("the program", self.seen, (6000, 8, 4)), ("the agent", self.inside, (3000, 4)):
            half = len(all_) // 2
            if half < 3: continue
            for early, late, more in zip(zip(*all_[1:half]), zip(*all_[half:]), spare):
                self.assertLessEqual(min(late), max(early) + more, f"{kind} takes ever more: {all_}")

    def test_typing(self):
        rnd, begun = self.random, time.monotonic(); end = begun + MINUTES * 60
        self.base.terminal = t = Terminal(self.machine, self.state, show=True)
        t.until("133;B;1\x07", 30); t.run(WORK)
        given, files, cycle, last = [], {}, 0, None
        prompt = lambda: (t.until("133;B;", 40), t.until("\x07"))
        def gives(name):
            nonlocal last
            given.append(f"{name} {len(given) + 1}"); last = name
            t.until(f"\r\ndid {given[-1]}.", 40)  # what is typed ahead may stand before the line's end
        def think(most): t.read_quiet(rnd.uniform(0, most))
        def next_():
            nonlocal cycle
            cycle += 1; return "abc"[(cycle - 1) % 3]
        def right():
            name = next_(); think(3.5); t.type(name + "\r"); gives(name); prompt()
        def slowly():
            name = next_(); think(1); t.type(name); think(0.4); t.type("x"); think(0.2); t.type("\x7f"); think(0.3); t.type("\r"); gives(name); prompt()
        def at_once():
            names = [next_() for _ in range(rnd.randint(2, 4))]; think(2); t.type("".join(name + "\r" for name in names))
            for name in names: gives(name); prompt()
        def wrong():
            think(2); t.type("b\r"); gives("b"); prompt()
        def arrow():
            nonlocal cycle
            think(4); t.type("\x1b[C"); t.read_quiet(0.4); t.seen, until = len(t.wrote), time.monotonic() + 40; t.type("\r")
            while b"133;B;" not in t.wrote[t.seen:]:
                self.assertLess(time.monotonic(), until, "no prompt"); t.read_quiet(0.3)
                if t.wrote.endswith(b"> "): t.type("two'\r")  # what was guessed is the first half of open_line
            prompt(); t.read_quiet(0.2)
            n = int(t.say("$n")); self.assertIn(n, (len(given), len(given) + 1))
            if n > len(given):
                line = vx("machine", "exec", self.now(), "--", "tail", "-1", "/root/ledger").strip()
                self.assertRegex(line, f"^[abc] {n}$"); given.append(line); cycle = "abc".index(line[0]) + 1
        def again():
            if last: think(1); t.run("true"); t.type("\x1b[A\x1b[A"); t.read_quiet(0.3); t.type("\x15"); t.read_quiet(0.2); t.type(last + "\r"); gives(last); prompt()
        def erased(): t.type(rnd.choice(["a b c", "echo \u00e9\u4e2d", "'open", "/ro\t", "\x12a\x07"])); think(0.8); t.type("\x05\x15"); think(0.3)
        def cancelled(): t.type("rm -rf nothing"); think(0.3); t.seen = len(t.wrote); t.type("\x03"); prompt()  # a resize shows this prompt again: not that one
        def stopped(): t.type("sleep 40\r"); t.until("133;C;"); t.read_quiet(rnd.uniform(0.1, 1)); t.type("\x03"); prompt()
        def open_line(): t.type("echo 'one\r"); t.read_quiet(0.3); t.type("two'\r"); t.until("133;C;"); t.until("one\r\ntwo\r\n"); prompt()
        def paste(): t.type("\x1b[200~: one\n: two\x1b[201~"); t.read_quiet(0.3); t.type("\r"); t.until("133;C;"); prompt()
        def much(): t.type("seq 60000\r"); t.until("\r\n60000\r\n", 40); prompt()
        def job(): t.type(f"(sleep {rnd.uniform(0.2, 2):.1f}; echo x >> /root/noise) &\r"); t.until("133;C;"); prompt()
        def resize():
            rows, columns = rnd.randint(8, 60), rnd.randint(30, 160)
            fcntl.ioctl(t.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0)); os.kill(t.pid, signal.SIGWINCH); t.display.resize(rows, columns); think(0.5)
        def outside():
            name = f"/root/out-{len(files)}"; files[name] = str(rnd.random())
            vx("machine", "fs", "write", self.now(), name, give=files[name].encode())
        acts = [right] * 14 + [slowly] * 3 + [at_once] * 3 + [arrow] * 3 + [wrong, again, erased, erased, cancelled, stopped, open_line, paste, much, job, resize, resize, outside, outside]
        killed, look = False, 0
        try:
            while time.monotonic() < end:
                act = rnd.choice(acts); self.acts.append(act.__name__); self.done[act.__name__] = self.done.get(act.__name__, 0) + 1; act()
                if time.monotonic() > look: self.look(given, t.pid); look = time.monotonic() + max(8, MINUTES * 3)
                # Once, late, the program is killed and started again: the session goes on.
                if not killed and time.monotonic() > begun + MINUTES * 60 * 0.8:
                    killed = True; self.steady(); events = t.events()
                    os.kill(t.pid, signal.SIGKILL); os.waitpid(t.pid, 0)
                    self.base.terminal = t = Terminal(self.machine, self.state, show=True)
                    t.until("133;B;", 30)
                    # All that was written before is shown again first, a long `much` too: what is read must not be of then.
                    while t.read(1.5): self.assertLess(time.monotonic(), begun + MINUTES * 60 + 60, "it never rests")
                    t.type("\x15"); t.read_quiet(0.3); self.look(given, t.pid)
            self.look(given, t.pid)
        except BaseException:
            print("last acts:", t.events()[-12:], "\n" + "\n".join(t.lines())); print("did last:", self.acts[-12:], "\nwrote last:", t.wrote[-700:]); whats_wrong(self.now(), t.pid); raise
        self.assertEqual(t.say("$n"), str(len(given)))
        for name, holds in files.items(): self.assertEqual(vx("machine", "exec", self.now(), "--", "cat", name), holds, f"{name} was lost")
        switches = sum(e["what"] == "switch" for e in events + t.events())
        whys = [e["why"] for e in events + t.events() if e["what"] == "discard"]
        print(f"{len(given)} commands, {switches} had run ahead; thrown away:", {why: whys.count(why) for why in set(whys)}, "left alone", sum(e["what"] == "rest" for e in events + t.events()))
        # A third of the commands take no time and are never run ahead, another third are typed before there is a prompt.
        self.assertGreater(switches, len(given) / 12)
        os.kill(t.pid, signal.SIGTERM)
        while t.read(20): pass
        os.waitpid(t.pid, 0); self.base.terminal = None
        self.base.leaves_nothing(e2e_test.Terminal.__new__(type("Quiet", (), {"read": lambda s, w: time.sleep(w), "events": lambda s: []})))

    def test_asking(self):
        rnd, end = self.random, time.monotonic() + MINUTES * 60
        vx("machine", "exec", self.machine, "--", "sh", "-c", "touch /root/ledger; mkdir -p /shop; seq 5000 > /shop/db")
        self.base.terminal = pane = Pane(self.machine, self.state)
        agents, kept, number, look, noes = [Agent(self.machine, self.state) for _ in range(2)], [], 0, 0, set()
        def did(what): self.done[what] = self.done.get(what, 0) + 1
        def ask():
            nonlocal number
            number += 1; note = f"echo {number} >> /root/ledger"
            kinds = {"plain": note, "slow": f"sleep {rnd.uniform(0.2, 2):.1f}; {note}", "fails": f"{note}; exit {rnd.randint(1, 255)}", "makes": f"mkdir -p /shop/x/$RANDOM; {note}",
                     "removes": f"rm -rf /shop/x; {note}", "much": f"seq 90000; {note}", "odd": f"printf '\\033[2J\\033[31m\\000\\377\u00e9\\r'; {note}", "many": f"for i in $(seq 300); do echo $i > /shop/f$i; done; {note}",
                     "outside": f"python3 -c \"import socket; socket.create_connection(('1.1.1.1', 443), 3)\"; {note}", "job": f"(sleep 3 >/dev/null 2>&1 &); {note}", "moves": f"cd /shop; {note}"}
            kind = rnd.choice(["plain"] * 4 + list(kinds)); did(kind); agent = rnd.choice(agents)
            return agent, agent.run(kinds[kind], rnd.choice(["To see.", "", "\x1b[31mred\nlines" * 9, "\u202eodd"])), number
        try:
            while time.monotonic() < end:
                waits = [ask() for _ in range(rnd.choice([1, 1, 1, 2, 3]))]
                if not rnd.randrange(6): pane.type("".join(rnd.choice("yn q\r\x7f\x1b") for _ in range(6))); did("keys too soon")
                if not rnd.randrange(8): agents[0].process.stdin.write(rnd.choice(["{", "[]\n", "null\n", '{"jsonrpc":"2.0","id":"x","method":"nothing"}\n', "\n"]).rstrip("\n") + "\n"); agents[0].process.stdin.flush(); did("nonsense to the server")
                if not rnd.randrange(8):
                    with socket.socket(socket.AF_UNIX) as raw: raw.connect(f"{self.state}/already/{self.machine}.ask"); raw.sendall(rnd.choice([b"", b"{}\n", b"\xff\xfe\n", b'{"command": 5}\n'])); did("nonsense to the socket")
                if len(waits) > 1 and not rnd.randrange(3):  # the agent takes one back that was not shown yet
                    agent, asked, gone = waits.pop(); agent.tell("notifications/cancelled", requestId=asked); noes.add(gone); did("taken back")
                until = time.monotonic() + 90
                while left := [it for it in waits if it[1] not in it[0].answers]:
                    self.assertLess(time.monotonic(), until, f"no end to {left}")
                    if (at := pane.wrote.find(b"[y/n]", pane.seen)) < 0: pane.read(0.2); continue
                    pane.seen = at + 5; pane.read_quiet(rnd.uniform(0.42, 0.9))
                    if not rnd.randrange(9): vx("machine", "exec", self.now(), "--", "sh", "-c", "echo x >> /shop/other"); did("changed meanwhile")
                    if rnd.random() < 0.6: pane.type("y"); did("yes")
                    else:
                        pane.type("n"); pane.read_quiet(0.15); did("no")
                        if pane.wrote.find(b"should the agent know?", pane.seen) >= 0: pane.type(rnd.choice(["", "why", "yes y n", "no\u00e9\x7f\x7f\x7f\x7f\x7f\x7f"]) + "\r")
                for agent, asked, line in waits:
                    text, failed = agent.said(asked)
                    if not failed: self.assertIn("[exit status", text); kept.append(line)
                    else: self.assertIn("The person said no", text); noes.add(line)
                    del agent.answers[asked]
                if time.monotonic() > look: self.compare(kept, pane.pid); look = time.monotonic() + max(8, MINUTES * 3)
            self.compare(kept, pane.pid)
        except BaseException:
            print("last:", pane.events()[-12:], "\n" + "\n".join(pane.lines())); whats_wrong(self.now(), pane.pid); raise
        self.steady()
        for agent in agents: self.assertLess(takes(agent.process.pid)[0], 40000)
        print(f"{number} commands: {len(kept)} kept, {len(noes)} not")
        os.kill(pane.pid, signal.SIGTERM)
        while pane.read(20): pass
        os.waitpid(pane.pid, 0); self.base.terminal = None
        for agent in agents: agent.process.kill()
        self.base.leaves_nothing(e2e_test.Terminal.__new__(type("Quiet", (), {"read": lambda s, w: time.sleep(w), "events": lambda s: []})))

    def compare(self, kept, pid):
        """With several asked at once their order is the person's side's: each that was kept is there, once, and no other."""
        ledger = vx("machine", "exec", self.now(), "--", "cat", "/root/ledger").split()
        self.assertEqual(sorted(map(int, ledger)), sorted(kept)); self.look(ledger, pid)


if __name__ == "__main__":
    unittest.main(verbosity=1, warnings="ignore")
