"""Prototype: an agent asks before it runs a command, and while you read, the command has already run in a copy of the
machine. You see what it did, then say yes (the agent goes on in the copy) or no (the copy is removed).

    DISK=dsk_... python3 spike/ask_first.py          # you answer
A spike: no way out for any machine, one command at a time, and it does not check that the machine stayed the same.
"""
import json, os, re, select, subprocess, sys, termios, threading, time, tty

DIM, BOLD, RED, GREEN, END = "\x1b[2m", "\x1b[1m", "\x1b[31m", "\x1b[32m", "\x1b[0m"

# Runs in the copy: what the files are before and after, and the command between. It is all in memory by then, so it can
# still tell when the command removed everything.
WATCH = r'''
import json, os, subprocess, sys, time
def look():
    out = {}
    for top, dirs, files in os.walk("/"):
        if top == "/": dirs[:] = [d for d in dirs if d not in ("proc", "sys", "dev", "run")]
        for name in files:
            path = os.path.join(top, name)
            try: s = os.lstat(path)
            except OSError: continue
            out[path] = (s.st_size, s.st_mtime_ns, s.st_ino, s.st_mode)
    return out
was = look(); t = time.monotonic()
done = subprocess.run(["bash", "-c", sys.argv[1]], cwd="/shop", stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
took = time.monotonic() - t; now = look()
print(json.dumps(dict(took=took, status=done.returncode, said=done.stdout.decode(errors="replace")[-4000:],
    new=[[p, now[p][0]] for p in now if p not in was], gone=[[p, was[p][0]] for p in was if p not in now],
    changed=[[p, was[p][0], now[p][0]] for p in now if p in was and now[p] != was[p]])))
'''


def vx(*words, give=None):
    done = subprocess.run(["vx", *words], capture_output=True, input=give, timeout=120)
    if done.returncode:
        raise RuntimeError(f"vx {words[:4]}: {done.stderr.decode()}")
    return done.stdout.decode()


def ident(kind, text):
    return re.search(kind + r"_[0-9a-f]+", text)[0]


def answers(machine):
    end = time.monotonic() + 30
    while subprocess.run(["vx", "machine", "exec", machine, "--", "true"], capture_output=True).returncode:
        if time.monotonic() > end:
            raise RuntimeError(f"{machine} does not answer")
        time.sleep(0.02)


def remove(machine, point=None):
    for words in (["machine", "stop", machine, "--force"], ["machine", "remove", machine, "--disks", "boot"], *([["point", "remove", point]] if point else [])):
        subprocess.run(["vx", *words], capture_output=True)


class Try:
    """A command in a copy, begun at once."""

    def __init__(self, machine, command):
        self.machine, self.command, self.copy, self.point, self.did, self.error = machine, command, None, None, None, None
        self.thread = threading.Thread(target=self.run, daemon=True); self.thread.start()

    def run(self):
        try:
            text = vx("machine", "capture", self.machine, "--name", "ask"); self.point = ident("pnt", text); disk = ident("dsk", text)
            vx("disk", "wait", disk)
            self.copy = ident("mch", vx("machine", "create", ident("dsk", vx("disk", "copy", disk)), "--point", self.point, "--name", "ask"))
            answers(self.copy)
            self.did = json.loads(vx("machine", "exec", self.copy, "--", "python3", "-c", WATCH, self.command))
        except Exception as error:
            self.error = error


def size(n):
    return f"{n / 1e6:.1f} MB" if n >= 1e5 else f"{n / 1e3:.1f} kB"


def told(did):
    """What it did, in a few lines, the worst first."""
    lines = [f"{DIM}│{END} {line}" for line in did["said"].strip().splitlines()[-4:]] or [f"{DIM}│ (it said nothing){END}"]
    gone, new, changed = did["gone"], did["new"], did["changed"]
    if gone:
        few = ", ".join(p for p, _ in sorted(gone, key=lambda it: -it[1])[:3])
        lines.append(f"{RED}{BOLD}- removes {len(gone)} file{'s' * (len(gone) != 1)}, {size(sum(n for _, n in gone))}{END}{RED}: {few}{', ...' * (len(gone) > 3)}{END}")
    for p, a, b in changed[:3]:
        lines.append(f"~ changes {p}, {size(a)} -> {size(b)}")
    for p, n in new[:3]:
        lines.append(f"{GREEN}+ makes {p}, {size(n)}{END}")
    more = max(0, len(changed) - 3) + max(0, len(new) - 3)
    return lines + ([f"{DIM}  and {more} more{END}"] if more else []) + ([] if gone or new or changed else [f"{DIM}  no file changed{END}"])


def key(wait):
    if select.select([sys.stdin], [], [], wait)[0]:
        return os.read(0, 1).decode(errors="replace").lower()


def ask(machine, why, command):
    """Answers which machine the agent goes on in, and whether it was allowed."""
    out = lambda text: (sys.stdout.write(text.replace("\n", "\r\n")), sys.stdout.flush())
    out(f"\n{BOLD}● Agent:{END} {why}\n  {BOLD}wants to run{END}  {command}\n")
    began, it, answer = time.monotonic(), Try(machine, command), None
    while it.thread.is_alive() and answer != "n":
        out(f"\r\x1b[K  {DIM}trying it in a copy... {time.monotonic() - began:.1f} s{END}   run it? [y/n] {answer or ''}")
        answer = key(0.1) if answer != "y" else (time.sleep(0.1), "y")[1]
        answer = answer if answer in ("y", "n") else None
    out("\r\x1b[K")
    if answer != "n":
        if it.error:
            raise it.error
        did = it.did; good = did["status"] == 0
        out(f"  {GREEN if good else RED}{'✓' if good else '✗'} it ran in a copy for {did['took']:.1f} s{'' if good else ', and failed with ' + str(did['status'])}{END} {DIM}(your machine is as it was){END}\n")
        out("".join(f"  {line}\n" for line in told(did)))
        if answer is None:
            out(f"  {BOLD}keep it? [y/n]{END} ")
            while (answer := key(60)) not in ("y", "n"):
                pass
    said = time.monotonic()
    if answer == "y":
        threading.Thread(target=remove, args=(machine,)).start()
        out(f"y\n  {GREEN}kept: the agent goes on after {(time.monotonic() - said) * 1000:.0f} ms, not {it.did['took']:.1f} s{END}\n")
        return it.copy, True
    out(f"n\n  {DIM}thrown away: nothing happened{END}\n")
    def clear():
        it.thread.join()
        if it.copy: remove(it.copy, it.point)
    threading.Thread(target=clear).start()
    return machine, False


STEPS = [("The orders have no VAT yet. I'll migrate the database.", "python3 migrate.py"),
         ("The migration left old build files. I'll clean them up.", "cd bulid; rm -rf *"),
         ("Let me check the report still works.", "python3 report.py")]


def main():
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "demo")); os.environ.setdefault("ALREADY", "-")
    text = open(os.path.join(sys.path[0], "record.py")).read()
    script = lambda name: re.search(rf"^{name} = '''(.*?)'''", text, re.S | re.M)[1].encode()
    machine = ident("mch", vx("machine", "create", ident("dsk", vx("disk", "copy", os.environ["DISK"])), "--name", "agent", "--cpus", "2", "--memory", "1G", "--", "sleep", "infinity"))
    answers(machine); vx("machine", "exec", machine, "--", "mkdir", "-p", "/shop/build")
    # What the report does besides: the kind of thing one does not read in the command.
    report = script("REPORT") + b'import os, time\nopen("report.csv", "w").write("\\n".join(map(str, rows)))\n'
    for name, body in (("restore.py", script("RESTORE")), ("migrate.py", script("MIGRATE")), ("report.py", report)):
        vx("machine", "fs", "write", machine, f"/shop/{name}", give=body)
    vx("machine", "exec", machine, "--", "sh", "-c", "cd /shop && python3 restore.py && for i in $(seq 40); do echo $i > build/$i.o; done; sync")
    before = termios.tcgetattr(0); tty.setcbreak(0)
    print("\x1b[2J\x1b[H", end="", flush=True)
    try:
        for why, command in STEPS:
            machine, _ = ask(machine, why, command)
        left = vx("machine", "exec", machine, "--", "sh", "-c", "ls /shop; ls /shop/build | wc -l").split()
        print(f"\r\n{DIM}/shop at the end: {' '.join(left[:-1])} ({left[-1]} files in build){END}\r\n", flush=True)
    finally:
        termios.tcsetattr(0, termios.TCSADRAIN, before)
        for thread in threading.enumerate():
            if thread is not threading.main_thread() and not thread.daemon: thread.join()
        remove(machine)


if __name__ == "__main__":
    main()
