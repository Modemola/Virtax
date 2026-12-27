"""Records the same work twice on a real machine: in a plain terminal, and with Already.

The keys and the pauses between commands are scripted and the same in both; the machine, the database and all times
are real. Writes demo/plain.cast and demo/already.cast (asciinema files). Needs what tests/e2e_test.py needs.
"""
import json, os, pathlib, random, sys, tempfile, time

HERE = pathlib.Path(__file__).parent
sys.path.insert(0, str(HERE.parent / "tests"))
from e2e_test import Terminal, Test, vx

RESTORE = '''import random, sqlite3
db = sqlite3.connect("shop.db"); random.seed(1)
db.execute("drop table if exists orders"); db.execute("create table orders (id integer primary key, cents int, day text)")
db.executemany("insert into orders (cents, day) values (?, ?)",
               ((random.randrange(100, 90000), f"2026-{random.randrange(1, 13):02}-{random.randrange(1, 29):02}") for _ in range(1_000_000)))
db.commit(); print("shop.db restored: 1000000 orders")
'''
MIGRATE = '''import sqlite3
db = sqlite3.connect("shop.db"); vat = lambda cents, day: round(cents * (0.075 if day >= "2026-02" else 0.05))
db.create_function("vat", 2, vat)
db.execute("alter table orders add column vat int"); db.execute("update orders set vat = vat(cents, day)")
for index in ("day", "vat", "cents"): db.execute(f"create index by_{index} on orders ({index}, id)")
db.commit(); db.execute("vacuum")
print("migrated", db.execute("select count(vat) from orders").fetchone()[0], "orders, vat total", db.execute("select sum(vat) from orders").fetchone()[0] / 100)
'''

LOOP = ("python3 restore.py", "python3 migrate.py", "python3 report.py")
THINK = (12, 1, 1)  # seconds before each of them: once for longer, then one after the other
REPORT = '''import sqlite3
db = sqlite3.connect("shop.db")
for _ in range(6): rows = db.execute("select substr(day, 1, 7) month, count(*), sum(vat) from orders group by month order by month").fetchall()
print("report:", len(rows), "months, best", max(rows, key=lambda row: row[2])[0])
'''


def record(kind):
    test = Test("test_1_right_guesses_one_after_another"); test._testMethodName = f"demo-{kind}"; test.setUp()
    for name, text in (("restore.py", RESTORE), ("migrate.py", MIGRATE), ("report.py", REPORT)):
        vx("machine", "fs", "write", test.machine, f"/root/{name}", give=text.encode())
    os.environ["ALREADY_STEPS"] = {"one": "1"}.get(kind, "3")
    if kind == "plain":
        os.environ["ALREADY_NEVER"] = "1"  # the same terminal, that never guesses
    test.terminal = t = Terminal(test.machine, test.state, show=True)
    os.environ.pop("ALREADY_NEVER", None)
    frames, began, waits = [], None, []
    feed = t.stream.feed
    def keep(got):
        if began is not None:
            frames.append([time.monotonic() - began, "o", got.decode("utf8", "replace")])
        feed(got)
    t.stream.feed = keep
    t.until("133;B;1\x07", 30)
    t.run("cd /root; PS1=${PS1//'\\u@\\h:\\w'/shop}")
    for line in LOOP:
        t.run(line)  # the day before
    began, typing = time.monotonic(), random.Random(7)
    frames.append([0, "o", "\x1b[2J\x1b[Hshop# "])
    def pause(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            t.read(end - time.monotonic())
    for _ in range(2):
        for line, think in zip(LOOP, THINK):
            pause(think)
            for key in line:
                t.type(key); pause(typing.uniform(0.04, 0.11))
            t.type("\r"); start = time.monotonic()
            t.until("133;C;"); t.until("\r\n"); waits.append((line, time.monotonic() - start))
            t.until("133;B;"); t.until("\x07")
    pause(2)
    with open(HERE / f"{kind}.cast", "w") as out:
        out.write(json.dumps({"version": 2, "width": 100, "height": 30}) + "\n")
        for at, what, text in frames:
            out.write(json.dumps([round(at, 4), what, text]) + "\n")
    print(kind, "; ".join(f"{line}: {wait:.3f} s" for line, wait in waits), f"; all {sum(wait for _, wait in waits):.1f} s; {t.count('switch')} switches", flush=True)
    at = {(e["what"], e.get("copy")): e["at_ms"] for e in t.events()}
    for copy in range(1, 1 + t.count("copy")):
        steps = [(what, at[what, copy] - at["copy", copy]) for what in ("copied", "ahead", "switch") if (what, copy) in at]
        print(f"   copy {copy}, ms after it was asked for:", steps)
    test.tearDown()


BIG_ORDER = ("import sqlite3; db = sqlite3.connect('/root/shop.db'); "
             "db.execute(\"update orders set vat = 1000000000 where id = (select min(id) from orders where day like '2026-07%')\"); db.commit()")


def record_changed():
    """The guess is there; then a big order comes in from elsewhere, and what was guessed is no longer so."""
    test = Test("test_1_right_guesses_one_after_another"); test._testMethodName = "demo-changed"; test.setUp()
    for name, text in (("restore.py", RESTORE), ("migrate.py", MIGRATE), ("report.py", REPORT)):
        vx("machine", "fs", "write", test.machine, f"/root/{name}", give=text.encode())
    os.environ["ALREADY_STEPS"] = "1"
    test.terminal = t = Terminal(test.machine, test.state, show=True)
    frames, began, feed = [], time.monotonic(), t.stream.feed
    at = lambda: round(time.monotonic() - began, 4)
    def keep(got):
        frames.append([at(), "o", got.decode("utf8", "replace")]); feed(got)
    t.stream.feed = keep
    def shows(what, wait=40):
        end = time.monotonic() + wait
        while not any(what in line for line in t.lines()[-1:]):
            assert time.monotonic() < end, (what, t.lines(), t.events())
            t.read(0.1)
    def pause(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            t.read(end - time.monotonic())
    t.until("133;B;1\x07", 30)
    t.run("cd /root; PS1=${PS1//'\\u@\\h:\\w'/shop}")
    for line in (*LOOP[:2], *("python3 report.py", "ls") * 3):
        t.run(line, think=4)
    frames.append([at(), "o", "\x1b[2J\x1b[Hshop# "]); frames.append([at(), "m", "start"])
    shows("best 2026-03"); pause(3)
    frames.append([at(), "m", "order"])
    moved = os.path.exists(f"{test.state}/already/{test.machine}")
    vx("machine", "exec", test.now() if moved else test.machine, "--", "python3", "-c", BIG_ORDER)
    frames.append([at(), "m", "ordered"])
    t.happens("discard", 1); pause(3)
    assert "best 2026" not in t.lines()[-1], t.lines()
    frames.append([at(), "m", "typing"])
    for key in "python3 report.py":
        t.type(key); pause(0.08)
    t.type("\r"); t.until("133;C;"); t.until("133;B;"); t.until("\x07"); pause(2)
    assert "best 2026-07" in t.lines()[-2], t.lines()
    print("changed:", "; ".join(" ".join(str(v) for v in e.values()) for e in t.events()), flush=True)
    with open(HERE / "changed.json", "w") as out:
        json.dump(frames, out)
    test.tearDown()


for kind in sys.argv[1:] or ("plain", "already"):
    record_changed() if kind == "changed" else record(kind)
