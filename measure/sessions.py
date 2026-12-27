"""How long a person waits in whole sessions of work, in a plain terminal and with Already.

Four kinds of work, each a script of commands with pauses between them that vary as a person's do. It begins with nothing
learned, guesses go wrong, and all waiting counts, also what copies cost. The editor is a stand-in that waits for a key and
then makes the next prepared change; the time in it is no waiting. Needs what tests/e2e_test.py needs, with a DISK of
python:3.12 (it has git, make and a C compiler).
    python3 measure/sessions.py test compile data look
"""
import os, pathlib, random, sys, time

HERE = pathlib.Path(__file__).parent
sys.path[:0] = [str(HERE.parent / "tests"), str(HERE.parent / "demo")]
from e2e_test import Terminal, Test, vx

EDITOR = """#!/bin/sh
printf 'editing %s, any key ends it ' "$1"; stty -echo -icanon; dd bs=1 count=1 >/dev/null 2>&1; stty sane; echo
n=$(cat /root/.edits 2>/dev/null || echo 0); n=$((n+1)); echo $n > /root/.edits
echo "$2 change $n" >> "$1"
"""
PRICES = """def total(prices, vat=0.075):
    return round(sum(prices) * (1 + vat), 2)
"""
TEST = """import random, unittest
from prices import total
class Test(unittest.TestCase):
    def test_many(self):
        rng = random.Random(1)
        for _ in range(9000):
            prices = [rng.randrange(1, 900) for _ in range(300)]
            self.assertGreaterEqual(total(prices), sum(prices))
    def test_none(self):
        self.assertEqual(total([]), 0)
"""
MAKEFILE = "OBJS = $(patsubst %.c,%.o,$(wildcard part*.c)) main.o\nprog: $(OBJS)\n\tcc -o $@ $(OBJS)\n%.o: %.c shared.h\n\tcc -O2 -c $<\n"


def parts():
    """C that takes a compiler a while."""
    for part in range(4):
        text = '#include "shared.h"\n'
        for number in range(220):
            text += (f"int f{part}_{number}(int a, int b) {{ int s = SEED; for (int i = 0; i < a; i++) {{ s ^= (s << {number % 7 + 1}) + b * i;"
                     f" if (s % {number + 3} == 0) s += a; switch (s & 7) {{ case 0: s++; break; case 3: s -= b; break; default: s ^= i; }} }} return s; }}\n")
        yield f"part{part}.c", text
    calls = " ^ ".join(f"f{part}_{number}(9, {number})" for part in range(4) for number in range(0, 220, 20))
    declared = "".join(f"int f{part}_{number}(int, int);" for part in range(4) for number in range(0, 220, 20))
    yield "main.c", f'#include <stdio.h>\n{declared}\nint main(void) {{ printf("%d\\n", {calls}); return 0; }}\n'
    yield "shared.h", "#define SEED 7\n"
    yield "Makefile", MAKEFILE


def files(kind):
    yield "/usr/local/bin/vim", EDITOR
    if kind == "test":
        yield from (("/root/prices.py", PRICES), ("/root/test_prices.py", TEST))
    if kind == "compile":
        yield from ((f"/root/{name}", text) for name, text in parts())
    if kind in ("data", "look"):
        import re
        said = (HERE.parent / "demo/record.py").read_text()
        for name in ("restore", "migrate", "report"):
            yield f"/root/{name}.py", re.search(rf"{name.upper()} = '{{3}}(.*?)'{{3}}", said, re.S)[1]


FIRST = "cd /root; git init -q . 2>/dev/null; git config user.email me@example.com; git config user.name me; git add -A; git commit -qm start"
WORK = {
    # Change, test, look, commit.
    "test": ["ls", "python3 -m unittest", "vim prices.py '#'", "python3 -m unittest", "vim prices.py '#'", "python3 -m unittest",
             "git diff --stat", "git commit -qam vat", "vim test_prices.py '#'", "python3 -m unittest", "cat prices.py",
             "vim prices.py '#'", "python3 -m unittest", "vim prices.py '#'", "python3 -m unittest", "git commit -qam total",
             "git log --oneline", "vim prices.py '#'", "python3 -m unittest", "git commit -qam names"],
    # Change a header, build all of it, run it.
    "compile": ["ls", "make", "./prog", "vim shared.h //", "make", "./prog", "vim part1.c //", "make", "./prog", "grep -c switch part1.c",
                "vim shared.h //", "make", "./prog", "git commit -qam seed", "vim shared.h //", "make", "./prog", "vim shared.h //",
                "make", "./prog", "git commit -qam parts"],
    # Try a migration until it is right.
    "data": ["python3 restore.py", "ls -l", "python3 migrate.py", "python3 report.py", "vim migrate.py '#'", "python3 restore.py",
             "python3 migrate.py", "python3 report.py", "vim migrate.py '#'", "python3 restore.py", "python3 migrate.py", "ls -l shop.db",
             "python3 report.py", "vim report.py '#'", "python3 report.py", "vim migrate.py '#'", "python3 restore.py", "python3 migrate.py",
             "python3 report.py"],
    # Look around in a machine: hardly anything comes twice.
    "look": ["ls", "python3 restore.py", "df -h", "ls -l shop.db", "du -sh /usr/lib", "python3 migrate.py", "gzip -k shop.db", "ls -l",
             "find / -xdev -name '*.so' | wc -l", "md5sum shop.db", "du -sh /usr/share", "gzip -t shop.db.gz", "rm shop.db.gz",
             "python3 report.py", "tar cf all.tar /usr/share", "ls -l all.tar", "md5sum all.tar", "rm all.tar", "free"],
}


def session(kind, plain):
    test = Test("test_2_a_wrong_guess_leaves_no_trace"); test._testMethodName = f"{kind}-{'plain' if plain else 'already'}"; test.setUp()
    for path, text in files(kind):
        vx("machine", "fs", "write", test.machine, path, "--mode", "755", give=text.encode())
    if plain:
        os.environ["ALREADY_NEVER"] = "1"
    test.terminal = t = Terminal(test.machine, test.state)
    os.environ.pop("ALREADY_NEVER", None)
    t.until("133;B;1\x07", 30)
    t.run(FIRST)
    rng, waits = random.Random(kind), []
    def pause(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            t.read(end - time.monotonic())
    for line in WORK[kind]:
        pause(min(12, max(0.7, rng.lognormvariate(1.1, 0.7))))  # most often about 3 s, now and then 10
        for key in line:
            t.type(key); pause(rng.uniform(0.04, 0.12))
        t.type("\r"); began = time.monotonic()
        if line.startswith("vim"):
            t.until("any key"); pause(rng.uniform(5, 12)); t.type("q"); began = None
        t.until("133;C;") if began else None
        t.until("133;B;", 90); t.until("\x07")
        waits.append((line, time.monotonic() - began if began else 0))
    events, status = t.events(), t.say("$?")
    if os.environ.get("LEARNED"):
        print(open(f"{test.state}/already/{test.machine}.history").read())
    test.tearDown()
    return waits, sum(e["what"] == "switch" for e in events), sum(e["what"] == "copy" for e in events)


for kind in sys.argv[1:] or WORK:
    plain, _, _ = session(kind, True)
    with_, used, made = session(kind, False)
    print(f"\nSESSION {kind}")
    for (line, was), (_, now) in zip(plain, with_):
        if max(was, now) >= 0.3:
            print(f"   {was:6.2f} s  {now:6.2f} s  {line}")
    was, now = (sum(wait for _, wait in it) for it in (plain, with_))
    print(f"TOTAL {kind}: {len(plain)} commands; waited {was:.1f} s plain, {now:.1f} s with Already ({(now / was - 1) * 100:+.0f}%); "
          f"{made} copies made, {used} used", flush=True)
