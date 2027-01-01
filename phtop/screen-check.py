#!/usr/bin/python3
"""The real screen over programs that this check starts itself, with made-up sessions: is each one in the right row, stay the rows in
their place while 2 of 5 are chosen, and does no key end a program? It signals only its own programs. Last it measures the cost.

    screen-check.py            the check
    screen-check.py --cost     only the cost, on the whole Mac for 40 seconds. Shows no row"""
import fcntl, json, os, pty, re, select, shutil, struct, subprocess, sys, tempfile, termios, time

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PHTOP = HERE + "/target/release/phtop"
W, H = 132, 30


class Screen:
    """phtop in a terminal of its own. It writes whole lines, so a picture is the last text of each line."""

    def __init__(self, args, env):
        self.lines, self.raw = [""] * H, b""
        self.pid, self.fd = pty.fork()
        if not self.pid:
            os.execve(PHTOP, [PHTOP, *args], env)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", H, W, 0, 0))

    def read(self, seconds):
        end = time.time() + seconds
        while (left := end - time.time()) > 0:
            if select.select([self.fd], [], [], left)[0]:
                try:
                    self.raw += os.read(self.fd, 65536)
                except OSError:
                    return
                *whole, self.raw = self.raw.split(b"\x1b[?2026l")
                for f in whole:
                    for n, text in re.findall(r"\x1b\[(\d+);1H(.*?)(?=\x1b\[\d+;1H|$)", f.decode(), re.S):
                        if int(n) <= H:
                            self.lines[int(n) - 1] = re.sub(r"\x1b\[[0-9;]*m", "", text).rstrip()

    def until(self, what, ok, seconds=15):
        end = time.time() + seconds
        while not ok():
            if time.time() > end:
                raise AssertionError(what + "\n" + "\n".join(self.lines))
            self.read(0.1)

    def type(self, keys):
        os.write(self.fd, keys.encode())
        self.read(0.3)

    def row(self, name):
        return next((i for i, line in enumerate(self.lines) if re.search(rf"\b{name}\b", line)), None)

    def end(self):
        """Seconds of the processor, with ps and ph that it started."""
        os.write(self.fd, b"q")
        for _ in range(100):
            self.read(0.05)
            pid, code, use = os.wait4(self.pid, os.WNOHANG)
            if pid:
                assert code == 0, code
                return use.ru_utime + use.ru_stime, use.ru_maxrss / 1048576
        os.kill(self.pid, 9)
        os.waitpid(self.pid, 0)
        raise AssertionError("q didn't close it")


def cost():
    s, t = Screen([], {**os.environ, "COLORTERM": "truecolor"}), time.time()
    s.read(40)
    took, mb = s.end()
    share = 100 * took / (time.time() - t)
    print(f"cost: {share:.1f}% of a core over 40 seconds, {mb:.0f} MB, load {os.getloadavg()[0]:.0f}")
    return share


def alive(pids):
    return [subprocess.run(["ps", "-o", "stat=", "-p", str(p)], capture_output=True, text=True).stdout.strip()[:1] not in ("", "Z") for p in pids]


def check(d):
    # The names are those that macOS gives, so each program is a copy of the stand-in under its name.
    os.makedirs(d + "/bin")
    for name in ("agent", "ph", "test-shop", "builder", "one", "two", "three", "four", "five"):
        shutil.copy(HERE + "/target/release/examples/stand-in", d + "/bin/" + name)
    start = lambda name, *below: subprocess.Popen([d + "/bin/" + name, *below], start_new_session=True, stdin=subprocess.DEVNULL)
    mine = {"lantern-shop": start("agent", "test-shop/busy"), "harbour-map": start("agent", "ph/builder"),
            "glass-works": start("agent", "one", "two", "three", "four", "five")}
    ph = start("ph")
    try:
        os.makedirs(d + "/home/.claude/sessions")
        os.makedirs(d + "/ph/plugins-data/phtop")
        about = {"lantern-shop": ("working", "y12, the basket"), "harbour-map": ("working", "k7a, the ferries"), "glass-works": ("done", "")}
        for name, p in mine.items():
            json.dump({"pid": p.pid, "sessionId": "id-" + name}, open(f"{d}/home/.claude/sessions/{p.pid}.json", "w"))
        json.dump([{"pane": n, "session": "id-" + n, "state": s, "about": a} for n, (s, a) in about.items()], open(d + "/ls", "w"))
        json.dump({"t": time.time(), "connect": [0.04, 0.03], "guard": {"holds": False}}, open(d + "/ph/plugins-data/phtop/now.json", "w"))
        json.dump({"mode": "trial", "minutes": 12}, open(d + "/ph/plugins-data/phtop/state.json", "w"))
        with open(d + "/ph.sh", "w") as f:
            f.write(f"#!/bin/sh\ncat '{d}/ls'\n")
        os.chmod(d + "/ph.sh", 0o755)
        env = {"HOME": d + "/home", "PH_DIR": d + "/ph", "PH_BIN": d + "/ph.sh", "PATH": "/usr/bin:/bin", "TERM": "xterm-256color", "COLORTERM": "truecolor"}
        s = Screen(["--below", str(os.getpid())], env)
        has = lambda name, *words: s.row(name) is not None and all(w in s.lines[s.row(name)] for w in words)
        s.until("the first table", lambda: has("one", "glass-works") and has("test-shop", "lantern-shop", "y12"))
        s.until("the guard's words", lambda: "on trial, minute 12 of 60, and holds no run" in s.lines[4] and "0.04 s" in s.lines[2])
        s.until("a run in ph heavy", lambda: has("builder", "harbour-map", "in ph heavy"))
        s.until("a run past ph heavy", lambda: has("test-shop", "past ph heavy"))
        s.until("an agent that rests", lambda: any("agent" in line and "glass-works" in line and "resting" in line for line in s.lines))
        fives = ["one", "two", "three", "four", "five"]
        pids = [int(x) for x in subprocess.run(["pgrep", "-g", str(mine["glass-works"].pid)], capture_output=True, text=True).stdout.split()]
        assert len(pids) == 6, pids
        picture = lambda: "\n".join(line for line in s.lines)

        assert all(re.search(rf"\b{p}\b", picture()) for p in pids if p != mine["glass-works"].pid), "the number of each\n" + picture()
        assert "Compressed" in s.lines[2], picture()
        s.read(1)  # a click just after the rows changed places chooses nothing
        for name in ("two", "four"):
            s.until(f"{name} is chosen", lambda: "✓" in s.lines[s.row(name)] or s.type(f"\x1b[<0;9;{s.row(name) + 1}M"), 12)
        s.until("2 are chosen", lambda: "2 chosen" in s.lines[H - 2])
        places = {n: s.row(n) for n in fives}
        s.type("\x1b[<0;9;%dM" % (next(i for i, line in enumerate(s.lines) if "ph itself" in line) + 1))
        assert "can't be chosen" in s.lines[H - 2], picture()
        s.read(5)
        assert places == {n: s.row(n) for n in fives}, "the rows moved while 2 were chosen\n" + picture()
        assert [("✓" in s.lines[s.row(n)]) for n in fives] == [False, True, False, True, False], picture()
        shown = picture()
        s.type("x")
        assert "phtop ends no program" in s.lines[H - 2], picture()
        s.type("yf")
        time.sleep(0.5)
        assert all(alive(pids)), "a program ended"
        s.type("\x1b")
        s.until("nothing is chosen", lambda: "chosen" not in s.lines[H - 2])

        s.type("/")
        s.type("harbour")
        assert "keeps it" in s.lines[H - 1], picture()
        s.until("only what was looked for", lambda: has("builder") and s.row("two") is None)
        s.type("\x1b")
        s.type("t")
        s.until("the tree", lambda: has("one", "└"))
        s.type("t")
        s.until("the table once more", lambda: has("one") and "└" not in picture())
        s.type("/")
        s.type(str(mine["glass-works"].pid) + "\r")
        s.until("only the agent", lambda: "1 rows" in s.lines[H - 2])
        s.read(1)
        s.type("a")
        s.until("the agent and its 5", lambda: "6 in all" in s.lines[H - 2] and sum("✓" in line for line in s.lines) == 6)
        assert all(has(n, "✓", "└") for n in fives) and s.row("builder") is not None, picture()
        s.read(1)
        s.type("a")
        s.until("let go again", lambda: "let go" in s.lines[H - 2] and "✓" not in picture())
        assert all(alive(pids)), "a program ended"
        s.type("t")
        s.until("the table again", lambda: has("one") and "└" not in picture())
        s.type(f"\x1b[<0;6;{s.lines.index(next(x for x in s.lines if 'Runs for' in x)) + 1}M")
        names = [m[1] for line in s.lines if (m := re.match(r".. *(?:·|✓)? *([a-z-]+)", line)) and m[1] in fives]
        assert names == sorted(fives), "a click on Program sorts by it\n" + picture()
        s.type("\x1b[H")
        s.type("\r")
        s.until("what it is", lambda: "╭" in picture() and "It has run for" in picture())
        s.type("\x1b")
        s.type("?")
        s.until("the keys", lambda: "The keys" in picture())
        s.type("\x1b")
        s.end()
        return shown
    finally:
        for p in [*mine.values(), ph]:  # each leads a group of its own, with only what it started
            if p.poll() is None:
                os.killpg(p.pid, 9)
            p.wait()


if __name__ == "__main__":
    if sys.argv[1:] == ["--cost"]:
        sys.exit(cost() > 3)
    with tempfile.TemporaryDirectory(dir=HERE + "/tmp") as d:
        shown = check(d)
    with open(HERE + "/tmp/screen.txt", "w") as f:
        f.write(shown + "\n")
    print("the screen: green. 2 of 5 were chosen, and no program ended. The picture is in tmp/screen.txt")
