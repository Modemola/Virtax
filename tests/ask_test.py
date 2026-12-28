"""`already ask` and `already mcp` on a real cluster: an agent on one side, a person's keys on the other.

    ALREADY=... AGENT=... DISK=dsk_... python3 tests/ask_test.py
"""
import fcntl, json, os, pty, re, select, signal, struct, subprocess, tempfile, termios, threading, time, unittest

import e2e_test
from e2e_test import AGENT, ALREADY, vx


class Pane(e2e_test.Terminal):
    """The person's side."""

    def __init__(self, machine, state, *more):
        self.log = tempfile.mktemp()
        self.pid, self.fd = pty.fork()
        if not self.pid:
            os.environ["XDG_STATE_HOME"] = state
            os.execv(ALREADY, [ALREADY, "ask", machine, *AGENT, "--log", self.log, *more])
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 140, 0, 0))
        self.wrote, self.seen = b"", 0
        self.display = e2e_test.pyte.Screen(140, 50); self.stream = e2e_test.pyte.ByteStream(self.display)
        self.until("Ctrl-C ends", 30)

    def answer(self, key, after="[y/n]"):
        """Waits for the question, reads, and answers. What was shown since the last one."""
        start = self.seen
        self.until(after, 40)
        shown = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", self.wrote[start:self.seen].decode())
        self.read_quiet(0.5)
        self.type(key)
        return shown


class Agent:
    """The agent's side: an MCP client, as small as can be."""

    def __init__(self, machine, state):
        clean = {k: v for k, v in os.environ.items() if not k.startswith("VIRTAX")}  # it needs no key
        self.process = subprocess.Popen([ALREADY, "mcp", machine], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                                        env={**clean, "XDG_STATE_HOME": state})
        self.answers, self.next, self.new = {}, 0, threading.Condition()
        threading.Thread(target=self.read, daemon=True).start()
        self.info = self.wait(self.send("initialize", protocolVersion="2025-06-18", capabilities={}, clientInfo={"name": "test", "version": "0"}))
        self.tell("notifications/initialized")

    def read(self):
        for line in self.process.stdout:
            message = json.loads(line)
            with self.new:
                if "id" in message:
                    self.answers[message["id"]] = message
                self.new.notify_all()

    def tell(self, method, **params):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method, "params": params}) + "\n"); self.process.stdin.flush()

    def send(self, method, **params):
        self.next += 1
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}) + "\n"); self.process.stdin.flush()
        return self.next

    def wait(self, number, wait=40):
        with self.new:
            assert self.new.wait_for(lambda: number in self.answers, wait), f"no answer to {number}"
            return self.answers[number]["result"]

    def run(self, command, why="a test"):
        return self.send("tools/call", name="run", arguments={"command": command, "why": why})

    def said(self, number, wait=40):
        result = self.wait(number, wait)
        return result["content"][0]["text"], result["isError"]


class Test(unittest.TestCase):
    def setUp(self):
        self.base = e2e_test.Test("test_1_right_guesses_one_after_another"); self.base._testMethodName = self._testMethodName
        self.base.setUp(); self.machine, self.state = self.base.machine, self.base.state
        vx("machine", "exec", self.machine, "--", "sh", "-c", "mkdir -p /shop/build; cd /shop; seq 20000 > shop.db; touch build/1.o build/2.o; sync")

    def tearDown(self):
        print(f"\n{self._testMethodName}: " + "; ".join(" ".join(str(v) for k, v in e.items() if k != "at_ms")
              for e in self.base.terminal.events() if e["what"] in ("switch", "discard", "changed", "copy failed")), flush=True)
        self.base.tearDown()

    def open(self, *more):
        self.base.terminal = pane = Pane(self.machine, self.state, *more)
        return pane, Agent(self.machine, self.state)

    def there(self, command):
        """What a command says in the machine the session is in now, asked past Already."""
        now = self.base.now() if os.path.exists(f"{self.state}/already/{self.machine}") else self.machine
        return vx("machine", "exec", now, "--", "sh", "-c", command).strip()

    def test_1_yes_keeps_it_and_no_leaves_nothing(self):
        pane, agent = self.open()
        self.assertEqual(agent.info["serverInfo"]["name"], "already")
        first = agent.run("cd /shop; echo more >> shop.db; echo made > new; echo fine", "To add an order.")
        shown = pane.answer("y")
        for part in ("To add an order.", "it ran in a copy", "fine", "~ changes /shop/shop.db, 108.9 kB -> 108.9 kB", "+ makes /shop/new, 5 bytes"):
            self.assertIn(part, shown)
        text, failed = agent.said(first)
        self.assertFalse(failed); self.assertTrue(text.startswith("[exit status 0]") and text.endswith("[what it wrote]\nfine"), text)
        self.assertEqual(self.there("tail -1 /shop/shop.db; cat /shop/new"), "more\nmade")
        # The slip: there is no such directory, and it goes on where it is, which is where the last command ended.
        second = agent.run("cd bulid; rm -rf *", "To clean up.")
        shown = pane.answer("n")
        self.assertRegex(shown, r"- removes 4 files, 108\.9 kB: /shop/shop\.db")
        pane.until("what should the agent know?"); pane.type("a typo: buildx\x7f\r")
        text, failed = agent.said(second)
        self.assertTrue(failed)
        self.assertIn("The person said no, and says: a typo: build\nNothing was changed", text)
        self.assertIn("- removes 4 files", text)
        self.assertEqual(self.there("ls /shop"), "build\nnew\nshop.db")
        third = agent.run("cd build && rm -rf * && cd .. && ls -1; exit 3"); pane.answer("y")
        text, failed = agent.said(third)
        self.assertTrue(text.startswith("[exit status 3]") and text.endswith("[what it wrote]\nbuild\nnew\nshop.db"), text)
        self.assertEqual(self.there("ls /shop/build"), "")
        print("\nyes to going on:", re.findall(rb"goes on, (\d+) ms later", pane.wrote))
        os.kill(pane.pid, signal.SIGTERM)
        while pane.read(10): pass
        os.waitpid(pane.pid, 0)
        pane.read_quiet = lambda wait: time.sleep(wait)
        self.base.leaves_nothing(e2e_test.Terminal.__new__(type("Quiet", (), {"read": lambda s, w: time.sleep(w), "events": lambda s: []})))

    def test_9_it_goes_on_after_more_copies_than_one_memory_may_have(self):
        # Virtax takes no more than 64 of a memory that others share.
        pane, agent = self.open(); slowest = 0; pool = lambda when: print(when, vx("cluster", "pool"), flush=True); pool("\nat first")
        for number in range(1, 81):
            asked, began = agent.run(f"echo {number} >> /shop/log"), time.monotonic()
            shown = pane.answer("y" if number % 3 else "n"); slowest = max(slowest, time.monotonic() - began)
            if not number % 20: pool(f"after {number}")
            self.assertIn("it ran in a copy", shown, f"at {number}")
            if not number % 3: pane.until("what should the agent know?"); pane.type("\r")
            self.assertEqual(agent.said(asked)[1], not number % 3, f"at {number}")
        self.assertEqual(self.there("cat /shop/log").split(), [str(n) for n in range(1, 81) if n % 3])
        time.sleep(40); pool("40 s later")
        print(f"\nthe longest from a request to its answer: {slowest:.1f} s; left alone {pane.count('rest')} times")

    def test_b_storage_is_left_free(self):
        # A machine whose storage runs out waits at its next write. Here more is to be left free than there is.
        os.environ["ALREADY_ROOM"] = "100000"; self.addCleanup(os.environ.pop, "ALREADY_ROOM", None)
        pane, agent = self.open()
        asked = agent.run("echo one >> /shop/log")
        shown = pane.answer("y"); self.assertIn("storage is nearly full", shown); self.assertIn("Yes runs it in your machine itself", shown)
        self.assertFalse(agent.said(asked)[1]); self.assertEqual(self.there("cat /shop/log"), "one")
        self.assertEqual((pane.count("copied"), pane.count("switch")), (0, 0))

    def test_2_what_needs_the_network_runs_after_the_yes(self):
        pane, agent = self.open()
        reach = "python3 -c \"import socket; socket.create_connection(('1.1.1.1', 443), 3); print('reached')\" && echo once >> /shop/log"
        first = agent.run(reach)
        self.assertIn("it needs the network", pane.answer("y"))
        text, failed = agent.said(first)
        self.assertTrue(text.startswith("[exit status 0]") and text.endswith("[what it wrote]\nreached"), text)
        self.assertIn("+ makes /shop/log", text)
        self.assertEqual(self.there("cat /shop/log"), "once")
        self.assertEqual(pane.count("switch"), 0)
        second = agent.run(reach); self.assertIn("run it?", pane.answer("n")); pane.type("\r")
        self.assertTrue(agent.said(second)[1])
        self.assertEqual(self.there("cat /shop/log"), "once")

    def test_3_a_yes_is_only_to_what_was_seen(self):
        pane, agent = self.open()
        first = agent.run("sleep 1; cat /shop/price; rm /shop/price", "To take the price.")
        vx("machine", "exec", self.machine, "--", "true")
        pane.type("yyy")  # before there was anything to see
        pane.until("[y/n]"); pane.type("y")  # too soon to have read it
        pane.read_quiet(1)
        self.assertNotIn(first, agent.answers)
        # What it would do is another thing now.
        vx("machine", "exec", self.machine, "--", "sh", "-c", "echo 100 > /shop/price")
        shown = pane.answer("y")
        self.assertIn("your machine changed since", shown); self.assertIn("removes 1 file, 4 bytes: /shop/price", shown)
        # The write from outside may be seen in two parts: then this yes, too, was to something older, and they are asked anew.
        for _ in range(3):
            if first in agent.answers or pane.read_quiet(2) and first in agent.answers: break
            if pane.wrote.find(b"[y/n]", pane.seen) >= 0: pane.answer("y")
        self.assertTrue(agent.said(first)[0].endswith("[what it wrote]\n100"))
        self.assertEqual(self.there("ls /shop"), "build\nshop.db")

    def test_4_only_changes_are_asked_about(self):
        pane, agent = self.open("--only-changes")
        text, failed = agent.said(agent.run("cd /shop; wc -l < shop.db"))
        self.assertTrue(text.startswith("[exit status 0]") and text.endswith("[what it wrote]\n20000") and not failed, text)
        self.assertNotIn(b"[y/n]", pane.wrote)
        # Where it went is kept. What runs on, and what tried to get out, is asked about.
        second = agent.run("pwd; sleep 1000 &")
        self.assertIn("leaves running: sleep", pane.answer("y"))
        self.assertTrue(agent.said(second)[0].endswith("\n/shop"))
        self.assertIn("sleep", self.there("cat /proc/[0-9]*/comm"))
        third = agent.run("python3 -c \"import socket; socket.create_connection(('1.1.1.1', 443), 3)\"")
        self.assertIn("it needs the network", pane.answer("n")); pane.type("\r"); agent.said(third)

    def test_5_either_side_goes_away(self):
        pane, agent = self.open()
        first = agent.run("rm /shop/shop.db"); pane.until("[y/n]", 40)
        agent.tell("notifications/cancelled", requestId=first)
        pane.until("thrown away"); pane.read_quiet(0.5); pane.type("y")
        # One that never ends: no is an answer while it runs.
        second = agent.run("sleep 1000"); pane.until("trying it in a copy... 5"); pane.type("n")
        self.assertIn("The person said no.", agent.said(second)[0])
        third = agent.run("rm /shop/shop.db"); pane.until("[y/n]", 40)
        os.kill(pane.pid, signal.SIGKILL); os.waitpid(pane.pid, 0)
        self.assertIn("closed `already ask`", agent.said(third)[0])
        self.assertIn("Nobody is there to say yes", agent.said(agent.run("ls"))[0])
        self.assertNotIn(first, agent.answers)
        # The pane is opened again, over the socket the killed one left.
        self.base.terminal = pane = Pane(self.machine, self.state)
        fourth = agent.run("wc -l < /shop/shop.db"); pane.answer("y")
        self.assertTrue(agent.said(fourth)[0].endswith("\n20000"))
        self.base.leaves_nothing(pane)

    def test_6_a_command_that_ends_the_machine(self):
        pane, agent = self.open()
        first = agent.run("kill -9 $PPID; sleep 1")
        self.assertIn("could not be tried, or the copy did not survive it", pane.answer("n")); pane.type("\r")
        self.assertTrue(agent.said(first)[1])
        second = agent.run("echo still here"); pane.answer("y")
        self.assertTrue(agent.said(second)[0].endswith("\nstill here"))

    def test_8_a_no_is_not_turned_by_what_happens_meanwhile(self):
        pane, agent = self.open()
        first = agent.run("rm shop.db /shop/shop.db"); pane.answer("n"); pane.until("what should the agent know?")
        vx("machine", "exec", self.machine, "--", "sh", "-c", "echo x > /shop/other"); pane.read_quiet(2)
        for key in "why, yyy": pane.type(key); pane.read_quiet(0.2)
        pane.type("\r")
        self.assertIn("and says: why, yyy\n", agent.said(first)[0])
        # The agent goes away while they type: what they type is no answer to the next.
        second = agent.run("rm /shop/other"); pane.answer("n"); pane.until("what should the agent know?")
        third = agent.run("rm /shop/shop.db")
        agent.tell("notifications/cancelled", requestId=second)
        pane.until("[y/n]", 40); pane.read_quiet(1); pane.type("yes, why\r"); pane.read_quiet(1)
        self.assertNotIn(third, agent.answers)
        self.assertEqual(self.there("ls /shop"), "build\nother\nshop.db")
        pane.type("n"); pane.until("what should the agent know?"); pane.type("\r"); self.assertTrue(agent.said(third)[1])

    def test_7_a_script_that_removes_the_whole_machine(self):
        vx("machine", "exec", self.machine, "--", "sh", "-c", """echo 'rm -rf "$BUILD_DIR/"*' > /shop/clean.sh""")
        pane, agent = self.open()
        first = agent.run("cd /shop && sh clean.sh", "Clean up the old build files.")
        shown = pane.answer("n"); pane.type("\r")
        self.assertGreater(int(re.search(r"removes (\d+) files", shown)[1]), 1000, shown)
        self.assertTrue(agent.said(first)[1])
        second = agent.run("cd /shop && BUILD_DIR=build sh clean.sh && ls -1")
        self.assertRegex(pane.answer("y"), r"- removes 2 files, 0 bytes: /shop/build/1\.o, /shop/build/2\.o")
        self.assertTrue(agent.said(second)[0].endswith("\nbuild\nclean.sh\nshop.db"))


if __name__ == "__main__":
    unittest.main()
