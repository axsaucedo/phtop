#!/usr/bin/python3
"""Checks the guard with the real `ph heavy`, in a folder of its own and with a stand-in phantom. No core, and 3 parts of up to 3 minutes.
Nothing reaches the real phantom or the real places of ph heavy. It needs a Mac with room, since ph heavy looks at the real one.

    check.py --quick         the rules, the files and the trial, with made-up minutes
    check.py --hold          a run that waits, and what the phantom hears
    check.py --late          a guard that is gone, a long hold, and one that is killed"""
import importlib.util, inspect, os, resource, signal, subprocess, sys, tempfile, time, types

PART = " ".join(sys.argv[1:])
if PART not in ("--quick", "--hold", "--late"):
    sys.exit(__doc__)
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


def goes(p, secs):
    """Whether it began, or waits only for ph heavy's own limits, as on a full Mac: then the guard has let it go all the same."""
    came, err = ended(p, secs)
    if not came:
        p.kill()  # or it stands in the line before the next one
        p.wait()
    last = err.splitlines()[-1] if err else ""
    return came or ("waiting" in last and "the guard" not in last), err


def minute(**more):
    return {"t": time.time(), "load": 60, "pressure": 1, "connect": [0.1, 0.1], "rows": {}, **more}


heard = lambda: open(HEARD).read().splitlines()
calm = HEAVY + "/calm"

if PART == "--quick":
    # 0. A busy Mac wakes nobody: there is nothing to do about it
    tells = guard.Rules()
    did = [guard.act(tells, minute(load=500, connect=[5.0, 5.0])) for _ in range(20)]
    ok("a high load and slow connections wake nobody", heard() == [] and did == [[]] * 20, (heard(), did))

    # What can't be written holds nobody up, and leaves nothing behind that would be taken for somebody else's
    real, guard.CALM = guard.CALM, X + "/not-there/calm"
    tells, before = guard.Rules(), len(heard())
    try:
        [guard.act(tells, minute(pressure=4)) for _ in range(2)]
    except OSError:
        pass
    guard.CALM = real
    ok("a calm that can't be written doesn't keep the phantom from hearing that memory is critical", len(heard()) == before + 1 and "critical" in heard()[-1], heard()[before:])
    size = resource.getrlimit(resource.RLIMIT_FSIZE)
    resource.setrlimit(resource.RLIMIT_FSIZE, (0, size[1]))  # as on a full disk: the file is made, and its words don't fit
    try:
        guard.act(guard.Rules(), minute(system=28))
    except OSError:
        pass
    resource.setrlimit(resource.RLIMIT_FSIZE, size)
    guard.act(guard.Rules(), minute(system=28))
    ok("after a full disk it can hold again", guard.ours() is True and os.listdir(HEAVY) == ["calm"], os.listdir(HEAVY))
    os.remove(calm)

    # The whole round, with made-up minutes: a number that fails and a disk that is full don't end it
    def round_of(n, data, held_gb):
        before, guard.DATA, guard.connect, guard.held_gb = len(heard()), data, lambda: [0.1, 0.1], held_gb
        sys.modules["measure"] = types.SimpleNamespace(minutes=lambda: (minute(pressure=4) for _ in range(n)))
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
    ok("without a place for its numbers it goes on", round_of(2, X + "/data-full", lambda: (1.0, 0)) == 1)
    guard.DATA, guard.connect, guard.held_gb = kept
    guard.free()
    del sys.modules["measure"]

    # A program can write its whole command line where its name stands
    import measure
    odd = [subprocess.Popen([title, "20"], executable="/bin/sleep") for title in ("made-up: --token=made-up /for/made-up", "--key=made-up", "made-up\tword", "made-up")]
    time.sleep(0.5)
    try:
        seen = measure.snapshot({os.getpid(): "check"})
    except Exception as e:
        seen = {"error": type(e).__name__}
    for p in odd:
        p.kill()
        p.wait()
    ok("a name is a name, and no command line", "made-up" not in str(seen) and "sleep" in seen.get("pane:check", {}).get("by", {}), seen.get("pane:check", seen.get("error")))
    # Programs of others: macOS gives no proc_name for them. The same made-up titles, seen as if they were somebody else's
    odd = [subprocess.Popen([title, "20"], executable="/bin/sleep") for title in ("made-up: --token=made-up /for/made-up", "--key=made-up", "made-up@made-up", "made-up")]
    time.sleep(0.5)
    real_name, measure.lib = measure.lib, types.SimpleNamespace(proc_name=lambda *a: 0, proc_pid_rusage=measure.lib.proc_pid_rusage)
    seen = measure.snapshot({os.getpid(): "check"})
    measure.lib = real_name
    for p in odd:
        p.kill()
        p.wait()
    ok("nor for programs of others", "made-up" not in str(seen) and seen["pane:check"]["by"].get("sleep"), seen["pane:check"])
    # The recorder of the nights has a copy of the same rule
    spec = importlib.util.spec_from_file_location("record", os.path.join(HERE, "record.py"))
    record = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(record)
    ok("the recorder of the nights has the same rule", all(inspect.getsource(getattr(record, f)) == inspect.getsource(getattr(measure, f)) for f in ("named", "out")) and "pgid=,ucomm=" in inspect.getsource(record.snapshot))
    ok("a name that ends inside a letter costs no minute", measure.out("printf", "caf\\303") == "caf" + chr(0xFFFD))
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
        guard.DATA, guard.connect, guard.held_gb = tempfile.mkdtemp(prefix="data-blind-", dir=X), lambda: [0.1, 0.1], lambda: (1.0, 0)
        guard.state(guard.fresh("on"), new=True)
        sys.modules["measure"] = types.SimpleNamespace(minutes=lambda: ({"t": now + 60 * i, "error": "IndexError"} if k == "x" else minute(t=now + 60 * i) for i, k in enumerate(kinds)))
        guard.main()
        sys.modules["measure"] = measure
        guard.DATA, guard.connect, guard.held_gb = was
        return heard()[before:]


    said = [blind_round("xxxx.xxxx"), blind_round("x" * 5), blind_round("x" * 125), blind_round("x" * 5 + "." + "x" * 5), blind_round("x" * 5 + "." * 60 + "x" * 5)]
    ok("4 blind minutes are no news, the 5th is, once until it sees again and at most once an hour", [len(s) for s in said] == [0, 1, 1, 1, 2], said)
    ok("it names the error", said[1] and "has seen nothing for 5 minutes" in said[1][0] and "IndexError" in said[1][0], said[1])
    # Somebody else's calm is replaced once ph heavy counts it as over, and never before
    def beside(text, age):
        """Whether the guard holds beside a calm with these words that was written so long ago."""
        with open(calm, "w") as h:
            h.write(text + "\n")
        os.utime(calm, (time.time() - age,) * 2)
        guard.act(guard.Rules(), minute(system=28))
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
    # A long hold is said after 5 minutes, once until it is over, and goes on
    def hours(kinds, before=""):
        """The minutes in which the phantom hears of it, and its words."""
        if before:
            with open(calm, "w") as h:
                h.write(before)
        said, start, tells = len(heard()), time.time(), guard.Rules()
        at = [i for i, k in enumerate(kinds) if any(d.startswith("woke") for d in guard.act(tells, minute(t=start + 60 * i, pressure={"c": 4}.get(k, 1), system={"w": 28}.get(k, 0))))]
        if os.path.exists(calm):
            os.remove(calm)
        return at, heard()[said:]


    at, said = hours("w" * 125)
    ok("a hold is said after 5 minutes, and not again", at == [5] and len(said) == 1 and "has had 28 GB or more for 5 minutes" in said[0], (at, said))
    ok("a new hold within the hour is said when the hour is over, a later one after 5 minutes", [hours("w" * 7 + "..." + "w" * 60)[0], hours("w" * 7 + "." * 60 + "w" * 7)[0]] == [[5, 65], [5, 72]], [hours("w" * 7 + "..." + "w" * 60)[0], hours("w" * 7 + "." * 60 + "w" * 7)[0]])
    ok("one of 4 minutes isn't said", hours("wwww...") == ([], []))
    at, said = hours("c" * 70 + "w" * 5)
    ok("critical is said at once, and then neither again nor as a hold", at == [0] and len(said) == 1 and "critical" in said[0], (at, said))
    at, said = hours("w" * 7 + "c" * 70)
    ok("critical after a hold is said too", at == [5, 7] and "critical" not in said[0] and "critical" in said[1], (at, said))
    at, said = hours("c..." + "c" * 10)
    ok("critical that comes again within the hour isn't said again", at == [0], (at, said))
    at, said = hours("c..." + "c" * 60)
    ok("and is when the hour is over", at == [0, 60], (at, said))
    at, said = hours("w" * 70, "50 1 40 for a person\n")
    ok("a hold beside somebody else's calm is said too, and whose calm it is", at == [5] and "somebody else's" in said[0] and "1 at a time" not in said[0], (at, said))
    said, start, tells = len(heard()), time.time(), guard.Rules()
    [guard.act(tells, minute(t=start + 60 * i, system=28)) for i in range(5)]
    with open(calm, "w") as h:
        h.write("50 1 40 for a person\n")
    guard.act(tells, minute(t=start + 300, system=28))
    os.remove(calm)
    ok("so is one that came in the 5th minute", len(heard()) == said + 1 and "somebody else's" in heard()[-1], heard()[said:])
    real, guard.TELL = guard.TELL, ["/usr/bin/false"]
    said, tells = len(heard()), guard.Rules()
    [guard.act(tells, minute(t=start + 60 * i, system=28)) for i in range(7)]
    guard.TELL = real
    guard.act(tells, minute(t=start + 60 * 7, system=28))
    guard.act(tells, minute(t=start + 60 * 8, system=28))
    ok("a hold that didn't reach the phantom is said a minute later, once", len(heard()) == said + 1 and "for 7 minutes" in heard()[-1], heard()[said:])
    guard.free()
    # The log says "free" only of its own file
    def freed(before):
        tells = guard.Rules()
        guard.act(tells, minute(system=28))
        if before:
            with open(calm, "w") as h:
                h.write(before)
        did = [d for _ in range(3) for d in guard.act(tells, minute())]
        if os.path.exists(calm):
            os.remove(calm)
        return did


    ok("the log says free of its own calm, and not of a person's", freed("") == ["free"] and "free" not in freed("50 1 40 for a person\n"))


    # A mere warning of macOS holds nothing, and neither does a system program below 28 GB
    tells = guard.Rules()
    did = [guard.act(tells, minute(pressure=p, system=s)) for p, s in ((2, 0), (3, 27.9), (1, 27.9))]
    ok("a mere warning of macOS holds no run", did == [[], [], []] and not os.path.exists(calm), did)
    guard.act(tells, minute(system=28.0))
    ok("a system program of 28 GB does, also without a warning", guard.level() == "0 1", guard.level())
    guard.free()

    # After 5 minutes 1 run at a time may go, or a long night would stand still
    def words_of_calm(n):
        start, tells = time.time(), guard.Rules()
        [guard.act(tells, minute(t=start + 60 * i, system=28)) for i in range(n)]
        text = open(calm).read()
        os.remove(calm)
        return text.split()[:2] + [w for w in text.split() if w.startswith("+")]  # ph heavy would take a word it does not know for a name


    ok("in the first 5 minutes nothing may begin, after them 1 at a time", [words_of_calm(5), words_of_calm(6)] == [["0", "1"], ["120", "1"]], [words_of_calm(5), words_of_calm(6)])

    # It says who holds the memory, also a program of macOS for which the rows count too little
    with open(X + "/top", "w") as h:
        h.write(f"#!/bin/sh\nprintf 'Processes: 3\\n\\nMEM   UID  COMMAND\\n13G   0    big one         \\n900M+ {os.getuid()}  small-one\\n2048M {os.getuid()}  in-a-session\\n'\n")
    os.chmod(X + "/top", 0o755)
    real, guard.TOP = guard.TOP, X + "/top"
    who = {"app:big one": 1024, "app:small-one": 3072, "app:third": 512, "app:in-a-session": 100, "pane:shop": 2048}
    start, tells = time.time(), guard.Rules()
    [guard.act(tells, minute(t=start + 60 * i, system=28, rows={k: {"mb": v, "cores": 0, "heavy": 0, "not_ours": int(k == "app:big one")} for k, v in who.items()})) for i in range(6)]
    ok("a long hold names the largest programs, and gives none the size of one in a session", "go 1 at a time" in heard()[-1] and "Most memory: all sessions 2.0 GB, the largest system program 13.0 GB, small-one 3.0 GB, third 0.5 GB." in heard()[-1], heard()[-1])
    guard.TOP = X + "/not-there"
    two = {"app:a": {"mb": 3072, "not_ours": 1}, "app:b": {"mb": 2048, "not_ours": 1}, "app:c": {"mb": 1024}}
    ok("programs that aren't this user's go without their names", guard.largest(two) == [("the largest system program", 3.0), ("another system program", 2.0), ("c", 1.0)], guard.largest(two))
    guard.TOP = X + "/top"
    ok("all of it is counted, and the largest system program by itself", guard.held_gb() == (15.9, 13.0), guard.held_gb())
    ok("one that the rows leave out is named too", guard.largest({"app:third": {"mb": 512}}) == [("the largest system program", 13.0), ("third", 0.5)], guard.largest({"app:third": {"mb": 512}}))
    guard.TOP = X + "/not-there"
    ok("without top it names what the rows know", guard.largest({"app:third": {"mb": 512}}) == [("third", 0.5)])
    guard.TOP = real
    ok("the real top gives names and sizes", len(guard.top()) > 50 and guard.held_gb()[0] > 1 and guard.held_gb()[1] > 0)
    guard.free()


    # The whole program for some made-up minutes, in a folder of its own
    def whole(data, kinds, at=0):
        """. a quiet minute, w a system program of 28 GB, c macOS says critical, x one with an error, o a quiet one in which it is set to on. What the phantom heard, and the last line of numbers."""
        before, now, was = len(heard()), time.time() + 60 * at, (guard.DATA, guard.connect, guard.held_gb, guard.LOOK)
        size = [0]
        guard.DATA, guard.connect, guard.held_gb, guard.LOOK = data, lambda: [0.1, 0.1], lambda: (1.0, size[0]), 1
        def made_up():
            for i, k in enumerate(kinds):
                if k == "o":
                    guard.state(guard.fresh("on"), new=True)
                size[0] = 28 if k == "w" else 0
                yield {"t": now + 60 * i, "error": "IndexError"} if k == "x" else minute(t=now + 60 * i, own_seconds=0.5 * i, pressure={"c": 4}.get(k, 1), system={"w": 28}.get(k, 0))
        sys.modules["measure"] = types.SimpleNamespace(minutes=made_up)
        try:
            guard.main()
        finally:
            sys.modules["measure"] = measure
            guard.DATA, guard.connect, guard.held_gb, guard.LOOK = was
        return heard()[before:]


    # A person's calm that ends in the 4th minute: its own hold begins then, and the words say that nothing begins yet
    said, start, tells = len(heard()), time.time(), guard.Rules()
    with open(calm, "w") as h:
        h.write("50 1 40 for a person\n")
    for i in range(6):
        if i == 4:
            os.remove(calm)
        guard.act(tells, minute(t=start + 60 * i, system=28))
    ok("while its own hold is new it doesn't say that 1 run may go", len(heard()) == said + 1 and "no new run of ph heavy begins" in heard()[-1] and guard.level() == "0 1", (heard()[said:], guard.level()))
    guard.free()

    # Its own numbers go after 14 days, and nothing else does
    D = X + "/data-old"
    os.makedirs(D)
    day = lambda n: time.strftime("guard-%Y-%m-%d.jsonl", time.gmtime(time.time() - 86400 * n))
    stays = {day(1), day(13), "night-2026-01-01.jsonl", "guard-2026-01-01.jsonl.kept", "guard-notes.jsonl", day(41)}
    for f in stays | {day(15), day(40)}:
        if f == day(41):
            os.symlink(HEARD, f"{D}/{f}")
        else:
            open(f"{D}/{f}", "w").close()
    whole(D, ".")
    left = {f for f in os.listdir(D) if f.startswith(("guard-", "night-"))} - {day(0)}
    ok("its own numbers go after 14 days, and only those", left == stays, left ^ stays)

    # The trial ends by itself: after 60 minutes or 15 minutes of holding. Then it is quiet, also after a restart
    D = X + "/data-60"
    said = whole(D, "." * 59)
    ok("in 59 quiet minutes it says nothing", said == [], said)
    said = whole(D, "." * 5, 59)
    ok("a restart goes on with the trial, and the 60th minute ends it with 1 message", len(said) == 1 and "over after 60 minutes" in said[0] and "Memory was never short" in said[0] and "wrote nothing to you" in said[0], said)
    said = whole(D, "c" * 40 + "w" * 5, 64)
    ok("after it the guard is quiet and holds nothing, whatever happens", said == [] and not os.path.exists(calm), said)
    said = whole(X + "/data-15", "." * 3 + "w" * 30)
    ok("15 minutes of holding end it, and let the runs go", len(said) == 2 and "for 5 minutes" in said[0] and "ended by 15 minutes of holding" in said[1] and "over after 18 minutes" in said[1] and not os.path.exists(calm), said)
    ok("it says what it cost", "0.8% of 1 core" in said[-1] if said else False, said)

    # What it may do is set by hand, and a fault there makes it quiet
    if hasattr(guard, "state"):
        D = X + "/data-set"
        put = lambda mode: subprocess.run([sys.executable, "-B", HERE + "/guard.py", "--set", mode], env={**os.environ, "GUARD_DATA": D}, timeout=10).returncode
        ok("off, it only records", put("off") == 0 and whole(D, "cccwww") == [] and not os.path.exists(calm))
        said = whole(D, "w" * 70) if put("on") == 0 else []
        ok("on, it goes on without an end", len(said) == 1 and "trial" not in said[0] and guard.holds(), said)
        with open(D + "/state.json", "w") as h:
            h.write('{"mode": ')
        ok("a state that can't be read makes it quiet", whole(D, "cccwww") == [] and not os.path.exists(calm))
        D, kept_state = X + "/data-full-2", guard.state
        guard.state = lambda s=None, new=False: False if s else kept_state()
        said = whole(D, "." * 70)
        guard.state = kept_state
        ok("where its state can't be written the trial ends all the same, with 1 message", len(said) == 1, said)

    # Set to on after a trial that ended while it held, the guard begins with a clean slate
    said = whole(X + "/data-again", "w" * 15 + "." * 60 + "o" + "." * 3)
    ok("set on after a trial that ended in a hold, it speaks of no old hold", len(said) == 2 and "trial is over" in said[1], said)
    whole(X + "/data-again-2", "w" * 15 + "." * 60 + "o" + "w")
    ok("and its first new hold lets nothing begin", guard.level() == "0 1", guard.level())
    guard.free()

    # Short memory beside a person's calm is no hold, but it was short
    with open(calm, "w") as h:
        h.write("50 1 40 for a person\n")
    said = whole(X + "/data-person", "w" * 60)
    os.remove(calm)
    ok("the end of the trial doesn't say that memory was never short when it was", len(said) == 2 and "never short" not in said[1] and "Memory was short in 60 minutes" in said[1], said)

    # A calm of its own whose time is over holds nothing, so its minutes don't count
    with open(calm, "w") as h:
        h.write(f"0 1 40 {clock(-3600)} {guard.MARK}\n")
    os.utime(calm, (time.time() - 7200,) * 2)
    count = guard.fresh("trial")
    guard.trial(count, minute(error="IndexError"))
    os.remove(calm)
    ok("a calm that is over isn't counted as holding", count["held"] == 0 and count["holds"] == [], count)

    # A long hold is said in a minute in which memory is short, when 1 run may really go
    said, start, tells = len(heard()), time.time(), guard.Rules()
    [guard.act(tells, minute(t=start + 60 * i, system=0 if i == 5 else 28)) for i in range(6)]
    ok("in a quiet 5th minute it doesn't say that 1 run may go", heard()[said:] == [], heard()[said:])
    guard.act(tells, minute(t=start + 60 * 6, system=28))
    ok("but in the next one without memory, and so it is", len(heard()) == said + 1 and guard.level() == "120 1", heard()[said:])
    guard.free()

    # A restart in a long hold doesn't stop all work for another 5 minutes
    D = X + "/data-long"
    whole(D, "o" + "w" * 7)
    was = guard.level()
    said = whole(D, "ww")
    ok("after a restart in a long hold 1 run at a time still goes, and nothing is said again", (was, guard.level(), said) == ("120 1", "120 1", []), (was, guard.level(), said))
    guard.free()

    # What was said is known after a restart, and what didn't arrive isn't taken for said
    D = X + "/data-critical"
    said = [whole(D, "occ"), whole(D, "cc", 3)]
    ok("a restart in critical memory doesn't say it again", [len(s) for s in said] == [1, 0], said)
    guard.free()
    D, real, guard.TELL = X + "/data-deaf", guard.TELL, ["/usr/bin/false"]
    whole(D, "o" + "w" * 7)
    guard.TELL = real
    said = whole(D, "ww", 8)
    ok("a hold that didn't arrive before a restart is said after it", len(said) == 1 and "for 7 minutes" in said[0], said)
    guard.free()
    with open(D + "/now.json", "w") as h:
        h.write('{"t": ')
    said = whole(D, "c" * 5)
    ok("a memory that can't be read says nothing twice", said == [], said)
    guard.free()
    said = whole(X + "/data-gap", "o" + "w" * 7 + "x" * 6 + "w" * 70)
    ok("after blind minutes a hold counts anew", len(said) == 3 and "seen nothing" in said[1] and "has had 28 GB" in said[2], said)
    guard.free()

    # All runs stand still for 5 minutes at most, whatever happens to the guard or the memory
    D = X + "/data-restart"
    whole(D, "o" + "w" * 4)
    was = guard.level()
    whole(D, "ww", 5)
    ok("a restart in the first 5 minutes doesn't begin them anew", (was, guard.level()) == ("0 1", "120 1"), (was, guard.level()))
    guard.free()
    start, tells = time.time(), guard.Rules()
    guard.act(tells, minute(t=start, system=28))
    ok("a guard that is gone stops all for 7 minutes at most", 300 < guard.left() <= 420, guard.left())
    did = [guard.act(tells, minute(t=start + 60 * i, system=28 if i < 5 else 0)) for i in range(1, 6)]
    ok("a quiet 5th minute lets 1 run at a time go too", guard.level() == "120 1", (guard.level(), did))
    [guard.act(tells, minute(t=start + 60 * i)) for i in (6, 7)]
    ok("and the 3rd quiet one all", not os.path.exists(calm))
    said, tells = len(heard()), guard.Rules()
    [guard.act(tells, minute(t=start + 60 * i, pressure=4)) for i in range(6)]
    ok("it says when ph heavy itself lets nothing begin", len(heard()) == said + 1 and "critical" in heard()[-1], heard()[said:])
    guard.free()

    open(HEARD, "w").close()

if PART == "--hold":
    rules = guard.Rules()

    # 1. A run of 13 minutes was let in on a full Mac: a place was free, the load under 120, and a system program had 28 GB
    first = run()
    free, err = ended(first, 240)
    if not free:  # its own limits hold it, so a wait behind the guard would prove nothing
        first.kill()
        sys.exit(f"The Mac has no room now, so nothing was checked. {err}")
    ok("without the guard ph heavy lets a run in", free, err)
    guard.act(rules, minute(system=28, load=100))
    held = run()
    came, err = ended(held, 25)
    ok("with a system program of 28 GB the same run waits", not came, err)
    guard.act(rules, minute())
    guard.act(rules, minute())
    ok("2 quiet minutes don't let it go yet", held.poll() is None and os.path.exists(calm))
    guard.act(rules, minute())
    came, err = goes(held, 60)
    ok("after the 3rd quiet minute it goes", came and not os.path.exists(calm), err)
    ok("and it was told why it waited", "the guard" in err and "short of memory" in err, err)
    ok("nobody was woken for that", heard() == [], heard())

    # 2. A high load and slow connections wake nobody, critical memory does, once
    [guard.act(rules, minute(load=200, connect=[5.0, 5.0])) for _ in range(3)]
    ok("a high load and slow connections wake nobody", heard() == [], heard())
    guard.act(rules, minute(pressure=4))
    guard.act(rules, minute(pressure=4))
    ok("critical memory does, once", len(heard()) == 1 and "critical" in heard()[-1], heard())
    guard.free()
    os.environ["GUARD_TELL"] = guard.TELL[0] = "/usr/bin/false"
    deaf = guard.Rules()
    guard.act(deaf, minute(pressure=4))
    guard.TELL[0] = STANDIN
    guard.act(deaf, minute(pressure=4))
    ok("what didn't reach the phantom is said again", len(heard()) == 2, heard())
    guard.free()

    # 3. A calm file of somebody else stays as it is
    with open(calm, "w") as h:
        h.write("50 1 40 for a test\n")
    other = guard.Rules()
    guard.act(other, minute(system=28))
    [guard.act(other, minute()) for _ in range(3)]
    ok("somebody else's calm isn't changed or removed", os.path.exists(calm) and open(calm).read() == "50 1 40 for a test\n")
    os.remove(calm)

if PART == "--late":
    # 4. A guard that dies while it holds doesn't hold anybody for long
    guard.hold(time.time() + 60)
    late = run()
    came, err = ended(late, 8)
    ok("held by a guard that is gone", not came and "the guard" in err, err)
    came, err = goes(late, 150)
    ok("and let go when its time is over", came, err)
    if os.path.exists(calm):
        os.remove(calm)

    # 5. In a long hold 1 run at a time goes
    guard.IDLE = 0  # here the place counts, and not what else runs on the Mac
    guard.hold(time.time() + 600, True)
    one = subprocess.Popen([guard.PH, "heavy", "sleep", "20"], stdout=subprocess.DEVNULL, stderr=open(X + "/err-one", "w"))
    until = time.time() + 180
    while time.time() < until and not subprocess.run(["/usr/bin/pgrep", "-P", str(one.pid), "sleep"], capture_output=True).stdout:
        time.sleep(0.5)
    if time.time() >= until:
        one.kill()
        sys.exit("The Mac has no room now, so the long hold was not checked. " + open(X + "/err-one").read())
    two = run()
    came, err = ended(two, 10)
    ok("in a long hold 1 run goes, and a second one waits for it", not came and time.time() < until, err)
    came, err = goes(two, 90)
    ok("and goes after it", came, err)
    one.wait()
    guard.free()
    guard.IDLE = 40

    # 6. It comes back when its process is killed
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
