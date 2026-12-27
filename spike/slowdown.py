"""What makes a machine slow after a point is taken of it, or in a machine started from one? Each condition on new machines."""
import json, os, re, subprocess, sys, time
DISK = os.environ["DISK"]
WORK = r'''
import json, os, sqlite3, time, random
def ticks():
    f = open("/proc/stat").readline().split(); return [int(x) for x in f[1:9]]
def took(out, name, work):
    b, u = time.monotonic(), os.times(); work(); v = os.times()
    out[name] = round(time.monotonic() - b, 2); out[name + "_cpu"] = round(v[0] + v[1] - u[0] - u[1], 2)
out = {}
def write():
    with open("big", "wb") as f:
        for _ in range(100): f.write(bytes(1 << 20))
def sync(): fd = os.open("big", os.O_RDONLY); os.fsync(fd)
def restore():
    db = sqlite3.connect("shop.db"); random.seed(1)
    db.execute("drop table if exists orders"); db.execute("create table orders (id integer primary key, cents int, day text)")
    db.executemany("insert into orders (cents, day) values (?, ?)", ((random.randrange(100, 90000), "2026") for _ in range(600_000)))
    db.commit()
took(out, "memory200", lambda: bytearray(b"x") * (200 << 20))
took(out, "filewrite100", write); took(out, "fsync100", sync); took(out, "restore", restore)
print(json.dumps(out))
'''
def vx(*w, give=None):
    r = subprocess.run(["vx", *w], capture_output=True, input=give, timeout=180)
    if r.returncode: raise SystemExit(f"{w}: {r.stderr.decode()}")
    return r.stdout.decode()
def ident(k, t): return re.search(k + r"_[0-9a-f]+", t)[0]
def answers(m):
    while subprocess.run(["vx", "machine", "exec", m, "--", "true"], capture_output=True).returncode: time.sleep(0.02)
def written():
    return sum(int(l.split()[9]) for l in open("/proc/diskstats") if re.search(r" (sd[a-z]|nvme\d+n\d+|vd[a-z]) ", l)) // 2048
def work(m):
    w = written(); out = json.loads(vx("machine", "exec", m, "--", "sh", "-c", "cd /root; python3 /root/work.py")); out["host_wrote_MB"] = written() - w
    return out
def point(m):
    t = time.monotonic(); text = vx("machine", "capture", m, "--name", "p"); return ident("pnt", text), ident("dsk", text), time.monotonic() - t
def copy(p, d):
    c = ident("dsk", vx("disk", "copy", d)); f = ident("mch", vx("machine", "create", c, "--point", p, "--name", "copy")); answers(f); return f
def run(kind):
    m = ident("mch", vx("machine", "create", ident("dsk", vx("disk", "copy", DISK)), "--name", "m", "--cpus", "2", "--memory", "1G", "--", "sleep", "infinity"))
    answers(m); vx("machine", "fs", "write", m, "/root/work.py", give=WORK.encode())
    work(m); work(m); print(f"{kind:14} before", work(m), flush=True)
    note, at = "", m
    if kind != "nothing":
        p, d, took = point(m); note = f"capture {took:.2f} s"
        if kind == "captured-rest": time.sleep(12)
        if kind == "captured-gone": vx("point", "remove", p)
        if kind.startswith("copy"):
            t = time.monotonic()
            if kind != "copy-unready": vx("point", "wait", p)
            note += f", ready {time.monotonic() - t:.2f} s"; t = time.monotonic(); at = copy(p, d); note += f", copy answers {time.monotonic() - t:.2f} s"
            if kind == "copy-rest": time.sleep(12)
            if kind == "copy-again": point(at)
    print(f"{kind:14} after ", work(at), note); print(f"{kind:14} again ", work(at), flush=True)
    for x in {m, at}: vx("machine", "stop", x, "--force"); vx("machine", "remove", x)
for kind in sys.argv[1:]: run(kind)
