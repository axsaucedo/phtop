#!/usr/bin/python3
"""Exercise ending in a private ph. The terminal fixture and the CLI use different executable files."""
import contextlib
import ctypes
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
PROC = ctypes.CDLL("/usr/lib/libproc.dylib")


def executable(pid):
    buf = ctypes.create_string_buffer(4096)
    if PROC.proc_pidpath(pid, buf, len(buf)) > 0:
        return Path(os.fsdecode(buf.value)).resolve()


def until(label, probe, timeout=12):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = probe()
        if value:
            return value
        time.sleep(0.04)
    raise AssertionError(label)


@contextlib.contextmanager
def adopted(argv, env, folder):
    # The normal daemon and independent applications have launchd above them.
    # Only this test has these executable paths. Never clean up by a process name.
    launcher = """import subprocess,sys
with open('/dev/null','rb+') as null:
    p=subprocess.Popen(sys.argv[1:],stdin=null,stdout=null,stderr=null,start_new_session=True)
    print(p.pid)
"""
    pid = int(subprocess.check_output([sys.executable, "-c", launcher, *argv], env=env, cwd=folder))
    path = Path(argv[0]).resolve()
    try:
        yield pid
    finally:
        if executable(pid) == path:
            os.kill(pid, signal.SIGTERM)
            until("fixture did not exit", lambda: executable(pid) != path)


def frame(kind, data):
    return struct.pack("!cI", kind, len(data)) + data


@contextlib.contextmanager
def keyboard(sock):
    # Use the daemon's documented test-terminal hook on this private socket.
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.connect(sock)
        request = json.dumps(dict(op="ui", cols=180, rows=44, pictures=True)).encode()
        client.sendall(frame(b"J", request))
        stream = client.makefile("rb")
        try:
            kind, size = struct.unpack("!cI", stream.read(5))
            assert kind == b"J" and json.loads(stream.read(size))["ok"]

            def drain():
                with contextlib.suppress(OSError, ValueError):
                    while stream.read(4096):
                        pass

            reader = threading.Thread(target=drain, daemon=True)
            reader.start()
            yield lambda data: client.sendall(frame(b"I", data.encode()))
        finally:
            client.shutdown(socket.SHUT_RDWR)
            stream.close()


def children(root, folder, names):
    out = subprocess.run(["/bin/ps", "-axo", "pid=,ppid="], capture_output=True, text=True, check=True)
    found = {}
    for line in out.stdout.splitlines():
        pid, parent = map(int, line.split())
        if parent == root and (path := executable(pid)) and path.parent == folder and path.name in names:
            found[path.name] = pid
    return found


def copies(parent, path):
    out = subprocess.run(["/bin/ps", "-axo", "pid=,ppid="], capture_output=True, text=True, check=True).stdout
    return [pid for pid, up in (map(int, line.split()) for line in out.splitlines()) if up == parent and executable(pid) == path]


def check(folder, ph_source):
    ph = Path(shutil.copy(ph_source / "target/release/ph", folder / "ph"))
    floor = ph_source / "target/tools/release/phfake"
    assert floor.is_file()
    names = ["one", "two", "three", "four", "five"]
    agent = "codex-stand-in"  # by the beginning of its name phtop takes it for an agent
    for name in ["fixtures", *names, agent, "tab"]:
        shutil.copy(ROOT / "target/release/examples/stand-in", folder / name)
    sock = str(folder / "s")
    assert len(os.fsencode(sock)) <= 103
    # Only phtop gets the switchable socket. The controlling CLI always uses the private daemon.
    view_sock = folder / "v"
    view_sock.symlink_to(sock)
    env = dict(PATH=str(folder) + ":/bin:/usr/bin", HOME=str(folder / "home"), PH_DIR=str(folder), PH_SOCK=sock,
               PH_BIN=str(ph), PH_TERMINAL=str(executable(os.getpid())), PH_NO_PHANTOM="1",
               PH_NOTIFY_DRY=str(folder / "notice"), PH_CAFFEINATE="/usr/bin/true", PH_DEFAULT_CMD="/bin/sh")
    Path(env["HOME"]).mkdir()

    def cli(*args, check=True):
        return subprocess.run([ph, *args], cwd=folder, env=env, capture_output=True, text=True, timeout=8, check=check)

    def read(pane="End"):
        return cli("read", pane).stdout

    def panes():
        return json.loads(cli("ls", "--json").stdout)

    def state():
        return next(p["state"] for p in panes() if p["pane"] == "End")

    with adopted([ph, "daemon", sock, folder / "layout.json", folder / "log"], env, folder) as daemon:
        print(f"the private ph is program {daemon}: end it by this number if the check is killed", flush=True)
        until("private socket", lambda: Path(sock).is_socket())
        with adopted([folder / "fixtures", "one/many/40", "two", "three/later/" + agent, "four", "five/stay"], env, folder) as root:
            try:
                pids = until("five direct children", lambda: (p if len(p := children(root, folder, names)) == 5 else None))

                def living():
                    return {n for n, pid in pids.items() if executable(pid) == folder / n and
                            subprocess.run(["/bin/ps", "-p", str(pid), "-o", "stat="], capture_output=True, text=True).stdout.strip()[:1] not in ("", "Z")}

                cli("new", "-n", "End", "/usr/bin/env", "PH_SOCK=" + str(view_sock), str(ROOT / "target/release/phtop"), "--below", str(root))
                with keyboard(sock) as keys:
                    until("screen", lambda: "what it is" in read())
                    keys("t")
                    until("tree view", lambda: "as a table" in read())

                    def choose(name):
                        # Clear the previous search while editing it, preserving earlier choices.
                        keys("/" + "\x7f" * 12 + str(pids[name]) + "\r")
                        until("single row for fixture PID", lambda: any(name in line and "·" in line for line in read().splitlines()))
                        time.sleep(0.65)  # the selection guard waits after rows move
                        keys(" ")
                        until("selected owned fixture", lambda: any(name in line and "✓" in line for line in read().splitlines()))

                    def prompt(expected):
                        match = until("four-digit question", lambda: re.search(r"Type (\d{4}) to confirm", read()))
                        text = read()
                        assert {int(p) for p in re.findall(r"\|\s*(\d+)\s+\S+\s+session ", text)} == {pids[n] for n in expected}
                        assert state() == "blocked"
                        return match[1]

                    choose("two")
                    choose("four")
                    wanted = {"two", "four"}

                    # 3. Old bytes accepted with the opening key must not answer.
                    keys("xy0123456789")
                    prompt(wanted)
                    assert living() == set(names)
                    keys("y0123456789")
                    until("old answer cancels", lambda: state() != "blocked")
                    assert living() == set(names)

                    # 6. A stalled status lookup cannot leave a usable question.
                    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as silent:
                        silent.bind(str(folder / "mute"))
                        silent.listen()
                        view_sock.unlink()
                        view_sock.symlink_to(folder / "mute")
                        keys("x")
                        until("one-second refusal", lambda: "within a second" in read(), 2.5)
                        assert state() != "blocked" and living() == set(names)
                        view_sock.unlink()
                        view_sock.symlink_to(sock)

                    # Initialize the real panel with the same stand-in as ph's own checks.
                    cli("set", "panel=exec " + shlex.quote(str(floor)) + " floor")
                    keys("\x01g")
                    def find_floor():
                        for pane in panes():
                            if pane["pane"] not in ("End", "phantom") and "FLOOR" in read(pane["pane"]):
                                return pane["pane"]
                    panel = until("Floor stand-in", find_floor)
                    cli("focus", "End")
                    keys("x")
                    code = prompt(wanted)
                    # The mouse is the user's too, and neither a move nor its wheel is an answer.
                    keys("\x1b[<35;60;20M\x1b[<35;61;21M\x1b[<64;61;21M")
                    time.sleep(0.5)
                    assert prompt(wanted) == code

                    # 2. press can acknowledge the command even when ph withholds its key.
                    assert cli("send", "End", code, check=False).returncode != 0
                    for digit in code:
                        cli("press", digit, check=False)
                    assert prompt(wanted) == code and living() == set(names)

                    # 4. Try tell --yes and answer from the Floor's own process.
                    assert cli("tell", "End", "--yes", "1", code, check=False).returncode != 0
                    cli("focus", panel)
                    keys("yes End\r")
                    until("Floor refuses the answer", lambda: "no question none waits here" in read(panel))
                    cli("focus", "End")
                    assert prompt(wanted) == code and living() == set(names)

                    # 1. A complete keyboard answer must end precisely the two displayed PIDs.
                    keys(code)
                    until("both listed as ended", lambda: all(re.search(rf"ended\s+{pids[n]}\b", read()) for n in wanted))
                    assert living() == set(names) - wanted
                    keys(" ")  # dismiss the result
                    choose("five")
                    keys("x")
                    keys(prompt({"five"}))
                    until("TERM survivor", lambda: re.search(rf"stayed\s+{pids['five']}\b", read()))
                    keys("f")
                    prompt({"five"})
                    assert "SIGKILL" in read()
                    keys("y")
                    until("force cancelled", lambda: state() != "blocked")
                    assert "five" in living()
                    keys("f")
                    keys(prompt({"five"}))
                    until("force result", lambda: re.search(rf"ended\s+{pids['five']}\b", read()))
                    assert living() == {"one", "three"}
                    keys(" ")

                    # While the question stands an agent begins below the program, which the question didn't say.
                    choose("three")
                    keys("x")
                    code = prompt({"three"})
                    assert "an agent runs in this row" not in read()
                    (folder / "go").touch()
                    until("agent below the chosen program", lambda: children(pids["three"], folder, [agent]))
                    assert prompt({"three"}) == code
                    keys(code)
                    until("changed program skipped", lambda: re.search(rf"skipped\s+{pids['three']}\b", read()))
                    assert living() == {"one", "three"} and children(pids["three"], folder, [agent])
                    keys(" ")
                    keys("\x1b")  # it is still chosen

                    # With a the program and what it started are chosen at once, named in 1 question and ended, and nothing beside them.
                    pids.update(children(pids["three"], folder, [agent]))
                    keys("/" + "\x7f" * 12 + str(pids["three"]) + "\r")
                    until("the row of the family", lambda: any("three" in line and "·" in line for line in read().splitlines()))
                    time.sleep(0.65)
                    keys("a")
                    until("the family is chosen", lambda: "three is chosen with all that it started: 2 in all" in read())
                    keys("x")
                    keys(prompt({"three", agent}))
                    until("the family has ended", lambda: all(re.search(rf"ended\s+{pids[n]}\b", read()) for n in ("three", agent)))
                    assert living() == {"one"}
                    keys(" ")

                    # As a browser: 41 programs in 1 question, each with its number.
                    tabs = copies(pids["one"], folder / "tab")
                    assert len(tabs) == 40
                    keys("/" + "\x7f" * 12 + str(pids["one"]) + "\r")
                    until("the row of the browser", lambda: any("one" in line and "·" in line for line in read().splitlines()))
                    time.sleep(0.65)
                    keys("a")
                    until("all 41 are chosen", lambda: "41 in all" in read())
                    keys("x")
                    code = until("the short question", lambda: re.search(r"Type (\d{4}) to confirm", read()))[1]
                    text = read()
                    assert "40 x tab" in text and "1 x one" in text, text
                    numbers = {int(n) for line in text.splitlines() if re.fullmatch(r"[|\s\d]+", line) for n in re.findall(r"\d+", line)}
                    assert numbers == {*tabs, pids["one"]}, text
                    keys(code)
                    began = time.time()
                    until("all 41 have ended", lambda: "41 ended" in read(), 90)
                    print(f"41 programs got their signals in {time.time() - began - 3:.1f} seconds, each with its own look", flush=True)
                    assert living() == set() and not copies(pids["one"], folder / "tab") and executable(root) == folder / "fixtures"
                    keys(" ")
                    keys("q")
                    # The signals went to the chosen ones and not to the program that started them.
                    assert executable(root) == folder / "fixtures"
            finally:
                for pid in copies(children(root, folder, names).get("one"), folder / "tab"):
                    os.kill(pid, signal.SIGKILL)
                # The agent first, since without its parent it isn't found any more.
                for parent in [*children(root, folder, names).values(), root]:
                    for name, pid in children(parent, folder, [*names, agent]).items():
                        if executable(pid) == folder / name:
                            os.kill(pid, signal.SIGKILL)

        # 5. Deterministic reuse, without an operating-system race or a production test switch.
        reuse = subprocess.run(["cargo", "test", "--release", "--quiet", "ending::tests::reused_pid_and_changed_lock_never_reach_the_sender", "--", "--exact"],
                               cwd=ROOT, capture_output=True, text=True, check=True)
        assert "1 passed" in reuse.stdout


if __name__ == "__main__":
    # Without this a closed pane would end the check and leave its ph behind, which belongs to launchd by then.
    def stop(*_):
        for s in (signal.SIGTERM, signal.SIGHUP):
            signal.signal(s, signal.SIG_IGN)  # a second one would break the cleaning off
        sys.exit(1)

    for s in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(s, stop)
    with tempfile.TemporaryDirectory(prefix="e", dir=ROOT / "tmp") as tmp:
        check(Path(tmp).resolve(), Path(sys.argv[1]).resolve())
    print("All six ending checks, the separate force question and the row that changed passed.")
