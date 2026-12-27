"""demo/try.sh as someone new to it would use it: wait at the first prompt, arrow, Enter. Needs vx, VIRTAX_API and VIRTAX_API_KEY,
and ALREADY and AGENT, the two programs."""
import os, pathlib, pty, re, shutil, subprocess, tempfile, time

HERE = pathlib.Path(__file__).parent
bin_ = tempfile.mkdtemp()
shutil.copy(os.environ["ALREADY"], bin_); shutil.copy(os.environ["AGENT"], bin_)
os.environ.setdefault("DISK", "none")
from e2e_test import Terminal, vx

class Tried(Terminal):
    def __init__(self):
        fork, self.log = pty.fork, tempfile.mktemp()
        self.pid, self.fd = fork()
        if not self.pid:
            os.environ.update(PATH=f"{bin_}:{os.environ['PATH']}", XDG_STATE_HOME=bin_, TERM="xterm-256color")
            os.execvp("bash", ["bash", str(HERE.parent / "demo/try.sh")])
        import fcntl, pyte, struct, termios
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        self.wrote, self.seen = b"", 0
        self.display = pyte.Screen(100, 30); self.stream = pyte.ByteStream(self.display)

t = Tried()
t.until("133;B;1\x07", 120)
for step, said in (("restore", "orders"), ("migrate", "migrated"), ("report", "months, best")):
    took = t.until(said, 60); t.read_quiet(0.5)
    print(f"{step}: shown after {took:.1f} s |", t.lines()[-1])
    assert f"{step}.py  \u2713" in t.lines()[-1], t.lines()
    t.type("\x1b[C"); t.read_quiet(0.2); t.type("\r"); enter = time.monotonic()
    t.until("133;C;"); t.until(said); waited = time.monotonic() - enter; t.until("133;B;"); t.until("\x07")
    print(f"   Enter to result: {waited * 1000:.0f} ms")
    assert waited < 1
t.type("\x04")
while t.read(60):
    pass
print("\n".join(t.lines()[-3:]))
os.waitpid(t.pid, 0)
assert "already-try" not in vx("machine", "list"), vx("machine", "list")
