"""Answers spike/ask_first.py as a person might: reads for some seconds, then yes, no, yes. Records it, checks it."""
import base64, gzip, json, os, pty, re, select, struct, fcntl, sys, termios, time
pid, fd = pty.fork()
if not pid:
    os.execvp("python3", ["python3", "spike/ask_first.py"])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 34, 100, 0, 0))
frames, text, began = [], "", None
def read(wait):
    global text, began
    if not select.select([fd], [], [], wait)[0]: return True
    try: got = os.read(fd, 65536).decode(errors="replace")
    except OSError: return False
    if began is None and "\x1b[2J" in got: began = time.monotonic()
    if began is not None: frames.append([round(time.monotonic() - began, 3), got])
    text += got; return bool(got)
for number, (answer, reads) in enumerate((("y", 4), ("n", 5), ("y", 3)), 1):
    end = time.monotonic() + 90
    while text.count("keep it?") < number:
        assert time.monotonic() < end and read(1), text[-3000:]
    end = time.monotonic() + reads
    while time.monotonic() < end: read(0.1)
    os.write(fd, answer.encode())
while read(30): pass
os.waitpid(pid, 0)
plain = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", re.sub(r"[^\n]*\r\x1b\[K", "", text)); print(plain)
print("CAST", base64.b64encode(gzip.compress(json.dumps(frames).encode())).decode())
assert "removes" in plain and "/shop/shop.db" in plain
assert re.search(r"at the end: .*migrate\.py.*report\.csv.*shop\.db.*\(40 files", plain), "a no left a trace, or a yes was lost"
print("CHECKED: the no left nothing, both yeses stayed")
