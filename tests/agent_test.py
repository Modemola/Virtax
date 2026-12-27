"""The agent against real processes and files. It freezes everything it can see, so it runs in a PID namespace of its own.

    python3 tests/agent_test.py target/x86_64-unknown-linux-musl/release/already-agent
"""
import ctypes, fcntl, os, select, shutil, signal, socket, struct, subprocess, sys, tempfile, time, unittest, warnings

INSIDE = "ALREADY_INSIDE"


class Agent:
    def __init__(self, binary, root, shell, alarm=0):
        pid_file = tempfile.NamedTemporaryFile("w", delete=False)
        pid_file.write(str(shell)); pid_file.close()
        self.process = subprocess.Popen([binary, pid_file.name, root], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        preexec_fn=lambda: signal.alarm(alarm))
        self.held = b""
        assert self.read() == "ready"

    def read(self, wait=3):
        end = time.time() + wait
        while b"\n" not in self.held:
            if not select.select([self.process.stdout], [], [], max(0, end - time.time()))[0]:
                return None
            self.held += os.read(self.process.stdout.fileno(), 4096)
        line, self.held = self.held.split(b"\n", 1)
        return line.decode()

    def ask(self, line):
        self.process.stdin.write((line + "\n").encode()); self.process.stdin.flush()
        answer = {"mark": "marked", "outside": "outside", "cost": "cost", "pages": "pages", "condemn": "condemned", "look": "looked", "seen": "files"}[line.split()[0]]
        while (said := self.read()) and not said.startswith(answer):
            pass  # a change it spoke of before it read the order
        return said


# The test itself plays the shell, whose own doings are not changes. A helper holds and releases in its place, since the
# agent freezes the test too: the orders are written together, and the answers are read after the release.
class Test(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        os.makedirs(f"{self.dir}/a/b")
        open(f"{self.dir}/a/b/file", "w").write("x" * 4096)
        self.children = []
        self.agent = None

    def tearDown(self):
        for child in self.children:
            child.kill(); child.wait()
        if self.agent:
            self.agent.process.kill(); self.agent.process.wait()

    def child(self, code):
        process = subprocess.Popen([sys.executable, "-c", f"import os,sys,time,mmap\nD={self.dir!r}\n" + code],
                                   stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
        self.children.append(process)
        time.sleep(0.25)
        return process

    def start(self):
        self.agent = Agent(sys.argv[1], self.dir, os.getpid())
        self.assertEqual(self.agent.ask("mark 1"), "marked 1")

    def hold(self, wanted_id="1"):
        self.agent.process.stdin.write(f"hold {wanted_id}\nrelease\n".encode()); self.agent.process.stdin.flush()
        while not (said := self.agent.read()).startswith("held"):
            pass
        self.assertEqual(self.agent.read(), "released")
        return said

    def counting(self):
        """A process that counts in a file, and how to see whether it goes on."""
        self.child("n = 0\nwhile True:\n    n += 1; open(D + '/n', 'w').write(str(n)); time.sleep(0.01)")
        def goes_on():
            # A write caught halfway leaves nothing to read.
            before = os.stat(f"{self.dir}/n").st_mtime_ns; time.sleep(0.2)
            return os.stat(f"{self.dir}/n").st_mtime_ns != before
        self.assertTrue(goes_on())
        return goes_on

    def test_it_tells_what_a_command_did(self):
        self.start()
        self.assertEqual(self.agent.ask("seen 1"), "files 1")  # nothing to compare with
        self.assertEqual(self.agent.ask("look 1"), "looked 1")
        self.assertEqual(self.agent.ask("seen 7"), "files 7 0 0 0 0 0 0")  # not the number of the last mark
        open(f"{self.dir}/gone", "w").write("y" * 500); open(f"{self.dir}/a/same", "w").write("s")
        self.agent.ask("look 2")
        os.remove(f"{self.dir}/gone"); open(f"{self.dir}/a/b/file", "w").write("x" * 10)
        open(f"{self.dir}/a tab\there", "w").write("new"); os.chmod(f"{self.dir}/a", 0o700)
        child = self.child("time.sleep(100)")
        counts, *some = self.agent.ask("seen 2").split("\t")
        self.assertEqual(counts, "files 2 1 500 2 1 1 0")
        self.assertEqual(some, [f"- 500 0 {self.dir}/gone", f"~ 4096 10 {self.dir}/a/b/file", f"~ 0 0 {self.dir}/a",
                                f"+ 0 3 {self.dir}/a tab\\there", "> 0 0 " + open(f"/proc/{child.pid}/comm").read().strip()])

    def test_what_is_told_first_is_what_matters(self):
        os.makedirs(f"{self.dir}/etc"); open(f"{self.dir}/etc/hosts", "w").write("old")
        os.makedirs(f"{self.dir}/away/deep"); open(f"{self.dir}/away/deep/file", "w").write("1"); open(f"{self.dir}/away.txt", "w").write("22")
        os.makedirs(f"{self.dir}/empty")
        self.start(); self.agent.ask("look 1")
        def by_virtax(text):
            open(f"{self.dir}/etc/hosts.virtax", "w").write(text); os.rename(f"{self.dir}/etc/hosts.virtax", f"{self.dir}/etc/hosts")
        by_virtax("new")
        self.assertEqual(self.agent.ask("seen 1"), "files 1 0 0 0 0 0 0")
        self.agent.ask("look 2"); by_virtax("newer"); time.sleep(0.4); open(f"{self.dir}/etc/hosts", "a").write("mine")
        shutil.rmtree(f"{self.dir}/away"); os.remove(f"{self.dir}/away.txt"); os.rmdir(f"{self.dir}/empty")
        os.makedirs(f"{self.dir}/a/__pycache__"); open(f"{self.dir}/a/__pycache__/x.pyc", "w").write("x" * 9000); open(f"{self.dir}/a/new", "w").write("n")
        counts, *some = self.agent.ask("seen 2").split("\t")
        self.assertEqual(counts, "files 2 3 3 1 2 0 0")
        self.assertEqual([it.replace(self.dir, "") for it in some], ["- 2 0 /away.txt", "- 1 0 /away/deep/file", "- 0 0 /empty",
                                                                     "~ 3 9 /etc/hosts", "+ 0 1 /a/new", "+ 0 9000 /a/__pycache__/x.pyc"])

    def test_condemned_is_only_what_held_still_until_then(self):
        self.start()
        self.assertEqual(self.agent.ask("condemn 1"), "condemned 1 no")
        write = lambda text: (self.agent.process.stdin.write(text.encode()), self.agent.process.stdin.flush())
        write("hold 1\ncondemn 2\ncondemn 1\nrelease\ncondemn 1\n")
        self.assertEqual([self.agent.read() for _ in range(5)],
                         ["held 1 same", "condemned 2 no", "condemned 1 yes", "released", "condemned 1 no"])
        # Held, and no word for longer than it holds still: this process goes on by itself, and it is too late.
        began = time.monotonic()
        write("hold 1\n"); self.assertEqual(self.agent.read(), "held 1 same")
        time.sleep(0.05)
        while time.monotonic() - began < 5.1:
            time.sleep(0.05)
        self.assertEqual(self.agent.ask("condemn 1"), "condemned 1 no")

    def test_a_killed_agent_leaves_nothing_held(self):
        for orders in (b"hold 1\n", b"hold 1\ncondemn 1\n"):
            goes_on = self.counting()
            # It holds this process too, so the kernel is to kill it: an alarm set before it starts stays set.
            self.agent = Agent(sys.argv[1], self.dir, os.getpid(), alarm=2)
            self.assertEqual(self.agent.ask("mark 1"), "marked 1")
            began = time.monotonic()
            self.agent.process.stdin.write(orders); self.agent.process.stdin.flush()
            self.agent.process.wait(10)
            self.assertEqual(self.agent.process.returncode, -signal.SIGALRM)
            self.assertLess(time.monotonic() - began, 3)
            self.assertTrue(goes_on())

    def test_an_older_baseline_still_answers_for_what_was_sent(self):
        self.start()
        self.assertEqual(self.agent.ask("mark 2"), "marked 2")
        self.assertEqual(self.agent.ask("outside 1"), "outside 1 no")
        self.assertEqual(self.agent.ask("outside 2"), "outside 2 no")
        self.assertEqual(self.agent.ask("outside 3"), "outside 3 no such baseline")
        self.assertEqual(self.hold("1"), "held 1 no such baseline")  # only the last is watched for changes

    def test_it_says_what_memory_costs_and_was_given(self):
        self.start()
        self.assertRegex(self.agent.ask("cost 4"), r"^cost 4 \d+$")
        before, whole = map(int, self.agent.ask("pages 0").split()[2:])
        bytearray(b"x") * (64 << 20)
        after = int(self.agent.ask("pages 0").split()[2])
        self.assertGreaterEqual(after - before, (64 << 20) // 4096 // 512)  # huge pages may serve many at once
        self.assertGreater(whole, 10_000)

    def test_a_large_file_that_was_written_leaves_memory_before_a_copy_and_stays_whole(self):
        def cached(path):
            with open(path, "rb") as file:
                size = os.fstat(file.fileno()).st_size
                there = (ctypes.c_ubyte * (size // 4096))()
                libc = ctypes.CDLL(None, use_errno=True)
                libc.mmap.restype = ctypes.c_void_p
                libc.mmap.argtypes = [ctypes.c_void_p, ctypes.c_size_t] + [ctypes.c_int] * 3 + [ctypes.c_long]
                address = libc.mmap(None, size, 1, 1, file.fileno(), 0)
                libc.mincore(ctypes.c_void_p(address), ctypes.c_size_t(size), there)
                return sum(byte & 1 for byte in there) / len(there)
        for name in ("read", "written"):
            with open(f"{self.dir}/{name}", "wb") as file:
                file.write(b"old " * (1 << 20)); file.flush(); os.fsync(file.fileno())
        self.start()
        with open(f"{self.dir}/written", "r+b") as file:
            file.write(b"new "); file.flush(); os.fsync(file.fileno())
        self.assertGreater(cached(f"{self.dir}/written"), 0.9)
        self.assertEqual(self.agent.ask("mark 2"), "marked 2")
        self.assertLess(cached(f"{self.dir}/written"), 0.1)
        self.assertGreater(cached(f"{self.dir}/read"), 0.9)
        self.assertEqual(self.hold("2"), "held 2 same")
        self.assertEqual(open(f"{self.dir}/written", "rb").read(), b"new " + b"old " * ((1 << 20) - 1))

    def test_a_quiet_machine_is_the_same(self):
        self.child("while True: time.sleep(0.01)")  # it runs, but does nothing anyone could see
        self.start()
        time.sleep(0.7)
        self.assertEqual(self.hold(), "held 1 same")

    def test_reading_is_not_a_change(self):
        self.start()
        open(f"{self.dir}/a/b/file").read(); os.listdir(self.dir)
        self.assertEqual(self.hold(), "held 1 same")

    def test_each_way_to_change_a_file(self):
        f = f"{self.dir}/a/b/file"
        ways = {
            "write": lambda: open(f, "a").write("y"), "create": lambda: open(f + "2", "w").close(),
            "remove": lambda: os.remove(f + "2"), "rename": lambda: os.rename(f, f + "3"),
            "mode": lambda: os.chmod(f + "3", 0o600), "folder": lambda: os.mkdir(f"{self.dir}/new"),
            "in the new folder": lambda: open(f"{self.dir}/new/x", "w").close(),
        }
        self.start()
        for number, (name, way) in enumerate(ways.items(), 1):
            with self.subTest(name):
                self.agent.ask(f"mark {number}")
                way()
                self.assertIn("file " + self.dir, self.hold(number))

    def test_the_name_virtax_gives_is_no_change_but_an_edit_of_the_same_file_is(self):
        os.makedirs(f"{self.dir}/etc")
        self.start()
        for name in ("hostname", "hosts"):
            open(f"{self.dir}/etc/{name}.virtax", "w").write("copy")
            os.rename(f"{self.dir}/etc/{name}.virtax", f"{self.dir}/etc/{name}")
        self.assertEqual(self.hold(), "held 1 same")
        open(f"{self.dir}/etc/hosts", "a").write("127.0.0.1 mine")
        self.assertIn("etc/hosts", self.hold())

    def test_a_write_through_a_mapping_is_seen(self):
        child = self.child("f=open('/var/tmp/already-map','w+b'); f.truncate(4096); f.flush()\n"
                           "m=mmap.mmap(f.fileno(),4096); sys.stdin.read(1); m[0:1]=b'z'; time.sleep(60)")
        self.start()
        child.stdin.write(b"g"); child.stdin.flush(); time.sleep(0.2)
        self.assertIn("wrote", self.hold())

    def test_a_process_that_starts_ends_or_writes_is_seen(self):
        for name, code, word in [("ends", "sys.stdin.read(1)", "ended"),
                                 ("writes", "sys.stdin.read(1); print('x', flush=True); time.sleep(60)", "wrote"),
                                 ("starts", "sys.stdin.read(1); os.fork(); time.sleep(60)", "started")]:
            with self.subTest(name):
                child = self.child(code)
                self.start()
                child.stdin.write(b"g"); child.stdin.flush(); time.sleep(0.2)
                self.assertIn(word, self.hold())
                self.tearDown(); self.children = []

    def test_it_speaks_up_by_itself_once(self):
        self.start()
        open(f"{self.dir}/x", "w").close()
        self.assertTrue(self.agent.read().startswith("changed 1 file"))
        open(f"{self.dir}/y", "w").close()
        self.assertIsNone(self.agent.read(0.6))

    def test_a_change_undone_is_still_a_change(self):
        self.start()
        open(f"{self.dir}/x", "w").close(); os.remove(f"{self.dir}/x")
        self.assertNotIn("same", self.hold())

    def test_an_unknown_baseline_is_a_change(self):
        self.start()
        self.assertNotIn("same", self.hold("7"))

    def test_held_processes_stand_still_and_go_on(self):
        self.child("open(D+'/n','w').close()\nn=0\nwhile True:\n n+=1; open(D+'/n','w').write(str(n)); time.sleep(0.001)")
        self.start()
        pid = self.children[0].pid
        # Nobody releases: they go on by themselves, this test included.
        began = time.monotonic()
        self.agent.process.stdin.write(b"hold 1\n"); self.agent.process.stdin.flush()
        time.sleep(0.5)
        stood = time.monotonic() - began
        self.assertGreater(stood, 4.5)
        time.sleep(0.2)
        self.assertNotIn("T", open(f"/proc/{pid}/stat").read().split(") ")[1][0])

    def test_what_was_stopped_stays_stopped(self):
        child = self.child("time.sleep(60)")
        child.send_signal(signal.SIGSTOP); time.sleep(0.1)
        self.start(); self.hold(); time.sleep(0.1)
        self.assertEqual(open(f"/proc/{child.pid}/stat").read().split(") ")[1][0], "T")

    def test_what_is_sent_out_is_seen(self):
        # A device of its own, so that something can be sent at all.
        tap = os.open("/dev/net/tun", os.O_RDWR)
        fcntl.ioctl(tap, 0x400454CA, struct.pack("16sH22x", b"already0", 0x1001))
        subprocess.check_call("ip link set lo up; ip addr add 10.77.0.1/24 dev already0; ip link set already0 up", shell=True)
        time.sleep(0.3)
        while select.select([tap], [], [], 1.5)[0]:
            os.read(tap, 2048)  # what the kernel says as the device comes up
        self.start()
        self.assertEqual(self.agent.ask("outside 1"), "outside 1 no")
        # The kernel's own housekeeping, such as looking for a router, is nobody's doing.
        raw = socket.socket(socket.AF_PACKET, socket.SOCK_RAW); raw.bind(("already0", 0))
        raw.send(b"\xff" * 6 + b"\x02" * 6 + b"\x08\x06" + bytes(28))  # "whose is this address?"
        packets = len(os.read(tap, 2048))
        self.assertGreater(packets, 0)
        self.assertEqual(self.agent.ask("outside 1"), "outside 1 no")
        self.assertEqual(self.hold(), "held 1 same")
        # Nor is talk between the machine's own programs. (Both at once count as sent: when in doubt, it was.)
        self.agent.ask("mark 1")
        inside = socket.create_server(("127.0.0.1", 0)); socket.create_connection(inside.getsockname()).close()
        self.assertEqual(self.agent.ask("outside 1"), "outside 1 no")
        self.assertEqual(self.hold(), "held 1 same")
        out = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); out.sendto(b"x", ("10.77.0.2", 9)); os.read(tap, 2048)  # a tap counts what is read from it
        self.assertEqual(self.agent.ask("outside 1"), "outside 1 something was sent")
        # A later baseline forgets it; the one before does not.
        self.agent.ask("mark 2")
        self.assertEqual(self.agent.ask("outside 2"), "outside 2 no")
        self.assertEqual(self.agent.ask("outside 1"), "outside 1 something was sent")


if __name__ == "__main__":
    if not os.environ.get(INSIDE):
        os.environ[INSIDE] = "1"
        # A PID and a network namespace of its own; init there is a shell that only waits.
        sys.exit(subprocess.call(["unshare", "--pid", "--net", "--fork", "--mount-proc", "sh", "-c",
            '"$@"; exit $?', "sh", sys.executable, *sys.argv]))
    warnings.simplefilter('ignore')
    unittest.main(warnings='ignore', argv=sys.argv[:1])
