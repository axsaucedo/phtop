#!/usr/bin/python3
"""The guard of the Mac. Once a minute it looks, holds new runs of `ph heavy` while macOS is short of memory, and wakes the phantom
when the load is out of hand, connections hang or a hold lasts an hour. It ends no program and closes no session.

    guard.py                 goes on without an end
    guard.py --play FILE     the rules on recorded minutes: what they would have done. Holds nothing, wakes nobody

GUARD_DATA is the folder of its numbers, HEAVY_DIR that of ph heavy, GUARD_TELL the program that gets the words to the phantom. The
checks set them. PH_BIN and PH_DIR come from ph, which starts the guard as the feed of a plugin."""
import fcntl, json, os, re, socket, subprocess, sys, threading, time

PH = os.environ.get("PH_BIN") or "ph"
DIR = os.environ.get("PH_DIR") or os.path.expanduser("~/.ph")
DATA = os.environ.get("GUARD_DATA") or DIR + "/plugins-data/mac-top"
CALM = (os.environ.get("HEAVY_DIR") or DIR + "/heavy") + "/calm"
TELL = [os.environ["GUARD_TELL"]] if os.environ.get("GUARD_TELL") else [PH, "tell", "phantom"]
LOAD, SLOW, AGAIN, HOLD = 120, 2.0, 900, 600  # a load, seconds to connect, seconds until it is said again, seconds that a hold lasts
NEAR, LONG = 300, 3600  # with fewer seconds left a hold is written anew; after so many it is told to the phantom
ASKED = ("github.com", "api.anthropic.com")  # sessions talk to both all day. Only the connection is made, nothing is sent
MARK = "the guard, macOS is short of memory"


class Rules:
    """Minutes in, acts out: ("hold", until), ("free",), ("wake", why). Knows nothing of files or of ph, so it can be played."""

    def __init__(self):
        self.held, self.quiet, self.over, self.said = False, 0, {}, {}
        self.since = None  # when the hold began

    def step(self, r):
        acts, t = [], r["t"]
        if r.get("pressure", 1) >= 2:  # 2 is macOS's warning, 4 is critical
            self.held, self.quiet = True, 0
            acts.append(("hold", t + HOLD))
        elif self.held:
            self.quiet += 1
            if self.quiet >= 3:
                self.held, self.since = False, None
                acts.append(("free",))
        if self.held:
            if self.since is None:
                self.since = t
            if t - max(self.since, self.said.get("hold", 0)) >= LONG:
                acts.append(("wake", "hold"))
        slow = [s for s in r.get("connect") or [] if s is not None]
        for why, is_so in (("load", r.get("load", 0) > LOAD), ("connect", len(slow) >= 2 and min(slow) > SLOW)):
            self.over[why] = self.over.get(why, 0) + 1 if is_so else 0
            if self.over[why] >= 2 and t - self.said.get(why, 0) >= AGAIN:
                acts.append(("wake", why))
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


def held_gb():
    """What all programs hold, by top: it also sees the swapped part of macOS's own. Dear, so not each minute."""
    size = {"K": 1 / 1048576, "M": 1 / 1024, "G": 1, "B": 0}
    words = subprocess.run(["/usr/bin/top", "-l", "1", "-n", "9999", "-stats", "mem"], capture_output=True, text=True, timeout=30).stdout.split("\nMEM")[-1].split()
    return round(sum(float(w.rstrip("+-")[:-1]) * size[w.rstrip("+-")[-1]] for w in words if w[:1].isdigit() and w.rstrip("+-")[-1:] in size), 1)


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


def look():
    """What stands in the place of calm: "none", one to write "anew", one of ours that still "holds", or one that "stays"."""
    is_ours, rest = ours(), left()
    if is_ours is None:
        return "none"
    if is_ours and rest is not None and rest >= NEAR:  # each new end is 1 more line for each run that waits
        return "holds"
    return "anew" if is_ours or rest is not None and rest <= 0 else "stays"


def hold(until):
    """The file calm for ph heavy: nothing begins until then. One that somebody else wrote stays as it is until its time is over. It gets its
    name when its words are in it: a half one would count as somebody else's for good."""
    now = look()
    if now in ("stays", "holds"):
        return now == "holds"
    new = CALM + ".guard"
    try:
        with open(new, "w") as h:
            h.write(f"0 1 40 {time.strftime('%H:%MZ', time.gmtime(until))} {MARK}\n")
        if look() == "anew":
            os.replace(new, CALM)
        else:
            os.link(new, CALM)  # refuses if somebody was faster
        return True
    except FileExistsError:
        return False
    finally:
        if os.path.exists(new):
            os.remove(new)


def free():
    """Whether there was one of its own to remove."""
    if ours():
        os.remove(CALM)
        return True
    return False


def words(why, r, since=None):
    rows = {k.split(":", 1)[1]: v for k, v in r.get("rows", {}).items() if k.startswith("pane:")}
    busy = sorted((x for x in rows.items() if x[1]["cores"] >= 0.3), key=lambda x: -x[1]["cores"])[:5]
    runs = ", ".join(f"{k} {v['cores']:.1f}" + ("" if v["heavy"] >= v["cores"] / 2 else " not through ph heavy") for k, v in busy)
    rest = sorted((x for x in rows.items() if x[0] in r.get("resting", [])), key=lambda x: -x[1]["mb"])[:5]
    first = {"hold": f"it has let new runs of ph heavy wait for {(r['t'] - (since or r['t'])) / 60:.0f} minutes, and goes on.",
             "load": f"the load is {r['load']:.0f}, over {LOAD} for 2 minutes.",
             "connect": f"connections hang: {' and '.join(f'{s:.0f} s' for s in r.get('connect') or [] if s is not None)} for 2 addresses, twice in a row. The load is {r['load']:.0f}."}[why]
    return " ".join(x for x in (
        "From the guard of the Mac:", first,
        "macOS warns of memory." if r.get("pressure", 1) >= 2 else "macOS doesn't warn of memory.",
        {True: "The guard lets new runs of ph heavy wait.", False: "The file calm is somebody else's, so the guard holds no run.", None: "The guard holds no run."}[ours()],
        f"Cores by session: {runs}." if runs else "", "Resting, and could be closed: " + ", ".join(f"{k} {v['mb'] / 1024:.1f} GB" for k, v in rest) + "." if rest else "") if x)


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
                did.append("hold" if hold(a[1]) else "somebody else's calm stays")
            except OSError as e:  # the phantom still has to hear of the rest
                did.append("could not hold: " + type(e).__name__)
            if did[-1] != "hold":
                rules.since = None  # its hour begins when it really holds
        elif a[0] == "free":
            try:
                did.append("free" if free() else "no calm of its own to free")
            except OSError as e:  # it ends by its own time
                did.append("could not free: " + type(e).__name__)
        elif a[1] != "hold" or rules.since:  # a person's calm can have come in this very minute
            r["resting"] = resting()
            if tell(words(a[1], r, rules.since)):  # one that did not arrive is said again in a minute
                rules.said[a[1]] = r["t"]
                did.append("woke the phantom: " + a[1])
            else:
                did.append("could not wake the phantom: " + a[1])
    return did


def blind(rules, r):
    """A guard that sees nothing says so: after 5 minutes in a row with an error, and again after AGAIN."""
    n = rules.over["blind"] = rules.over.get("blind", 0) + 1 if "error" in r else 0
    if n >= 5 and r["t"] - rules.said.get("blind", 0) >= AGAIN:
        came = tell(f"From the guard of the Mac: the guard has seen nothing for {n} minutes ({r['error']}). Until it sees again it neither holds runs nor warns.")
        if came:
            rules.said["blind"] = r["t"]
        r.setdefault("did", []).append(("woke" if came else "could not wake") + " the phantom: blind")


def main():
    os.makedirs(DATA, exist_ok=True)
    one = open(DATA + "/guard.lock", "w")
    fcntl.flock(one, fcntl.LOCK_EX)  # one guard at a time: a second one waits here until the first is gone
    import measure
    rules, held = Rules(), None
    rules.held = bool(ours())  # one that died while it held goes on, and lets go
    for n, r in enumerate(measure.minutes()):
        try:
            if "error" not in r:
                r["connect"] = connect()
                r["did"] = act(rules, r)
                r["held"] = held  # the last one, if top fails
                if n % 5 == 0:
                    r["held"] = held = held_gb()
        except Exception as e:  # one bad minute is written down, and the next one counts
            r["error"] = type(e).__name__
        blind(rules, r)
        try:
            with open(f"{DATA}/guard-{time.strftime('%Y-%m-%d', time.gmtime())}.jsonl", "a") as h:
                h.write(json.dumps(r, separators=(",", ":")) + "\n")
            with open(DATA + "/now.json.new", "w") as h:
                json.dump(r, h)
            os.replace(DATA + "/now.json.new", DATA + "/now.json")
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
                rules.said[a[1]] = r["t"]
                wakes.append(f"{time.strftime('%H:%M', time.gmtime(r['t']))} {a[1]}")
        holds += rules.held
    print(json.dumps({"minutes": minutes, "held": holds, "woke": wakes}))


if __name__ == "__main__":
    play(sys.argv[2]) if sys.argv[1:2] == ["--play"] else main()
