#!/usr/bin/python3
"""Checks the guard with the real `ph heavy`, in a folder of its own and with a stand-in phantom. Takes about 4 minutes and no core.
Nothing reaches the real phantom or the real places of ph heavy. It needs a Mac with room, since ph heavy looks at the real one.

    check.py --quick         only what needs no ph heavy"""
import json, os, re, resource, signal, subprocess, sys, tempfile, time, types

HERE = os.path.dirname(os.path.abspath(__file__))
X = tempfile.mkdtemp(prefix="guard-", dir=os.path.join(HERE, "..", "tmp") if os.path.isdir(os.path.join(HERE, "..", "tmp")) else None)
HEAVY, HEARD, STANDIN = X + "/heavy", X + "/heard", X + "/stand-in"
os.makedirs(HEAVY)
open(HEARD, "w").close()
with open(STANDIN, "w") as h:
    h.write(f'#!/bin/sh\nprintf "%s\\n" "$1" >> "{HEARD}"\n')
os.chmod(STANDIN, 0o755)
os.environ.update(HEAVY_DIR=HEAVY, GUARD_DATA=X + "/data", GUARD_TELL=STANDIN)
sys.path.insert(0, HERE)
import guard

bad = runs = 0


def ok(what, so, more=""):
    global bad
    bad += not so
    print("ok  " if so else "FAIL", what, more if not so else "", flush=True)


def run():
    """What it says goes into a file, so that it can be read while it waits."""
    global runs
    runs += 1
    p = subprocess.Popen([guard.PH, "heavy", "echo", "ran"], stdout=open(f"{X}/out{runs}", "w"), stderr=open(f"{X}/err{runs}", "w"))
    p.n = runs
    return p


def ended(p, secs):
    try:
        p.wait(timeout=secs)
    except subprocess.TimeoutExpired:
        pass
    return "ran" in open(f"{X}/out{p.n}").read(), open(f"{X}/err{p.n}").read().strip()


def minute(**more):
    return {"t": time.time(), "load": 60, "pressure": 1, "connect": [0.1, 0.1], "rows": {}, **more}


heard = lambda: open(HEARD).read().splitlines()
calm = HEAVY + "/calm"

# 0. Without ph heavy: what the phantom hears is so
tells = guard.Rules()
guard.act(tells, minute(pressure=2, load=200))
guard.act(tells, minute(load=200))
ok("it says that runs wait, also in the quiet minutes before it lets go", "lets new runs of ph heavy wait" in heard()[-1], heard())
with open(calm, "w") as h:
    h.write("50 1 40 for a test\n")
tells = guard.Rules()
[guard.act(tells, minute(pressure=2, load=200)) for _ in range(2)]
ok("it doesn't say so when somebody else's calm stands", "runs of ph heavy wait" not in heard()[-1] and "somebody else" in heard()[-1], heard())
os.remove(calm)

# What can't be written holds nobody up, and leaves nothing behind that would be taken for somebody else's
real, guard.CALM = guard.CALM, X + "/not-there/calm"
tells, before = guard.Rules(), len(heard())
try:
    [guard.act(tells, minute(pressure=2, load=200)) for _ in range(2)]
except OSError:
    pass
guard.CALM = real
ok("a calm that can't be written doesn't keep the phantom from hearing of the load", len(heard()) == before + 1)
size = resource.getrlimit(resource.RLIMIT_FSIZE)
resource.setrlimit(resource.RLIMIT_FSIZE, (0, size[1]))  # as on a full disk: the file is made, and its words don't fit
try:
    guard.act(guard.Rules(), minute(pressure=2))
except OSError:
    pass
resource.setrlimit(resource.RLIMIT_FSIZE, size)
guard.act(guard.Rules(), minute(pressure=2))
ok("after a full disk it can hold again", guard.ours() is True and os.listdir(HEAVY) == ["calm"], os.listdir(HEAVY))
os.remove(calm)

# The whole round, with made-up minutes: a number that fails and a disk that is full don't end it
def round_of(n, data, held_gb):
    before, guard.DATA, guard.connect, guard.held_gb = len(heard()), data, lambda: [0.1, 0.1], held_gb
    sys.modules["measure"] = types.SimpleNamespace(minutes=lambda: (minute(load=200) for _ in range(n)))
    try:
        guard.main()
    except OSError as e:
        print("     it ended:", type(e).__name__)
    return len(heard()) - before


def late():
    raise subprocess.TimeoutExpired("top", 30)


kept = guard.DATA, guard.connect, guard.held_gb
ok("without what programs hold the rules go on", round_of(2, X + "/data-top", late) == 1)
os.makedirs(X + f"/data-full/guard-{time.strftime('%Y-%m-%d', time.gmtime())}.jsonl")  # a folder of that name: nothing can be written there
ok("without a place for its numbers it goes on", round_of(2, X + "/data-full", lambda: 1.0) == 1)
guard.DATA, guard.connect, guard.held_gb = kept
del sys.modules["measure"]

# A program can write its whole command line where its name stands
import measure
odd = subprocess.Popen(["made-up: --token=made-up /for/made-up", "20"], executable="/bin/sleep")
time.sleep(0.5)
try:
    seen = measure.snapshot({os.getpid(): "check"})
except Exception as e:
    seen = {"error": type(e).__name__}
odd.kill()
odd.wait()
ok("a name is a name, and no command line", "made-up" not in str(seen) and "sleep" in seen.get("pane:check", {}).get("by", {}), seen.get("pane:check", seen.get("error")))
try:
    seen = measure.snapshot()
except Exception as e:
    seen = {"error": type(e).__name__}
ok("a real look at this Mac finds more than 5 owners", len(seen) > 5, seen.get("error", len(seen)))

# The phantom rests whenever it is woken, and nobody is to close it
fake, was = X + "/ph", guard.PH
with open(fake, "w") as h:
    h.write("""#!/bin/sh\necho '[{"pane":"phantom","phantom":true,"state":"idle","session":"a"},{"pane":"shop","phantom":false,"state":"done","session":"b"}]'\n""")
os.chmod(fake, 0o755)
guard.PH = fake
rest = guard.resting()
guard.PH = was
ok("the phantom isn't among those that could be closed", rest == ["shop"], rest)

# ph tell may take 60 seconds, and on a busy Mac it does. One that is given up before then arrives all the same, and is said again
slow = X + "/slow"
with open(slow, "w") as h:
    h.write("#!/bin/sh\nsleep 35\n")
os.chmod(slow, 0o755)
fast, guard.TELL = guard.TELL, [slow]
ok("a phantom that takes its time has heard it", guard.tell("a word"))
guard.TELL = fast

# A guard that sees nothing says so
def blind_round(kinds):
    before, now, was = len(heard()), time.time(), (guard.DATA, guard.connect, guard.held_gb)
    guard.DATA, guard.connect, guard.held_gb = X + "/data-blind", lambda: [0.1, 0.1], lambda: 1.0
    sys.modules["measure"] = types.SimpleNamespace(minutes=lambda: ({"t": now + 60 * i, "error": "IndexError"} if k == "x" else minute(t=now + 60 * i) for i, k in enumerate(kinds)))
    guard.main()
    sys.modules["measure"] = measure
    guard.DATA, guard.connect, guard.held_gb = was
    return heard()[before:]


said = [blind_round("xxxx.xxxx"), blind_round("x" * 5), blind_round("x" * 19), blind_round("x" * 20)]
ok("4 blind minutes are no news, the 5th is, and it is said again after 15", [len(s) for s in said] == [0, 1, 1, 2], said)
ok("it names the error", said[1] and "has seen nothing for 5 minutes" in said[1][0] and "IndexError" in said[1][0], said[1])
# Somebody else's calm is replaced once ph heavy counts it as over, and never before
def beside(text, age):
    """Whether the guard holds beside a calm with these words that was written so long ago."""
    with open(calm, "w") as h:
        h.write(text + "\n")
    os.utime(calm, (time.time() - age,) * 2)
    guard.act(guard.Rules(), minute(pressure=2))
    with open(calm) as h:
        now = h.read()
    os.remove(calm)
    return guard.MARK in now, now == text + "\n"


clock = lambda secs: time.strftime("%H:%MZ", time.gmtime(time.time() + secs))
ok("one whose time is over is replaced", beside(f"0 1 40 {clock(-3600)} for a person", 7200) == (True, False))
ok("one that was over when it was written, too", beside(f"0 1 40 {clock(-3600)} for a person", 0) == (True, False))
stay = [beside(*x) for x in ((f"0 1 40 {clock(3600)} for a person", 7200), ("50 1 40 for a person", 900000), ("50 1 40 9:00Z for a person", 900000), ("50 1 25:00Z", 900000), ("", 900000), (f"for a person {clock(-3600)}", 7200))]
ok("one with time left, without an end or with one that can't be read stays", stay == [(False, True)] * 6, stay)
# Each new end is 1 more line for each run that waits, so it is moved only when it is near
def then(first, second):
    guard.hold(time.time() + first)
    with open(calm) as h:
        was = h.read()
    held = guard.hold(time.time() + second)
    with open(calm) as h:
        now = h.read()
    os.remove(calm)
    return held, now != was


ok("a calm with over 5 minutes left isn't written anew", then(600, 1200) == (True, False))
ok("one with less is", then(240, 600) == (True, True))
# A long hold is said each hour, and goes on
def hours(n, before=""):
    """The minutes in which the phantom hears of it, and its words."""
    if before:
        with open(calm, "w") as h:
            h.write(before)
    said, start, tells = len(heard()), time.time(), guard.Rules()
    at = [i for i in range(n) if "woke the phantom: hold" in guard.act(tells, minute(t=start + 60 * i, pressure=2))]
    os.remove(calm)
    return at, heard()[said:]


at, said = hours(125)
ok("a hold is said after 60 minutes and after 120", at == [60, 120] and len(said) == 2 and "for 60 minutes" in said[0] and "for 120 minutes" in said[1], (at, said))
ok("a calm of somebody else is no hold of the guard", hours(70, "50 1 40 for a person\n") == ([], []))
said, start, tells = len(heard()), time.time(), guard.Rules()
[guard.act(tells, minute(t=start + 60 * i, pressure=2)) for i in range(60)]
with open(calm, "w") as h:
    h.write("50 1 40 for a person\n")
guard.act(tells, minute(t=start + 3600, pressure=2))
os.remove(calm)
ok("nor is one that came in the 60th minute", len(heard()) == said, heard()[said:])
# The log says "free" only of its own file
def freed(before):
    tells = guard.Rules()
    guard.act(tells, minute(pressure=2))
    if before:
        with open(calm, "w") as h:
            h.write(before)
    did = [d for _ in range(3) for d in guard.act(tells, minute())]
    if os.path.exists(calm):
        os.remove(calm)
    return did


ok("the log says free of its own calm, and not of a person's", freed("") == ["free"] and "free" not in freed("50 1 40 for a person\n"))
open(HEARD, "w").close()
if sys.argv[1:] == ["--quick"]:
    print("all green" if not bad else f"{bad} red")
    sys.exit(bad > 0)
rules = guard.Rules()

# 1. A run of 13 minutes was let in on a full Mac: a place was free, the load under 120, and macOS warned but wasn't critical
first = run()
free, err = ended(first, 240)
if not free:  # its own limits hold it, so a wait behind the guard would prove nothing
    first.kill()
    sys.exit(f"The Mac has no room now, so nothing was checked. {err}")
ok("without the guard ph heavy lets a run in", free, err)
guard.act(rules, minute(pressure=2, load=100))
held = run()
came, err = ended(held, 25)
ok("with macOS's warning the same run waits", not came, err)
guard.act(rules, minute())
guard.act(rules, minute())
ok("2 quiet minutes don't let it go yet", held.poll() is None and os.path.exists(calm))
guard.act(rules, minute())
came, err = ended(held, 180)
ok("after the 3rd quiet minute it goes", came, err)
ok("and it was told why it waited", "the guard" in err and "short of memory" in err, err)
ok("nobody was woken for that", heard() == [], heard())

# 2. A high load and slow connections wake the phantom, once
guard.act(rules, minute(load=150))
ok("1 minute over the limit wakes nobody", heard() == [])
guard.act(rules, minute(load=200, rows={"pane:shop": {"cores": 4.0, "heavy": 0, "mb": 900}, "pane:till": {"cores": 1.0, "heavy": 1.0, "mb": 900}}))
said = heard()
ok("the 2nd one does", len(said) == 1 and "the load is 200" in said[0], said)
ok("it names who isn't in ph heavy, and only that one", "shop 4.0 not through ph heavy" in said[0] and "till 1.0," not in said[0] and "till 1.0 not" not in said[0], said)
guard.act(rules, minute(load=250))
ok("it isn't said again a minute later", len(heard()) == 1)
guard.act(rules, minute(connect=[5.0, 4.0]))
guard.act(rules, minute(connect=[5.0, None]))
guard.act(rules, minute(connect=[5.0, 0.2]))
ok("1 slow address wakes nobody", len(heard()) == 1)
guard.act(rules, minute(connect=[5.0, 4.6]))
guard.act(rules, minute(connect=[5.0, 5.0]))
ok("2 slow ones twice do", len(heard()) == 2 and "connections hang" in heard()[-1], heard())
os.environ["GUARD_TELL"] = guard.TELL[0] = "/usr/bin/false"
deaf = guard.Rules()
[guard.act(deaf, minute(load=200)) for _ in range(2)]
guard.TELL[0] = STANDIN
guard.act(deaf, minute(load=200))
ok("what didn't reach the phantom is said again", len(heard()) == 3, heard())

# 3. A calm file of somebody else stays as it is
with open(calm, "w") as h:
    h.write("50 1 40 for a test\n")
other = guard.Rules()
guard.act(other, minute(pressure=2))
[guard.act(other, minute()) for _ in range(3)]
ok("somebody else's calm isn't changed or removed", os.path.exists(calm) and open(calm).read() == "50 1 40 for a test\n")
os.remove(calm)

# 4. A guard that dies while it holds doesn't hold anybody for long
guard.hold(time.time() + 60)
late = run()
came, err = ended(late, 8)
ok("held by a guard that is gone", not came, err)
came, err = ended(late, 240)
ok("and let go when its time is over", came, err)
if os.path.exists(calm):
    os.remove(calm)

# 5. It comes back when its process is killed
loop = subprocess.Popen(["/bin/sh", HERE + "/run.sh"], stderr=subprocess.DEVNULL, env={**os.environ, "GUARD_TELL": STANDIN}, start_new_session=True)
kids = lambda: [int(x) for x in subprocess.run(["/usr/bin/pgrep", "-P", str(loop.pid)], capture_output=True, text=True).stdout.split()]
time.sleep(4)
first = kids()
os.kill(first[0], signal.SIGKILL)
time.sleep(16)
second = kids()
ok("killed, it is back after 10 seconds", len(second) == 1 and second != first, (first, second))
os.killpg(loop.pid, signal.SIGTERM)
loop.wait()
print("all green" if not bad else f"{bad} red")
sys.exit(bad > 0)
