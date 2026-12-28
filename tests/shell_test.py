"""The shell's marks and the switch between two real shells: the screen after a switch must be the screen without one.

    pip install pyte; python3 tests/shell_test.py
"""
import fcntl, os, pty, re, select, struct, tempfile, termios, time, unittest

import pyte

RC = os.path.join(os.path.dirname(__file__), "../shell/bash.sh")
ASK, CLEAR = b"\x1b[7773~\x1b[7771~", b"\x1b[7772~"
LINE = re.compile(rb"\x1b\]7771;(\d+);(.*?)\x07", re.S)
SIZE = (24, 60)


class Shell:
    def __init__(self, home, prompt=r"\w\$ ", extra=""):
        self.home = home
        os.makedirs(home, exist_ok=True)
        open(f"{home}/.bashrc", "w").write(f"PS1='{prompt}'\nbind 'set enable-bracketed-paste on'\n{extra}\n")
        self.pid, self.fd = pty.fork()
        if not self.pid:
            os.chdir(home)
            os.execvpe("bash", ["bash", "--rcfile", RC, "-i"],
                       {"HOME": home, "ALREADY_DIR": home, "TERM": "xterm", "PATH": os.environ["PATH"]})
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", *SIZE, 0, 0))
        self.wrote = b""
        self.until(b"133;B;1\x07")

    def until(self, what, wait=5):
        end = time.time() + wait
        start = getattr(self, "seen", 0)
        while (at := self.wrote.find(what, start)) < 0:
            if not select.select([self.fd], [], [], max(0, end - time.time()))[0]:
                raise AssertionError(f"no {what!r} in {self.wrote[start:]!r}")
            self.wrote += os.read(self.fd, 65536)
        self.seen = at + len(what)

    def settle(self):
        while select.select([self.fd], [], [], 0.15)[0]:
            self.wrote += os.read(self.fd, 65536)
        self.seen = len(self.wrote)

    def type(self, keys):
        os.write(self.fd, keys)

    def ask(self):
        self.type(ASK)
        self.until(b"\x1b]7771;"); self.until(b"\x07")
        number, line = LINE.findall(self.wrote)[-1]
        return int(number), line.decode()

    def close(self):
        os.close(self.fd); os.waitpid(self.pid, 0)


def screen(wrote):
    display = pyte.Screen(SIZE[1], SIZE[0]); stream = pyte.ByteStream(display)
    stream.feed(LINE.sub(b"", wrote))
    return [line.rstrip() for line in display.display], (display.cursor.x, display.cursor.y)


class Test(unittest.TestCase):
    def shell(self, **how):
        # Equal in length and look, so that screens can be compared.
        shell = Shell(tempfile.mkdtemp(), **how)
        self.addCleanup(shell.close)
        return shell

    def switched(self, keys, line, **how):
        """The screen when `keys` are typed and Enter switches to a copy that ran `line`; and the screen without."""
        original, copy, plain = (self.shell(**how) for _ in range(3))
        copy.type(CLEAR + line.encode() + ASK); copy.until(b"\x1b]7771;"); copy.until(b"\x07")
        cut = copy.seen
        self.assertEqual(LINE.findall(copy.wrote)[-1], (b"1", line.encode()))
        copy.type(b"\r"); copy.until(b"133;B;2\x07"); copy.settle()
        original.type(keys); time.sleep(0.2)
        self.assertEqual(original.ask(), (1, line))
        mine = original.wrote[:original.seen] + copy.wrote[cut:]
        plain.type(keys); time.sleep(0.2); plain.type(b"\r"); plain.until(b"133;B;2\x07"); plain.settle()
        self.assertEqual(screen(mine), screen(plain.wrote))
        return screen(mine)[0]

    def test_marks_come_in_order(self):
        shell = self.shell()
        shell.type(b"false\r"); shell.until(b"133;C;1\x07"); shell.until(b"133;D;1\x07"); shell.until(b"133;B;2\x07")

    def test_what_the_shell_remembers_is_said_once(self):
        home = tempfile.mkdtemp()
        open(f"{home}/.bash_history", "w").write("make\nsay '\x07 \x1b[31m'\nmake test\n")
        shell = Shell(home); self.addCleanup(shell.close)
        past = re.findall(rb"\x1b\]7770;([^\x07]*)\x07", shell.wrote)
        self.assertEqual(past, [b"\t make\r\n\t say ' [31m'\r\n\t make test"])
        shell.type(b"\r"); shell.until(b"133;B;2\x07")
        self.assertEqual(shell.wrote.count(b"]7770;"), 1)

    def test_the_line_is_said_as_edited(self):
        shell = self.shell(extra="history -s 'echo from history'")
        for keys, line in [(b"echo ab\x7fc", "echo ac"), (b"\x15\x1b[A", "echo from history"),
                           (b"\x15echo \xc3\xa9; x", "echo é; x"), (b"\x15", "")]:
            shell.type(keys); time.sleep(0.15)
            self.assertEqual(shell.ask(), (1, line))

    def test_in_a_history_search(self):
        shell = self.shell(extra="history -s 'echo from history'")
        shell.type(b"\x12from"); time.sleep(0.2)
        self.assertEqual(shell.ask(), (1, "echo from history"))
        self.assertNotIn(b"cannot", shell.wrote)

    def test_asking_does_not_disturb_the_line(self):
        shell = self.shell()
        shell.type(b"echo one"); shell.ask(); shell.type(b" two\r")
        shell.until(b"\x07one two\r\n")

    def test_vi_keys(self):
        shell = self.shell(extra="set -o vi")
        shell.type(b"echo hi")
        self.assertEqual(shell.ask(), (1, "echo hi"))
        shell.type(b"\x1b"); time.sleep(0.7)
        self.assertEqual(shell.ask(), (1, "echo hi"))

    def test_the_status_survives_the_marks(self):
        shell = self.shell()
        shell.type(b"(exit 3)\r"); shell.until(b"133;B;2\x07")
        shell.type(b"echo status $?\r"); shell.until(b"\x07status 3\r\n")

    def test_the_status_is_the_commands_whatever_else_runs_at_a_prompt(self):
        for extra in ("PROMPT_COMMAND='true'", "PROMPT_COMMAND='history -a; false'", "PROMPT_COMMAND=(true false)", "PROMPT_COMMAND='seen=$?'"):
            with self.subTest(extra):
                shell = self.shell(extra=extra)
                for number, (line, status) in enumerate([(b"false", 1), (b"true", 0), (b"(exit 7)", 7)], 2):
                    shell.type(line + b"\r"); shell.until(b"133;C;"); shell.until(b"133;D;"); shell.until(b"133;B;%d\x07" % number)
                    self.assertEqual(re.findall(rb"133;D;(\d+)\x07", shell.wrote)[-1], b"%d" % status)
        shell.type(b"(exit 3)\r"); shell.until(b"133;B;5\x07")
        shell.type(b"echo saw $seen\r"); shell.until(b"\x07saw 3\r\n")

    def test_a_bell_in_the_line_is_said_as_something_else(self):
        shell = self.shell()
        shell.type(b"echo a\x16\x07; echo b\x16\x1b[c"); time.sleep(0.2)
        self.assertEqual(shell.ask(), (1, "echo a\x01; echo b\x01[c"))
        shell.type(b"\r"); shell.until(b"133;C;1\x07"); shell.until(b"a\x07\r\nb\x1b[c\r\n")

    def test_the_shells_number_is_written_down_whatever_it_may_not_do(self):
        shell = self.shell(extra="set -o noclobber")
        self.assertEqual(open(f"{shell.home}/shell").read().strip(), str(shell.pid))
        home = shell.home; again = Shell(home, extra="set -o noclobber"); self.addCleanup(again.close)
        self.assertEqual(open(f"{home}/shell").read().strip(), str(again.pid))

    def test_a_switch_looks_like_no_switch(self):
        self.assertIn("hello", self.switched(b"echo hello", "echo hello"))

    def test_after_editing_in_the_middle(self):
        self.switched(b"echo helo\x1b[Dl", "echo hello")

    def test_when_the_line_wraps(self):
        long = "echo " + "word " * 25 + "end"
        self.switched(long.encode(), long)

    def test_with_a_prompt_of_two_lines_and_colour(self):
        self.switched(b"echo hello", "echo hello", prompt=r"\n\[\e[32m\]folder\[\e[0m\]\n> ")

    def test_when_the_screen_scrolls(self):
        self.switched(b"seq 1 60", "seq 1 60")

    def test_with_an_array_of_prompt_commands(self):
        self.switched(b"echo hello", "echo hello", extra="PROMPT_COMMAND=('PS1=\"new> \"' true)")


if __name__ == "__main__":
    unittest.main(warnings='ignore')
