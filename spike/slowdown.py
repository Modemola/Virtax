"""What makes a machine slow after a point is taken of it, or in a machine started from one? Each condition on new machines."""
import json, os, re, subprocess, sys, time
DISK = os.environ["DISK"]
sys.path.insert(0, "demo")
rec = open("demo/record.py").read()
script = lambda name: re.search(rf"{name} = '{{3}}(.*?)'{{3}}", rec, re.S)[1]
WORK = r"""
import json, subprocess, time
def ticks(): return [int(x) / 100 for x in open("/proc/stat").readline().split()[1:9]]
def disk(): l = [l.split() for l in open("/proc/diskstats") if l.split()[2] == "vda"]; return [int(l[0][i]) for i in (9, 12, 7)] if l else [0, 0, 0]
import sys
out = {}
for name in sys.argv[1:]:
    b, t, d = time.monotonic(), ticks(), disk(); subprocess.run(["python3", f"/root/{name}.py"], cwd="/root", stdout=subprocess.DEVNULL)
    v, e = ticks(), disk()
    out[name] = f"{time.monotonic() - b:.1f} s (user {v[0]-t[0]:.1f} kernel {v[2]-t[2]:.1f} waits for disk {v[4]-t[4]:.1f} stolen {v[7]-t[7]:.1f}; wrote {(e[0]-d[0])//2048} MB, disk busy {(e[1]-d[1])/1000:.1f} s)"
print("; ".join(f"{k} {v}" for k, v in out.items()))
"""
def vx(*w, give=None):
    r = subprocess.run(["vx", *w], capture_output=True, input=give, timeout=180)
    if r.returncode: raise SystemExit(f"{w}: {r.stderr.decode()}")
    return r.stdout.decode()
def ident(k, t): return re.search(k + r"_[0-9a-f]+", t)[0]
def answers(m):
    while subprocess.run(["vx", "machine", "exec", m, "--", "true"], capture_output=True).returncode: time.sleep(0.02)
def written():
    return sum(int(l.split()[9]) for l in open("/proc/diskstats") if re.search(r" (sd[a-z]|nvme\d+n\d+|vd[a-z]) ", l)) // 2048
def work(m, *names):
    w = written(); said = vx("machine", "exec", m, "--", "python3", "/root/work.py", *names).strip()
    return f"{said}; the host wrote {written() - w} MB"
def point(m):
    t = time.monotonic(); text = vx("machine", "capture", m, "--name", "p"); return ident("pnt", text), ident("dsk", text), time.monotonic() - t
def copy(p, d):
    c = ident("dsk", vx("disk", "copy", d)); f = ident("mch", vx("machine", "create", c, "--point", p, "--name", "copy")); answers(f); return f
def run(kind):
    m = ident("mch", vx("machine", "create", ident("dsk", vx("disk", "copy", DISK)), "--name", "m", "--cpus", "2", "--memory", "1G", "--", "sleep", "infinity"))
    answers(m); vx("machine", "fs", "write", m, "/root/work.py", give=WORK.encode())
    for name in ("RESTORE", "MIGRATE"): vx("machine", "fs", "write", m, f"/root/{name.lower()}.py", give=script(name).encode())
    work(m, "restore", "migrate"); print(f"{kind:14} before", work(m, "restore", "migrate"), flush=True)
    note, at = "", m
    drop = lambda: vx("machine", "exec", at, "--", "sh", "-c", "sync; echo 1 > /proc/sys/vm/drop_caches")
    if kind == "drop-captured": drop()
    if kind != "nothing":
        p, d, took = point(m); note = f"capture {took:.2f} s"
        if kind == "captured-rest": time.sleep(20)
        if kind == "captured-gone": vx("point", "remove", p)
        if kind.startswith("copy"): t = time.monotonic(); vx("disk", "wait", d); at = copy(p, d); note += f", copy answers {time.monotonic() - t:.2f} s"
        if kind == "copy-rest": time.sleep(20)
        if kind == "copy-alone": vx("machine", "stop", m, "--force")
    for _ in range(50):
        if "running" in vx("machine", "get", at): break
        time.sleep(0.1)
    if kind == "captured-drop": drop()
    print(f"{kind:14} after ", work(at, "restore"), note, flush=True); print(f"{kind:14} again ", work(at, "migrate", "restore"), flush=True)
    for x in {m, at}: vx("machine", "stop", x, "--force")
for kind in sys.argv[1:]: run(kind)
