"""Already on a real virtax cluster, through a real terminal.

Needs vx, VIRTAX_API, VIRTAX_API_KEY, and DISK: a boot disk made from an image with bash and python3.
    ALREADY=target/release/already DISK=dsk_... python3 tests/e2e_test.py
"""
import fcntl, json, os, pty, re, select, signal, struct, subprocess, tempfile, termios, time, unittest

import pyte

ALREADY, DISK = os.environ["ALREADY"], os.environ["DISK"]


def vx(*words, check=True, give=None):
    end = time.monotonic() + 15
    while True:
        done = subprocess.run(["vx", *words], capture_output=True, input=give, timeout=60)
        # Refused, so not done, while a copy is made just then: whoever wants it asks again.
        if not (check and done.returncode and b"cannot do this in the phase it is in" in done.stderr and time.monotonic() < end):
            break
        time.sleep(0.2)
    if check and done.returncode:
        raise AssertionError(f"vx {words}: {done.stderr.decode()}")
    return done.stdout.decode()


def identity(kind, text):
    return re.search(kind + r"_[0-9a-f]+", text)[0]


# Without AGENT the program uses the one built into it, as a released one does.
AGENT = ["--agent", os.environ["AGENT"]] if "AGENT" in os.environ else []


class Terminal:
    """`already` in a terminal of its own."""

    def __init__(self, machine, state, show=False):
        self.log = tempfile.mktemp()
        self.pid, self.fd = pty.fork()
        if not self.pid:
            os.environ["XDG_STATE_HOME"] = state
            if not show:
                os.environ["ALREADY_HIDE"] = "1"  # so that what is waited for is never the guess
            os.execv(ALREADY, [ALREADY, machine, *AGENT, "--log", self.log])
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        self.wrote, self.seen = b"", 0
        self.display = pyte.Screen(100, 30); self.stream = pyte.ByteStream(self.display)

    def read(self, wait):
        if select.select([self.fd], [], [], max(0, wait))[0]:
            try:
                got = os.read(self.fd, 65536)
            except OSError:
                return False
            self.wrote += got; self.stream.feed(got)
            return True
        return False

    def until(self, what, wait=20):
        """Waits for what comes after all that was waited for before. Answers how long it took."""
        what, began = what.encode(), time.monotonic()
        while (at := self.wrote.find(what, self.seen)) < 0:
            left = began + wait - time.monotonic()
            if left <= 0 or not self.read(left):
                raise AssertionError(f"no {what!r}\nscreen:\n" + "\n".join(self.lines()) + f"\nlog: {self.events()}")
        self.seen = at + len(what)
        return time.monotonic() - began

    def read_quiet(self, wait):
        """Reads for a while; true when no copy was made or began its command meanwhile."""
        before, end = len(self.events()), time.monotonic() + wait
        while time.monotonic() < end:
            self.read(end - time.monotonic())
        return len(self.events()) == before

    def lines(self):
        return [line.rstrip() for line in self.display.display if line.strip()]

    def events(self):
        try:
            return [json.loads(line) for line in open(self.log)]
        except FileNotFoundError:
            return []

    def count(self, what):
        return sum(event["what"] == what for event in self.events())

    def happens(self, what, times, wait=20):
        end = time.monotonic() + wait
        while self.count(what) < times:
            if time.monotonic() > end:
                raise AssertionError(f"no {times}x {what}: {self.events()}\n" + "\n".join(self.lines()))
            self.read(0.02)

    def last_copy(self):
        """What was said last of a copy, but for one that is only to be made once the machine has rested."""
        said = [e for e in self.events() if "copy" in e]
        later = {e["copy"] for e in said if e["what"] == "rest"} - {e["copy"] for e in said if e["what"] not in ("copy", "rest")}
        return [e for e in said if e["copy"] not in later][-1:]

    def ran_ahead(self, needs, wait=20):
        """Waits until the copy made last has run its command for so many seconds."""
        end = time.monotonic() + wait
        while time.monotonic() < end:
            last = self.last_copy()
            if last and last[0]["what"] == "ahead":
                until = time.monotonic() + needs
                while time.monotonic() < until:
                    self.read(until - time.monotonic())
                if self.last_copy() == last:
                    return
            self.read(0.02)
        raise AssertionError(f"no copy ran ahead: {self.events()}")

    def type(self, keys):
        os.write(self.fd, keys.encode())

    def run(self, line, prompt="133;B;", think=0):
        """Gives a command, after so many seconds, and waits for the next prompt. Without time to think there is none to
        run ahead in either, and Already learns that."""
        end = time.monotonic() + think
        while time.monotonic() < end:
            self.read(end - time.monotonic())
        self.type(line + "\r")
        self.until("133;C;"); self.until(prompt); self.until("\x07")

    def say(self, expression):
        """What the shell prints for an expression."""
        self.read_quiet(0.1); self.seen = len(self.wrote)
        self.type(f"echo '<<'{expression}'>>'\r")
        self.until("133;C;"); self.until("<<")
        start = self.seen
        self.until(">>")
        said = self.wrote[start:self.seen - 2].decode()
        self.until("133;B;"); self.until("\x07")
        return said.replace("\r\n", "\n")


# What takes long: it works for about two seconds, counts in the shell's memory, and leaves a line in a file.
SLOW = ("build() { python3 -c 'import time; e=time.time()+2\nwhile time.time()<e: pass'; "
        "n=$((n+1)); echo built $n | tee -a /root/built; }")


class Test(unittest.TestCase):
    def setUp(self):
        self.state = tempfile.mkdtemp()
        disk = identity("dsk", vx("disk", "copy", DISK))
        self.network = identity("net", vx("network", "create", "--name", self._testMethodName[:30].strip("_").replace("_", "-")))
        self.machine = identity("mch", vx("machine", "create", disk, "--name", "e2e", "--cpus", "2", "--memory", "1G",
                                          "--net", f"eth0={self.network}", "--known-as", "eth0=shop", "--", "sleep", "infinity"))
        for _ in range(100):
            if subprocess.run(["vx", "machine", "exec", self.machine, "--", "true"], capture_output=True).returncode == 0:
                break
            time.sleep(0.1)
        self.terminal = None

    def tearDown(self):
        if self.terminal:
            try:
                os.kill(self.terminal.pid, signal.SIGTERM)
                while self.terminal.read(10):
                    pass
                os.waitpid(self.terminal.pid, 0)
            except (OSError, ChildProcessError):
                pass
            said = [e for e in self.terminal.events() if e["what"] in ("switch", "discard", "changed", "copy failed")]
            print(f"\n{self._testMethodName}: " + "; ".join(
                " ".join(str(v) for k, v in e.items() if k != "at_ms") for e in said[:8]), flush=True)
        for line in vx("machine", "list", "--network", self.network, check=False).splitlines():
            if found := re.search(r"mch_[0-9a-f]+", line):
                vx("machine", "stop", found[0], "--force", check=False)
                vx("machine", "remove", found[0], check=False)

    def open(self, build=SLOW):
        """A terminal at a prompt where `build` was the command after `echo edit` before, and so is guessed."""
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("133;B;1\x07", 30)
        t.run("cd /root; secret=$RANDOM$RANDOM; n=0; sleep 1000 & ")
        t.run(build.replace("\n", "\x16\n"))
        t.secret, t.shell = t.say("$secret"), t.say("$$")
        t.run("echo edit"); t.run("build", think=3); t.run("echo edit")
        return t

    def machines(self):
        return re.findall(r"mch_[0-9a-f]+", "\n".join(line.split()[0] for line in vx("machine", "list", "--network", self.network).splitlines()
                                                       if "mch_" in line))

    def now(self):
        return open(f"{self.state}/already/{self.machine}").read()

    def test_1_right_guesses_one_after_another(self):
        t = self.open()
        waited = []
        for number in range(2, 5):
            t.ran_ahead(2.4)
            switches = t.count("switch")
            t.type("build")
            t.read(0.1)
            t.type("\r")
            waited.append(t.until(f"built {number}"))
            t.until("133;B;"); t.until("\x07")
            self.assertEqual(t.count("switch"), switches + 1, t.events())
            t.run("echo edit")
        print("\nEnter to result, a command of 2 s:", ", ".join(f"{w * 1000:.0f} ms" for w in waited))
        self.assertLess(max(waited), 0.5)
        # Each answer is on the screen once.
        self.assertEqual([line for line in t.lines() if line.startswith("built")], [f"built {n}" for n in range(1, 5)])
        # The same shell with the same memory, and each command ran once.
        self.assertEqual(t.say("$secret $$ $n $PWD"), f"{t.secret} {t.shell} 4 /root")
        self.assertEqual(t.say('"$(cat built)"'), "built 1\nbuilt 2\nbuilt 3\nbuilt 4")
        self.assertIn("sleep 1000", t.say('"$(jobs)"'))
        # Where it goes on, and what became of the machine it began in.
        self.assertNotEqual(self.now(), self.machine)
        self.assertIn("stopped", vx("machine", "get", self.machine))
        # The way out is open again.
        reach = "python3 -c \"import socket; socket.create_connection(('1.1.1.1',443),5); print('reached')\""
        self.assertEqual(t.say(f"\"$({reach})\""), "reached")

    def test_a1_the_guess_is_shown_and_one_key_takes_it(self):
        os.environ["ALREADY_STEPS"] = "1"
        self.addCleanup(os.environ.pop, "ALREADY_STEPS")
        self.terminal = t = Terminal(self.machine, self.state, show=True)
        t.until("133;B;1\x07", 30)
        t.run("cd /root; PS1=${PS1//'\\u@\\h:\\w\\$ '/shop% }; n=0")
        t.run(SLOW.replace("\n", "\x16\n"))
        t.run("echo edit"); t.run("build", think=3); t.run("echo edit")
        t.until("built 2")  # and nothing was typed
        t.read_quiet(0.3)
        self.assertRegex(t.lines()[-1], r"^shop% build  \u2713 [\d.]+ s  built 2$")
        self.assertEqual(t.display.cursor.x, len("shop% "))
        t.type("bu"); t.read_quiet(0.3)
        self.assertRegex(t.lines()[-1], r"^shop% build  \u2713 [\d.]+ s  built 2$")
        t.type("x"); t.read_quiet(0.3)
        self.assertEqual(t.lines()[-1], "shop% bux")
        t.type("\x7f"); t.read_quiet(0.3)
        t.type("\x15"); t.read_quiet(0.3)
        self.assertEqual(t.lines()[-1], "shop%")
        t.type("build\r"); t.until("133;C;"); t.until("built 2"); t.until("133;B;")
        t.run("echo edit"); t.until("built 3"); t.read_quiet(0.3)
        t.type("\x1b[C"); t.read_quiet(0.3); t.seen = len(t.wrote); t.type("\r")
        waited = t.until("built 3"); t.until("133;B;"); t.read_quiet(0.3)
        print(f"\ntaken with the arrow, Enter to result: {waited * 1000:.0f} ms")
        self.assertLess(waited, 0.5)
        self.assertEqual(t.count("switch"), 2, t.events())
        self.assertEqual(t.lines()[-4:-1], ["edit", "shop% build", "built 3"])
        self.assertEqual(t.say("$n"), "3")

    def test_a2_the_first_prompt_ever_knows_the_shells_memory(self):
        vx("machine", "fs", "write", self.machine, "/root/slow.py", give=b"import time; time.sleep(1.5); print('was', 'slow')")
        vx("machine", "fs", "write", self.machine, "/root/.bash_history",
           give=b"cd /root\npython3 /root/slow.py\ncd /root\n")
        self.terminal = t = Terminal(self.machine, self.state, show=True)
        t.until("133;B;1\x07", 30)
        t.until("was slow"); t.read_quiet(0.3)
        t.type("\x1b[C"); t.read_quiet(0.3); t.type("\r"); t.until("133;C;"); t.until("was slow"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 1, t.events())
        # What was learned is there for the next session, and for nobody else.
        kept = f"{self.state}/already/{self.machine}.history"
        end = time.monotonic() + 5  # it is written while the person goes on
        while "ahead" not in open(kept).read():
            self.assertLess(time.monotonic(), end, open(kept).read()); t.read(0.1)
        self.assertEqual(os.stat(kept).st_mode & 0o777, 0o600)

    def test_a3_its_name_on_the_network_goes_along(self):
        other = identity("mch", vx("machine", "create", identity("dsk", vx("disk", "copy", DISK)), "--name", "other", "--net",
                                   f"eth0={self.network}", "--", "sleep", "infinity"))
        t = self.open()
        t.ran_ahead(2.5)
        before = vx("machine", "exec", other, "--", "getent", "hosts", "shop", check=False).split()[:1]
        t.type("build\r"); t.until("built 2"); t.until("133;B;"); t.until("\x07")
        address = t.say('"$(hostname -I | cut -d\" \" -f1)"')
        end = time.monotonic() + 15
        while (found := vx("machine", "exec", other, "--", "getent", "ahosts", "shop", check=False)) and time.monotonic() < end:
            if {line.split()[0] for line in found.splitlines()} == {address}:
                break
            t.read(0.5)
        print(f"\nshop was {before}, is {found.split()[:1]}; the machine has {address}")
        self.assertEqual({line.split()[0] for line in found.splitlines()}, {address})

    def test_a4_a_machine_without_bash_is_told_and_left_as_it_is(self):
        vx("machine", "exec", self.machine, "--", "sh", "-c", "mv $(readlink -f $(command -v bash)) /root/bash.away")
        self.terminal = t = Terminal(self.machine, self.state)
        while t.read(20):
            pass
        self.assertIn("has no bash", " ".join(t.lines()))
        self.assertEqual(vx("machine", "exec", self.machine, "--", "sh", "-c", "ls -d /.already || true").strip(), "")

    def test_2_a_wrong_guess_leaves_no_trace(self):
        t = self.open()
        t.ran_ahead(2.5)
        t.run("echo other")
        self.assertEqual(t.say("$n"), "1")
        self.assertEqual(t.say('"$(cat built)"'), "built 1")
        self.assertEqual(t.count("switch"), 0)

    def test_3_a_file_changed_from_elsewhere_just_before_enter(self):
        t = self.open()
        t.ran_ahead(2.5)
        first = self.alive(t)[0]
        self.assertNotIn(first, [e["copy"] for e in t.events() if e["what"] == "changed"], t.events())
        t.type("build")
        vx("machine", "fs", "write", self.machine, "/root/news", give=b"kept")
        t.type("\r")
        t.until("built 2"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 0, t.events())
        self.assertEqual(t.say('"$(cat news)" $n'), "kept 2")

    def test_4_a_guess_that_reaches_out_is_not_used(self):
        t = self.open(build="build() { sleep 0.4; python3 -c \"import socket; socket.create_connection(('1.1.1.1',443),1)\" 2>/dev/null"
                            " && r=reached || r=cut-off; n=$((n+1)); echo built $n $r; }")
        # As its command ends: nothing is to be shown that a missing network made. It ran here before, so a last packet of
        # that may come and undo a guess first: another is made.
        end = time.monotonic() + 20
        while "Outside" not in [e.get("why") for e in t.events()]:
            self.assertLess(time.monotonic(), end, t.events()); t.read(0.02)
        t.type("build\r")
        t.until("built 2 reached")
        self.assertEqual(t.count("switch"), 0, t.events())
        self.assertIn("Outside", [e.get("why") for e in t.events()])

    def test_5_enter_while_the_guess_still_runs(self):
        t = self.open()
        t.ran_ahead(0.7)
        t.type("build\r")
        waited = t.until("built 2")
        t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 1, t.events())
        self.assertLess(waited, 1.8)
        self.assertEqual(t.say('"$(cat built)"'), "built 1\nbuilt 2")

    def test_6_a_machine_that_never_rests_is_never_replaced(self):
        t = Terminal(self.machine, self.state)
        self.terminal = t
        t.until("133;B;1\x07", 30)
        t.run("cd /root; n=0; (while :; do echo x >> /root/log; sleep 0.05; done) &")
        t.run(SLOW.replace("\n", "\x16\n"))
        t.run("echo edit"); t.run("build", think=3); t.run("echo edit")
        time.sleep(2)
        t.type("build\r"); t.until("built 2"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 0, t.events())
        self.assertGreater(t.count("changed"), 0)

    def test_7_the_program_is_killed_and_the_session_goes_on(self):
        t = self.open()
        t.ran_ahead(2.5)
        t.type("build\r"); t.until("built 2"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 1, t.events())
        secret = t.secret
        t.run("echo edit"); t.ran_ahead(0.5)
        left = self.machines(); self.assertGreater(len(left), 2, left)  # what the killed one leaves
        os.kill(t.pid, signal.SIGKILL); os.waitpid(t.pid, 0)
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("built 2"); t.until("133;B;"); t.until("\x07")  # the screen is drawn again
        self.assertEqual(t.say("$secret $n"), f"{secret} 2")
        t.happens("cleared", 1)
        for _ in range(100):
            if set(self.machines()) == {self.machine, self.now()}:
                break
            t.read(0.1)
        self.assertEqual(set(self.machines()), {self.machine, self.now()})
        # And it guesses again, once what follows is what was asked here in between no longer.
        for _ in range(2):
            t.run("echo edit"); t.run("build", think=3)
        t.run("echo edit"); t.ran_ahead(2.5)
        switches = t.count("switch")
        t.type("build\r"); t.until("built 5"); t.until("133;B;")
        self.assertEqual(t.count("switch"), switches + 1, t.events())

    def made(self):
        """What there is of this session but the machine it began in: machines, points, disks."""
        of = f"{self.machine}-already-"
        return {kind: [line.split()[0] for line in vx(kind, "list").splitlines() if of in line] for kind in ("machine", "point", "disk")}

    def leaves_nothing(self, t):
        """In the end there is only the machine the session is in, with the point it came from."""
        now = self.now() if os.path.exists(f"{self.state}/already/{self.machine}") else self.machine
        end = time.monotonic() + 25
        while time.monotonic() < end:
            made = self.made()
            if made["machine"] == [now] * (now != self.machine) and len(made["point"]) <= (now != self.machine) and len(made["disk"]) <= (now != self.machine):
                break
            t.read(0.5)
        else:
            self.fail(f"in {now}, left: {made}\n{t.events()}")
        return now

    def stopped_at(self, step, moved):
        """The program is killed at a step of making a copy or of a switch. `moved` says whether the command counts as
        run by then: it has run once if so, and not at all if not."""
        os.environ["ALREADY_STOP_AT"] = step
        try:
            t = self.open()
            t.ran_ahead(2.5)
            t.type("build\r")
            while t.read(15):
                pass
        except (AssertionError, OSError):
            pass  # it may be gone before the session is as far
        finally:
            del os.environ["ALREADY_STOP_AT"]
        t = self.terminal
        self.assertEqual(os.WTERMSIG(os.waitpid(t.pid, 0)[1]), signal.SIGKILL)
        secret, shell = t.secret, t.shell
        os.environ["ALREADY_NEVER"] = "1"  # so that what is there afterwards is only what was left
        self.addCleanup(os.environ.pop, "ALREADY_NEVER", None)
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("built 1", 30); t.read_quiet(1.5)
        t.type("\x15")
        ran = 1 + moved
        self.assertEqual(t.say("$secret $$ $n"), f"{secret} {shell} {ran}")
        self.assertEqual(t.say('"$(cat built)"'), "\n".join(f"built {n}" for n in range(1, ran + 1)))
        self.assertRegex(t.say('"$(jobs)"'), r"Running +sleep 1000")
        now = self.leaves_nothing(t)
        self.assertEqual(now != self.machine, moved)
        if moved:
            end = time.monotonic() + 15
            while "stopped" not in (began := vx("machine", "get", self.machine)) and time.monotonic() < end:
                t.read(0.3)
            self.assertIn("stopped", began)
            got = vx("machine", "get", now)
            self.assertIn("shop", got)
            reach = "python3 -c \"import socket; socket.create_connection(('1.1.1.1',443),5); print('reached')\""
            self.assertEqual(t.say(f"\"$({reach})\""), "reached")
        t.run("build")
        self.assertEqual(t.say("$n"), str(ran + 1))

    def test_k1_killed_with_a_point_made(self):
        self.stopped_at("point", False)

    def test_k2_killed_with_a_disk_made(self):
        self.stopped_at("disk", False)

    def test_k3_killed_with_a_copy_made(self):
        self.stopped_at("made", False)

    def test_k4_killed_while_the_machine_is_held(self):
        self.stopped_at("held", False)

    def test_k5_killed_just_before_the_session_moves(self):
        self.stopped_at("condemned", False)

    def test_k6_killed_just_after_the_session_moved(self):
        self.stopped_at("settled", True)

    def test_k7_killed_before_the_copy_is_labelled(self):
        self.stopped_at("open", True)

    def test_k8_killed_before_the_copy_has_its_names(self):
        self.stopped_at("labelled", True)

    def test_k9_killed_before_the_machine_before_it_is_stopped(self):
        self.stopped_at("named", True)

    def test_l1_held_up_for_longer_than_the_machine_holds_still(self):
        os.environ["ALREADY_STOP_AT"] = "held:pause"
        self.addCleanup(os.environ.pop, "ALREADY_STOP_AT", None)
        t = self.open(); t.ran_ahead(2.5)
        t.type("build\r"); t.read_quiet(1)
        # As a laptop put to sleep: the machine goes on by itself, and something is written there.
        time.sleep(5)
        vx("machine", "exec", self.machine, "--", "sh", "-c", "echo mine > /root/meanwhile")
        os.kill(t.pid, signal.SIGCONT)
        t.until("built 2"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 0, t.events())
        self.assertEqual(t.say('"$(cat meanwhile built)"'), "mine\nbuilt 1\nbuilt 2")

    def test_l2_the_copy_ends(self):
        t = self.open(); t.ran_ahead(2.5)
        for copy in self.made()["machine"]:
            vx("machine", "stop", copy, "--force", check=False)
        t.type("build\r"); t.until("built 2"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 0, t.events())
        self.assertEqual(t.say("$secret $n"), f"{t.secret} 2")
        self.assertEqual(t.say('"$(cat built)"'), "built 1\nbuilt 2")

    def test_l3_the_agent_is_killed(self):
        t = self.open(); t.ran_ahead(2.5)
        vx("machine", "exec", self.machine, "--", "python3", "-c",
           "import os, glob\nagents = [int(path.split('/')[2]) for path in glob.glob('/proc/[0-9]*/cmdline') if open(path).read().startswith('/.already/agent')]\n"
           "parents = {int(open(f'/proc/{pid}/stat').read().rsplit(')')[1].split()[1]) for pid in agents}\n"
           "[os.kill(pid, 9) for pid in agents if pid in parents]")  # not the guard, which is its child
        t.happens("agent lost", 1)
        took = time.monotonic()
        t.type("build\r"); t.until("built 2"); t.until("133;B;"); t.until("\x07")
        self.assertLess(time.monotonic() - took, 5)
        self.assertEqual(t.count("switch"), 0, t.events())
        self.assertEqual(t.say("$secret $n"), f"{t.secret} 2")

    def test_l4_killed_at_any_moment_around_enter(self):
        t = self.open()
        ran = 1
        for number in range(6):
            # So that the guess is the same each time, whatever was asked here in between.
            for _ in range(2):
                t.run("echo edit"); t.run("build", think=3); ran += 1
            t.run("echo edit"); t.ran_ahead(2.5)
            t.type("build\r"); t.read(0) ; time.sleep(number * 0.012)
            os.kill(t.pid, signal.SIGKILL); os.waitpid(t.pid, 0)
            secret = t.secret
            self.terminal = t = Terminal(self.machine, self.state)
            t.secret = secret
            t.until("133;B;", 30); t.read_quiet(1.5)
            t.type("\x15"); t.read_quiet(2.5)
            said = t.say("$secret $n").split()
            self.assertEqual(said[0], secret)
            n = int(said[1])
            self.assertIn(n, (ran, ran + 1))
            print(f"\nkilled {number * 12} ms after Enter: the command had run {n - ran} times", flush=True)
            ran = n
            self.assertEqual(t.say('"$(cat built)"').splitlines(), [f"built {i}" for i in range(1, ran + 1)])
        os.environ["ALREADY_NEVER"] = "1"; self.addCleanup(os.environ.pop, "ALREADY_NEVER", None)
        os.kill(t.pid, signal.SIGKILL); os.waitpid(t.pid, 0)
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("133;B;", 30)
        self.leaves_nothing(t)

    def test_l5_opened_again_while_the_machine_is_held_still(self):
        # A copy the program before had ordered is still made: the machine is held still a moment after it was seen to run.
        t = self.open(); os.kill(t.pid, signal.SIGKILL); os.waitpid(t.pid, 0)
        os.environ["ALREADY_STOP_AT"] = "opening:pause"; self.addCleanup(os.environ.pop, "ALREADY_STOP_AT", None)
        secret = t.secret; self.terminal = t = Terminal(self.machine, self.state); t.secret = secret
        until = time.monotonic() + 20
        while open(f"/proc/{t.pid}/stat").read().rsplit(")")[1].split()[0] != "T":
            self.assertLess(time.monotonic(), until, "it never got there"); time.sleep(0.05)
        vx("machine", "pause", self.machine); os.kill(t.pid, signal.SIGCONT)
        # Each time it finds the machine running it stops here again.
        for _ in range(10):
            t.read_quiet(0.15); self.assertEqual(os.waitpid(t.pid, os.WNOHANG), (0, 0), t.wrote); self.assertNotIn(b"133;B;", t.wrote)
        vx("machine", "resume", self.machine)
        until = time.monotonic() + 30
        while b"133;B;" not in t.wrote:
            self.assertLess(time.monotonic(), until, t.wrote); os.kill(t.pid, signal.SIGCONT); t.read_quiet(0.2)
        t.type("\x15"); t.read_quiet(1.5); self.assertEqual(t.say("$secret"), secret)

    def test_8_a_write_at_the_very_moment_of_enter_is_never_lost(self):
        """Something in the background writes a stamp, to the screen and to a file, at about the time of Enter. A copy
        has the same thing running and writes a stamp of its own, so a stamp seen on the screen that is not in the file
        tells of a machine that was replaced although it had changed."""
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("133;B;1\x07", 30)
        t.run("cd /root; set +m; n=0; arm() { (sleep 2; echo stamp-$(date +%s%N)- | tee -a /root/stamps) & }")
        t.run("build() { python3 -c 'import time; time.sleep(0.8)'; n=$((n+1)); echo built $n | tee -a /root/built; }")
        t.run("arm"); t.run("build", think=2.5)
        used, tries = [], 18
        for number in range(2, 2 + tries):
            t.run(f": {number}")  # never seen before, so that arm is not run ahead
            t.run("arm")
            # The stamp is written about 2 s from here.
            switches, enter = t.count("switch"), time.monotonic() + 1.85 + (number - 2) * 0.02
            while time.monotonic() < enter:
                t.read(enter - time.monotonic())
            t.type("build\r"); t.until(f"built {number}"); t.until("133;B;"); t.until("\x07")
            used.append(t.count("switch") - switches)
            time.sleep(0.4)
            t.read(0)
        while t.read(0.5):
            pass
        print("\ncopy used, with Enter from 150 ms before the write to 190 ms after it:", used)
        seen = set(re.findall(rb"stamp-(\d+)-", t.wrote))
        kept = re.findall(r"stamp-(\d+)-", vx("machine", "exec", self.now(), "--", "cat", "/root/stamps"))
        print(f"{len(seen)} stamps seen, {len(kept)} kept")
        self.assertEqual({stamp.decode() for stamp in seen} - set(kept), set(), "seen, and lost")
        self.assertEqual(len(kept), tries + 1)
        self.assertEqual(t.say('"$(sort -u built | wc -l) $(wc -l < built)" $n'), f"{tries + 1} {tries + 1} {tries + 1}")
        self.assertEqual((used[:3], used[-3:]), ([1] * 3, [0] * 3), "used before the write, and not after it")

    def test_9_how_fast_a_machine_is_after_a_switch(self):
        """Not a promise, a measure: the same work before a switch and after it."""
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("133;B;1\x07", 30)
        vx("machine", "fs", "write", self.machine, "/root/measure.py", give=b"""
import os, random, sqlite3, time
def took(work):
    began = time.monotonic(); work(); return f"{time.monotonic() - began:.2f}"
def files():
    with open("big", "wb") as out:
        for _ in range(100): out.write(bytes(1 << 20))
def database():
    db = sqlite3.connect("shop.db"); random.seed(1)
    db.execute("drop table if exists orders"); db.execute("create table orders (id integer primary key, cents int)")
    db.executemany("insert into orders (cents) values (?)", ((random.randrange(100, 90000),) for _ in range(500_000))); db.commit()
print("files", took(files), "database", took(database), "s;")
""")
        t.run("cd /root; measure() { python3 measure.py; }; build() { sleep 0.5; echo built; }")
        def measure(number):  # another line each time, so that none is run ahead
            t.type(f"measure {number}\r"); t.until("files"); start = t.seen; t.until("s;")
            said = "files" + t.wrote[start:t.seen].decode(); t.until("133;B;"); t.until("\x07")
            return said
        before = [measure(n) for n in range(3)]
        t.run("echo edit"); t.run("build", think=3); t.run("echo edit"); t.ran_ahead(5); t.run("build")
        self.assertEqual(t.count("switch"), 1, t.events())
        after = [measure(n) for n in range(3, 6)]
        print(f"\nbefore a switch: {before[1:]}\n   right after it: {after}")


    def chain(self, third="three() { python3 -c 'import time; time.sleep(1)'; echo 3 >> /root/steps; echo did three; }", stay=3):
        """A terminal after `one`, `two`, `three`, `zero`, where all three have run ahead, each in a copy of the last."""
        self.terminal = t = Terminal(self.machine, self.state)
        t.until("133;B;1\x07", 30)
        t.run("cd /root; zero() { :; }; one() { sleep 1; k=one$k; echo 1 >> /root/steps; echo did one; }")
        t.run("two() { sleep 1; k=two$k; echo 2 >> /root/steps; echo did two; }")
        t.run(third)
        for line in ("zero", "one", "two", "three"):
            t.run(line, think=2)
        t.run(": 0"); t.run("rm steps; k="); t.run("zero")
        end = time.monotonic() + 25
        while t.count("ahead") < 3 or len(self.alive(t)) != stay or not t.read_quiet(1.5):
            self.assertLess(time.monotonic(), end, t.events())
        return t

    def alive(self, t):
        """The copies that run or have run their command, in order."""
        ahead = [e["copy"] for e in t.events() if e["what"] == "ahead"]
        gone = {e["copy"] for e in t.events() if e["what"] in ("discard", "switch")}
        return [copy for copy in ahead if copy not in gone]

    def test_c1_three_steps_ahead(self):
        t = self.chain()
        waited = []
        for line in ("one", "two", "three"):
            t.type(line + "\r"); waited.append(t.until(f"did {line}")); t.until("133;B;"); t.until("\x07")
        print("\nthree commands of 1 s, given one right after the other:", *(f"{w * 1000:.0f} ms" for w in waited))
        self.assertEqual(t.count("switch"), 3, t.events())
        self.assertLess(max(waited), 0.5)
        self.assertEqual(t.say("$k $(tr -d '\\n' < steps)".replace("'", '"')), "twoone 123")
        self.assertEqual([line for line in t.lines() if line.startswith("did")][-3:], ["did one", "did two", "did three"])

    def test_c6_it_goes_on_after_more_copies_than_one_memory_may_have(self):
        # Virtax takes no more than 64 of a memory that others share, and here the next copy always shares it.
        t, lines, waited = self.chain(), ("one", "two", "three"), []
        for number in range(81):
            t.read_quiet(1.6); t.type(lines[number % 3] + "\r")
            waited.append(t.until(f"did {lines[number % 3]}", 30)); t.until("133;B;"); t.until("\x07")
        print(f"\n81 commands: {t.count('switch')} had run ahead, left alone {t.count('rest')} times, waited", *(f"{w:.1f}" for w in waited))
        self.assertGreater(t.count("switch"), 60); self.assertEqual(t.count("copy failed"), 0)
        self.assertGreater(sum(wait < 0.5 for wait in waited[-15:]), 9)  # to the end
        self.assertEqual(t.say("$(tr -d '\\n' < steps)".replace("'", '"')), "123" * 27)

    def test_c2_another_command_halfway(self):
        t = self.chain()
        t.run("one"); self.assertEqual(t.count("switch"), 1, t.events())
        t.run("echo other")
        self.assertEqual(t.say("$k $(tr -d '\\n' < steps)".replace("'", '"')), "one 1")  # nothing of two or three
        self.assertEqual(t.count("switch"), 1, t.events())

    def test_c3_a_change_halfway_ends_what_was_built_on_it(self):
        t = self.chain()
        t.run("one"); self.assertEqual(t.count("switch"), 1, t.events())
        vx("machine", "fs", "write", self.now(), "/root/news", give=b"kept")
        t.run("two")
        self.assertEqual(t.count("switch"), 1, t.events())
        self.assertEqual(t.say("$k $(tr -d '\\n' < steps) $(cat news)".replace("'", '"')), "twoone 12 kept")

    def test_c4_a_step_that_reaches_out_waits_for_its_enter(self):
        reach = ("three() { sleep 1; python3 -c \"import socket; socket.create_connection(('1.1.1.1',443),1)\" 2>/dev/null"
                 " && r=reached || r=cut-off; echo 3 >> /root/steps; echo did three $r; }")
        t = self.chain(third=reach, stay=2)  # the third goes as soon as it ends
        t.run("one"); t.run("two")
        self.assertEqual(t.count("switch"), 2, t.events())
        t.type("three\r"); t.until("did three reached"); t.until("133;B;"); t.until("\x07")
        self.assertEqual(t.count("switch"), 2, t.events())
        self.assertEqual(t.say("$(tr -d '\\n' < steps)".replace("'", '"')), "123")

    def test_c5_no_machine_is_left_behind(self):
        t = self.chain()
        t.run("one")
        os.kill(t.pid, signal.SIGTERM)
        while t.read(20):
            pass
        os.waitpid(t.pid, 0); self.terminal = None
        left = {found[0] for line in vx("machine", "list", "--network", self.network).splitlines()
                if (found := re.search(r"mch_[0-9a-f]+", line))}
        self.assertEqual(left, {self.machine, self.now()})


if __name__ == "__main__":
    unittest.main(verbosity=1, warnings="ignore")
