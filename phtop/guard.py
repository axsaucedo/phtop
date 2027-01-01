#!/usr/bin/python3
"""The guard of the Mac. Once a minute it looks, holds new runs of `ph heavy` while memory is short: macOS says critical,
or the largest system program has 28 GB. A mere warning of macOS holds nothing. It writes to the phantom only when that program has been so large
for 5 minutes, when macOS says critical, or the guard can't measure: 1 line for each, once until it is over
and at most once an hour. It ends no program and closes no session.

    guard.py                 goes on without an end. The first time it is on trial: see trial()
    guard.py --set on|off|trial    what it does from the next minute on. Off, it only records
    guard.py --play FILE     the rules on recorded minutes: what they would have done. Holds nothing, wakes nobody

GUARD_DATA is the folder of its numbers, HEAVY_DIR that of ph heavy, GUARD_TELL the program that gets the words to the phantom. The
checks set them. PH_BIN and PH_DIR come from ph, which starts the guard as the feed of a plugin."""
import fcntl, json, os, re, resource, socket, subprocess, sys, threading, time

PH = os.environ.get("PH_BIN") or "ph"
DIR = os.environ.get("PH_DIR") or os.path.expanduser("~/.ph")
DATA = os.environ.get("GUARD_DATA") or DIR + "/plugins-data/phtop"
CALM = (os.environ.get("HEAVY_DIR") or DIR + "/heavy") + "/calm"
TELL = [os.environ["GUARD_TELL"]] if os.environ.get("GUARD_TELL") else [PH, "tell", "phantom"]
SLOW, HOLD = 2.0, 600  # seconds to connect, seconds that a hold lasts
NEAR, LONG, HOUR = 300, 300, 3600  # with fewer seconds left a hold is written anew; after LONG 1 run at a time may go, and the phantom hears of it. Nothing is said twice in an HOUR
ONE = "9999 1"  # the first words of calm in a long hold: 1 run at a time, and at any load, since memory is short and not the processor
TRIAL = {"minutes": 60, "held": 15}  # what ends a trial, whichever comes first
KEEP = 14  # days of its own numbers
ASKED = ("github.com", "api.anthropic.com")  # sessions talk to both all day. Only the connection is made, nothing is sent
SYSTEM = 28  # GB of the largest program that isn't this user's, from which on runs are held
LOOK = 5  # minutes between 2 looks with top, which is dear
SPARE = 120  # seconds in which the look after LONG has to be done
TOP = "/usr/bin/top"
MARK = "the guard, macOS is short of memory"


def short(r):
    """Whether memory is so short that runs are held: 4 is macOS's critical. Its warning, 2, comes on a Mac that still works well."""
    return r.get("pressure", 1) >= 4 or r.get("system", 0) >= SYSTEM


class Rules:
    """Minutes in, acts out: ("hold", until, whether 1 run at a time may go), ("free",), ("wake", why). Knows nothing of files or of ph, so it can be played."""

    def __init__(self, remembered=None):
        self.held, self.quiet, self.blind = False, 0, 0  # blind: minutes in a row with an error
        self.said, self.told, self.warned = remembered or ({}, set(), None)  # when each was said last, what needs no word until it is over, when memory became short
        self.since = None  # when the hold began

    def due(self, why, t):
        return why not in self.told and t - self.said.get(why, 0) >= HOUR

    def heard(self, why, t):
        for w in (why, "hold") if why == "critical" else (why,):  # critical says more than hold
            self.said[w] = t
            self.told.add(w)

    def over(self):
        self.told -= {"hold", "critical"}
        self.warned = None

    def step(self, r):
        acts, t = [], r["t"]
        if short(r):
            self.held, self.quiet = True, 0
            self.warned = t if self.warned is None else self.warned
        elif self.held:
            self.quiet += 1
            if self.quiet >= 3:
                self.held, self.since = False, None
                self.over()
                acts.append(("free",))
        if self.held:
            if self.since is None:
                self.since = t
            long = t - self.since > LONG - 30  # the 5th look is not always 300 seconds after the first
            if long or not self.quiet:  # nothing may begin until 1 fixed end, a bit after LONG: also when the guard dies, or a quiet minute comes then
                acts.append(("hold", t + HOLD if long else self.since + LONG + SPARE, long))
            if r.get("pressure", 1) >= 4 and self.due("critical", t):
                acts.append(("wake", "critical"))
            elif not self.quiet and t - self.warned > LONG - 30 and self.due("hold", t):  # also when somebody else's calm stands
                acts.append(("wake", "hold"))
        return acts


def connect():
    """Seconds to each address. None if it failed at once, as without a network: that is no hanging."""
    took = [5.0] * len(ASKED)

    def one(i):
        t = time.time()
        try:
            socket.create_connection((ASKED[i], 443), 5).close()
            took[i] = round(time.time() - t, 2)
        except socket.timeout:
            pass
        except OSError:
            took[i] = None if time.time() - t < SLOW else 5.0
    all = [threading.Thread(target=one, args=(i,), daemon=True) for i in range(len(ASKED))]
    [x.start() for x in all]
    end = time.time() + 6
    [x.join(max(0, end - time.time())) for x in all]
    return list(took)


def top():
    """What each program holds in GB, its name and whether it is another user's, as those of macOS are, by top: it also sees the swapped part of macOS's own. Dear, so not each minute."""
    size = {"K": 1 / 1048576, "M": 1 / 1024, "G": 1, "B": 0}
    lines = subprocess.run([TOP, "-l", "1", "-n", "9999", "-stats", "mem,uid,command"], capture_output=True, text=True, errors="replace", timeout=30).stdout.split("\nMEM")[-1].splitlines()
    found = [re.match(r"([0-9.]+)([BKMG])[+-]?\s+(\d+)\s+(.*\S)", x) for x in lines]
    return [(float(f[1]) * size[f[2]], f[4], int(f[3]) != os.getuid()) for f in found if f]


def held_gb():
    """All programs together, and the largest one of another user."""
    all = top()
    return round(sum(gb for gb, _, _ in all), 1), round(max((gb for gb, _, other in all if other), default=0), 1)


def largest(rows):
    """The 3 programs beside the sessions that hold most. The rows count too little for those of macOS, so top is asked for them."""
    hold = {k.split(":", 1)[1]: v["mb"] / 1024 for k, v in rows.items() if k.startswith("app:")}
    others = {name for name in hold if rows["app:" + name].get("not_ours")}
    try:
        for gb, name, other in top():
            if other and (name in others or name not in hold):  # also one that the rows leave out as too small
                others.add(name)
                hold[name] = max(hold.get(name, 0), gb)
    except (OSError, subprocess.TimeoutExpired):
        pass
    most, system = [], ["another system program", "another system program", "the largest system program"]
    for name, gb in sorted(hold.items(), key=lambda x: -x[1])[:3]:  # a program of macOS or of an administrator goes without its name, since these words can end up in a repository
        most.append((system.pop() if name in others else name, gb))
    return most


def ours():
    try:
        with open(CALM) as h:
            return MARK in h.read()
    except FileNotFoundError:
        return None
    except (OSError, ValueError):  # it can't be read, so it isn't ours
        return False


def left():
    """Seconds until calm is over, by the rule of calm() in ph's heavy.rs. None without an end that can be read: such a one holds on."""
    try:
        wrote = int(os.stat(CALM).st_mtime)
        with open(CALM) as h:
            said = h.read().split()
    except (OSError, ValueError):
        return None
    if len(said) < 2 or not all(re.fullmatch("[0-9]+", w) for w in said[:2]):
        return None
    ends = []
    for w in said[2:]:
        if re.fullmatch("([01][0-9]|2[0-3]):[0-5][0-9]Z", w):
            ahead = (int(w[:2]) * 3600 + int(w[3:5]) * 60 - wrote) % 86400
            ends.append(0 if ahead > 72000 else wrote + ahead - int(time.time()))  # over 20 hours ahead: it was past already
    return min(ends) if ends else None


def holds():
    """Whether a calm of its own holds runs now. One that is over can still lie there, as after 10 blind minutes."""
    return ours() is True and (left() or 0) > 0


def look():
    """What stands in the place of calm: "none", one to write "anew", one of ours that still "holds", or one that "stays"."""
    is_ours, rest = ours(), left()
    if is_ours is None:
        return "none"
    if is_ours and rest is not None and rest >= NEAR:  # each new end is 1 more line for each run that waits
        return "holds"
    return "anew" if is_ours or rest is not None and rest <= 0 else "stays"


def hold(until, long=False):
    """The file calm for ph heavy: nothing begins until then, or 1 run at a time in a long hold, which would stop all work. One that somebody else wrote stays as it is until its time is over. It gets its
    name when its words are in it: a half one would count as somebody else's for good."""
    now, first = look(), ONE if long else "0 1"
    if now == "holds" and level() != first:
        now = "anew"
    if now in ("stays", "holds"):
        return now == "holds"
    new = CALM + ".guard"
    try:
        with open(new, "w") as h:
            h.write(f"{first} {time.strftime('%H:%MZ', time.gmtime(until))} {MARK}\n")
        if now == "anew" and look() in ("anew", "holds"):
            os.replace(new, CALM)
        else:
            os.link(new, CALM)  # refuses if somebody was faster
        return True
    except FileExistsError:
        return False
    finally:
        if os.path.exists(new):
            os.remove(new)


def level():
    """The first 2 words of calm: above which load nothing begins, and how many at once."""
    try:
        with open(CALM) as h:
            return " ".join(h.read().split()[:2])
    except (OSError, ValueError):
        return ""


def free():
    """Whether there was one of its own to remove."""
    if ours():
        os.remove(CALM)
        return True
    return False


def words(why, r, warned):
    """1 line for the phantom."""
    held = {True: "so new runs of ph heavy go 1 at a time. Nothing has to be done." if level() == ONE else "so no new run of ph heavy begins for now. Nothing has to be done.", False: "and the file calm is somebody else's, which decides about new runs of ph heavy. Nothing has to be done."}.get(ours(), "but the guard couldn't hold new runs of ph heavy.")
    rows = {k.split(":", 1)[1]: v["mb"] / 1024 for k, v in r.get("rows", {}).items() if k.startswith("pane:")}
    rest = sorted((x for x in rows.items() if x[0] in r.get("resting", [])), key=lambda x: -x[1])[:5]
    first = {"hold": f"the largest system program has had {SYSTEM} GB or more for {(r['t'] - (warned or r['t'])) / 60:.0f} minutes, {held}",
             "critical": "for macOS memory is critical, so ph heavy lets nothing begin."}[why]
    most = ", ".join([f"all sessions {sum(rows.values()):.1f} GB"] + [f"{k} {gb:.1f} GB" for k, gb in r["largest"]])
    return f"From the guard of the Mac: {first} Most memory: {most}." + (" Resting, and could be closed: " + ", ".join(f"{k} {gb:.1f} GB" for k, gb in rest) + "." if rest else "")


def tell(text):
    try:
        return subprocess.run([*TELL, text], capture_output=True, timeout=70).returncode == 0  # ph itself gives up after 60
    except (OSError, subprocess.TimeoutExpired):
        return False


def resting():
    try:
        return [p["pane"] for p in json.loads(subprocess.run([PH, "ls", "--json"], capture_output=True, text=True, timeout=20).stdout) if p.get("state") in ("done", "idle") and p.get("session") and not p.get("phantom")]
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return []


def act(rules, r):
    """Does what the rules say, and writes down what was really done."""
    did = []
    for a in rules.step(r):
        if a[0] == "hold":
            try:
                did.append("hold" if hold(*a[1:]) else "somebody else's calm stays")
            except OSError as e:  # the phantom still has to hear of the rest
                did.append("could not hold: " + type(e).__name__)
            if did[-1] != "hold":
                rules.since = None  # its hour begins when it really holds
        elif a[0] == "free":
            try:
                did.append("free" if free() else "no calm of its own to free")
            except OSError as e:  # it ends by its own time
                did.append("could not free: " + type(e).__name__)
        else:
            r["largest"] = largest(r["rows"])
            if a[1] == "critical":
                r["resting"] = resting()
            if tell(words(a[1], r, rules.warned)):  # one that did not arrive is said again in a minute
                rules.heard(a[1], r["t"])
                did.append("woke the phantom: " + a[1])
            else:
                did.append("could not wake the phantom: " + a[1])
    return did


def blind(rules, r):
    """A guard that sees nothing says so: after 5 minutes in a row with an error, once until it sees again."""
    n = rules.blind = rules.blind + 1 if "error" in r else 0
    if not n:
        rules.told.discard("blind")
    if n == 5:  # nobody knows whether memory is still short
        rules.over()
    if n >= 5 and rules.due("blind", r["t"]):
        came = tell(f"From the guard of the Mac: it has seen nothing for {n} minutes ({r['error']}). Until it sees again it neither holds runs nor warns.")
        if came:
            rules.heard("blind", r["t"])
        r.setdefault("did", []).append(("woke" if came else "could not wake") + " the phantom: blind")


def state(s=None, new=False):
    """What the guard may do, kept in a file so that a restart begins no new trial: "trial", "on", "off" or "over". Without a file it is
    a new trial. One that can't be read counts as over, so that a fault makes the guard quiet and not loud. With s it writes, and says
    whether that worked."""
    path = DATA + "/state.json"
    try:
        if s is None:
            with open(path) as h:
                s = json.load(h)
            if s["mode"] not in ("trial", "on", "off", "over"):
                raise ValueError(s["mode"])
            return s
        if os.path.exists(path) and state()["began"] != s["began"] and not new:
            return True  # somebody has set it anew in this minute
        with open(path + ".new", "w") as h:
            json.dump(s, h)
        os.replace(path + ".new", path)
        return True
    except FileNotFoundError:
        return False if s else fresh("trial")
    except (OSError, ValueError, KeyError, TypeError) as e:
        print("the state of the guard:", type(e).__name__, file=sys.stderr, flush=True)
        return False if s else {**fresh("over"), "told": True}


def fresh(mode):
    return {"mode": mode, "began": time.time(), "minutes": 0, "warned": 0, "held": 0, "holds": [], "said": [], "own": 0.0, "last": None, "told": False}


def trial(s, r):
    """Counts a minute of the trial. It is over after 60 minutes or 15 minutes of holding. Then the guard lets go and only records."""
    s["minutes"] += 1
    own = r.get("own_seconds")
    if own is not None:  # it begins at 0 again in a new process
        s["own"] += own - s["last"] if s["last"] is not None and own >= s["last"] else 0
        s["last"] = own
    s["warned"] = s.get("warned", 0) + short(r)
    if holds():
        s["held"] += 1
        if s["holds"] and r["t"] - s["holds"][-1][1] < 90:
            s["holds"][-1][1] = r["t"]
        else:
            s["holds"].append([r["t"], r["t"]])
    s["said"] += [[r["t"], d.split(": ")[1]] for d in r.get("did", []) if d.startswith("woke the phantom: ")]
    why = [w for w, so in (("60 minutes", s["minutes"] >= TRIAL["minutes"]), ("15 minutes of holding", s["held"] >= TRIAL["held"])) if so]
    if why:
        s["mode"], s["why"] = "over", why[0]
        s["mb"] = round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1048576)


def result(s):
    clock = lambda t: time.strftime("%H:%M", time.gmtime(t))
    return " ".join((
        f"From the guard of the Mac: its trial is over after {s['minutes']} minutes, ended by {s['why']}.",
        "It held new runs " + ", ".join(f"from {clock(a)} to {clock(b)}" for a, b in s["holds"]) + ", since memory was short." if s["holds"] else f"Memory was short in {s['warned']} minutes, but the guard could hold no run: somebody else's calm stood there, or its own couldn't be written."
        if s["warned"] else "Memory was never short, so it held no run, and the trial says nothing of the hold.",
        "It wrote to you " + ", ".join(f"at {clock(t)} ({why})" for t, why in s["said"]) + "." if s["said"] else "It wrote nothing to you.",
        f"Its cost: {100 * s['own'] / max(1, 60 * (s['minutes'] - 1)):.1f}% of 1 core and {s['mb']} MB.",
        "From now on it only records. phtop reads the record and says whether each was right."))


def remembered():
    """What was said before a restart, from the last minute in now.json, or a guard that falls over would say it each time. After a longer gap only the times count."""
    try:
        with open(DATA + "/now.json") as h:
            r = json.load(h)
        said, told, warned = dict(r["guard"].get("said", {})), set(r["guard"].get("told", [])), r["guard"].get("warned")
        return (said, told, warned) if time.time() - r["t"] < HOLD else (said, set(), None)
    except FileNotFoundError:
        return {}, set(), None
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return dict.fromkeys(("hold", "critical", "blind"), time.time()), set(), None


def clear():
    """Its own numbers go after 14 days: only files with the name that it gives them, and none that is a link."""
    old = time.strftime("guard-%Y-%m-%d.jsonl", time.gmtime(time.time() - KEEP * 86400))
    for f in os.listdir(DATA):
        if re.fullmatch(r"guard-20[0-9]{2}-[0-9]{2}-[0-9]{2}\.jsonl", f) and f < old and os.path.isfile(f"{DATA}/{f}") and not os.path.islink(f"{DATA}/{f}"):
            os.remove(f"{DATA}/{f}")


def main():
    os.makedirs(DATA, exist_ok=True)
    one = open(DATA + "/guard.lock", "w")
    fcntl.flock(one, fcntl.LOCK_EX)  # one guard at a time: a second one waits here until the first is gone
    import measure
    rules, held, system, s, day, saved = Rules(remembered()), None, 0, state(), "", True
    rules.held = bool(ours()) or rules.warned is not None  # one that died while it held goes on, and lets go
    if holds() and level() == ONE:  # in a long hold 1 run at a time still goes
        rules.since = time.time() - LONG - 60
    elif holds():  # its 5 minutes go on, and do not begin anew
        rules.since = time.time() + left() - LONG - SPARE
    for n, r in enumerate(measure.minutes()):
        try:
            s = state() if saved else s  # with a full disk the file is old, and the trial has to end all the same
            may = s["mode"] in ("trial", "on")
            if not may:
                rules = Rules()  # set on again, it knows of no old hold
                if ours():  # switched off while it held
                    free()
            if "error" not in r:
                r["connect"], failed = connect(), None
                if n % LOOK == 0:
                    try:
                        held, system = held_gb()
                    except Exception as e:  # an old size would hold for as long as top fails. What macOS says still counts
                        system, failed = 0, type(e).__name__
                r["held"], r["system"] = held, system
                if may:
                    r["did"] = act(rules, r)
                if failed:
                    r["error"] = failed
        except Exception as e:  # one bad minute is written down, and the next one counts
            r["error"] = type(e).__name__
        if may:
            blind(rules, r)
        if s["mode"] == "trial":
            trial(s, r)
        if s["mode"] == "over" and not s["told"]:
            try:
                free()
            except OSError:  # it ends by its own time
                pass
            s["told"] = tell(result(s))  # if it doesn't arrive it is said again in a minute
        saved = state(s)
        r["guard"] = {"mode": s["mode"], "minutes": s["minutes"], "holds": holds(), "said": rules.said, "told": sorted(rules.told), "warned": rules.warned}
        try:
            with open(DATA + "/now.json.new", "w") as h:
                json.dump(r, h)
            os.replace(DATA + "/now.json.new", DATA + "/now.json")
            if day != time.strftime("%Y-%m-%d", time.gmtime()):
                day = time.strftime("%Y-%m-%d", time.gmtime())
                clear()
            with open(f"{DATA}/guard-{time.strftime('%Y-%m-%d', time.gmtime())}.jsonl", "a") as h:
                h.write(json.dumps(r, separators=(",", ":")) + "\n")
        except OSError as e:  # a full disk. One that ended here would begin anew each minute and never see 2 in a row
            print("the guard can't write its numbers:", type(e).__name__, file=sys.stderr, flush=True)


def play(path):
    rules, holds, wakes, minutes = Rules(), 0, [], 0
    for line in open(path):
        r = json.loads(line)
        if "load" not in r:
            continue
        minutes += 1
        for a in rules.step(r):
            if a[0] == "wake":
                rules.heard(a[1], r["t"])
                wakes.append(f"{time.strftime('%H:%M', time.gmtime(r['t']))} {a[1]}")
        holds += rules.held
    print(json.dumps({"minutes": minutes, "held": holds, "woke": wakes}))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--play"]:
        play(sys.argv[2])
    elif sys.argv[1:2] == ["--set"] and sys.argv[2:] in (["on"], ["off"], ["trial"]):
        os.makedirs(DATA, exist_ok=True)
        sys.exit(not state(fresh(sys.argv[2]), new=True))
    elif len(sys.argv) > 1:
        sys.exit(__doc__)
    else:
        main()
