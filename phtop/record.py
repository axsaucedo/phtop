#!/usr/bin/python3
"""Once a minute: what each ph session and the largest other programs use. Reads only, no root.

    record.py OUT.jsonl            until the next 07:00 UTC
    record.py OUT.jsonl MINUTES    a trial

Writes program names, pane names and sizes. No command line, no environment, no folder.
Stop it by its process id, which it prints first and writes into the first line."""
import ctypes, json, os, re, subprocess, sys, time

lib = ctypes.CDLL("/usr/lib/libSystem.dylib")
tb = (ctypes.c_uint32 * 2)()
lib.mach_timebase_info(tb)
SEC = tb[0] / tb[1] / 1e9
MB = 1048576


def usage(pid):
    """(seconds of itself and of children it has waited for, footprint, start) or None if not ours."""
    b = (ctypes.c_uint64 * 64)()
    if lib.proc_pid_rusage(pid, 4, ctypes.byref(b)):
        return None
    return (b[2] + b[3] + b[12] + b[13]) * SEC, b[9] / MB, b[10]


def out(*a):
    try:
        return subprocess.run(a, capture_output=True, text=True, errors="replace", timeout=20).stdout  # ucomm can end inside a letter
    except Exception:
        return ""


def named(pid, said):
    """Its name of at most 32 letters, by macOS and never from the program's arguments, which can hold a whole command line. For programs of
    others it is ucomm of ps, which macOS keeps too, with at most 16 letters."""
    b = ctypes.create_string_buffer(64)
    if lib.proc_name(pid, b, 64) > 0:
        return b.value.decode(errors="replace")[:32]
    return said.strip()[:32] or "unknown"  # ps fills it up with blanks


def seconds(t):
    s = 0.0
    for part in t.replace("-", ":").split(":"):
        s = s * 60 + float(part)
    return s


def panes():
    """pid of each Claude or Copilot session -> its pane. Only file names of Copilot are read, never a content."""
    try:
        by_session = {p["session"]: p["pane"] for p in json.loads(out("ph", "ls", "--json")) if p.get("session")}
    except ValueError:
        return {}
    d, found = os.path.expanduser("~/.claude/sessions"), {}
    for f in os.listdir(d):
        try:
            with open(os.path.join(d, f)) as h:
                j = json.load(h)
            if j["sessionId"] in by_session:
                found[int(j["pid"])] = by_session[j["sessionId"]]
        except Exception:
            pass
    d = os.path.expanduser("~/.copilot/session-state")  # SESSION/inuse.PID.lock
    for session, pane in by_session.items():
        try:
            for f in os.listdir(os.path.join(d, session)):
                part = f.split(".")
                if part[0] == "inuse" and part[-1] == "lock" and part[1].isdigit():
                    found.setdefault(int(part[1]), pane)
        except OSError:
            pass
    return found


owners = {}  # pid -> (start, pane): a program whose session ended still has a name
names = {}  # (pid, start) -> pane or app, for the disk
moved = {}  # pane or app -> [read, written] since the last line
writers = {}  # (pane or app, program) -> written since the last line. The largest program in memory needn't be the one that writes
last_disk = {}
cached = {}  # what panes() said last
jobs = {}  # process group -> pane: a program that was let go by its parent is still in its group


def disk():
    """Every 5 seconds, since a program that reads 6 GB can be gone after 10."""
    pids = (ctypes.c_int * 8192)()
    n = lib.proc_listallpids(pids, ctypes.sizeof(pids))
    now, grown = {}, []
    for pid in pids[:n]:
        b = (ctypes.c_uint64 * 64)()
        if lib.proc_pid_rusage(pid, 4, ctypes.byref(b)):
            continue
        k = (pid, b[10])
        now[k] = (b[18] / MB, b[19] / MB)
        o = last_disk.get(k, (0, 0)) if last_disk else now[k]
        r, w = now[k][0] - o[0], now[k][1] - o[1]
        if r + w >= 1:
            grown.append((k, r, w))
    last_disk.clear()
    last_disk.update(now)
    if any(k not in names for k, r, w in grown if r + w >= 50):  # a full look is dear
        snapshot(cached)
    for k, r, w in grown:
        m = moved.setdefault(names.get(k, "app:unknown"), [0, 0])
        m[0] += r
        m[1] += w
        if w >= 1:
            b = ctypes.create_string_buffer(64)
            lib.proc_name(k[0], b, 64)
            who = (names.get(k, "app:unknown"), b.value.decode(errors="replace")[:32])
            writers[who] = writers.get(who, 0) + w


def snapshot(known=None):
    procs = {}
    for line in out("ps", "-axo", "pid=,ppid=,time=,rss=,lstart=,pgid=,ucomm=").splitlines():
        f = line.split(None, 10)
        if len(f) == 11:
            procs[int(f[0])] = (int(f[1]), seconds(f[2]), int(f[3]) / 1024, " ".join(f[4:9]), named(int(f[0]), f[10]), int(f[9]))
    mine = dict(known) if known else panes()
    cached.clear()
    cached.update(mine)
    groups, seen, found, called = {}, {}, {}, {}
    for pid in procs:
        p, key, top = pid, None, procs[pid][4]
        for _ in range(50):
            if p in mine:
                key = "pane:" + mine[p]
                break
            if p not in procs or p <= 1:
                break
            top = procs[p][4]
            p = procs[p][0]
        found[pid] = (key, top)
        if key:
            jobs[procs[pid][5]] = key
    alive = {v[5] for v in procs.values()}
    for g in [g for g in jobs if g not in alive]:
        del jobs[g]
    for pid, (ppid, cpu, rss, start, name, group) in procs.items():
        key, top = found[pid]
        if not key and owners.get(pid, ("",))[0] == start:
            key = owners[pid][1].split(" ")[0] + " (left over)"
        elif not key and group in jobs:
            key = jobs[group] + " (left over)"
        if key:
            seen[pid] = (start, key)
        else:
            key = "app:" + top
        u = usage(pid)
        g = groups.setdefault(key, {"cpu": 0.0, "mb": 0.0, "n": 0, "root": 0, "by": {}})
        g["n"] += 1
        g["root"] += u is None
        g["cpu"] += u[0] if u else cpu
        g["mb"] += u[1] if u else rss
        if u:
            called[(pid, u[2])] = key
        g["by"][name] = g["by"].get(name, 0) + (u[1] if u else rss)
    owners.clear()
    owners.update(seen)
    names.clear()
    names.update(called)
    return groups


def machine():
    b, n = (ctypes.c_uint32 * 4)(), ctypes.c_uint32(4)
    lib.host_statistics(lib.mach_host_self(), 3, ctypes.byref(b), ctypes.byref(n))
    disk = out("iostat", "-Id", "disk0").split()
    swap = out("sysctl", "-n", "vm.swapusage", "kern.memorystatus_vm_pressure_level").split()
    vm = {l.split(":")[0]: float(l.split()[-1].rstrip(".")) for l in out("vm_stat").splitlines()[1:] if ":" in l}
    page = os.sysconf("SC_PAGE_SIZE") / MB
    written = sum(int(x.split("=")[1]) for x in re.findall(r'"Bytes \(Write\)"=\d+', out("ioreg", "-c", "IOBlockStorageDriver", "-r", "-w0")))
    return {"ticks": list(b), "disk": float(disk[-1]), "written": written / MB, "swapped": vm["Swapouts"] * page, "swap": float(swap[5].rstrip("M")), "pressure": int(swap[-1]),
            "free": vm["Pages free"] * page, "compressor": vm["Pages occupied by compressor"] * page}


def main():
    path = sys.argv[1]
    now = time.time()
    if len(sys.argv) > 2:
        end = now + float(sys.argv[2]) * 60
    else:
        end = now - now % 86400 + 7 * 3600
        end += 86400 if end <= now else 0
    print(os.getpid(), flush=True)
    with open(path, "a") as h:
        h.write(json.dumps({"pid": os.getpid(), "from": int(now), "to": int(end)}) + "\n")
    old = old_m = None
    before = now
    while True:
        t = time.time()
        try:
            disk()
            new, m, d, who = snapshot(), machine(), dict(moved), dict(writers)
            moved.clear()
            writers.clear()
            if old:
                dt, rows = t - before, {}
                for k, g in new.items():
                    o = old.get(k, {"cpu": 0})
                    r, w = d.pop(k, (0, 0))
                    rows[k] = {"cores": round(max(0, g["cpu"] - o["cpu"]) / dt, 3), "mb": round(g["mb"]),
                               "read": round(r), "written": round(w), "n": g["n"],
                               "largest": max(g["by"], key=g["by"].get)}
                    if g["root"]:
                        rows[k]["not_ours"] = g["root"]
                for k, (r, w) in d.items():
                    rows[k] = {"cores": 0, "mb": 0, "read": round(r), "written": round(w), "n": 0, "largest": ""}
                others = [k for k in rows if k.startswith("app:")]
                keep = set()
                for what in ("cores", "mb", "read", "written"):
                    keep.update(sorted(others, key=lambda k: -rows[k][what])[:8])
                ticks = [(a - b) % 2**32 for a, b in zip(m["ticks"], old_m["ticks"])]
                me = os.times()
                line = {"t": int(t), "load": round(os.getloadavg()[0], 1),
                        "busy": round(1 - ticks[2] / max(1, sum(ticks)), 3), "disk_mb": round(m["disk"] - old_m["disk"]),
                        "swap": round(m["swap"]), "free": round(m["free"]), "compressor": round(m["compressor"]),
                        "pressure": m["pressure"], "written": round(m["written"] - old_m["written"]),
                        "swapped": round(m["swapped"] - old_m["swapped"]),
                        "writers": [[k[0], k[1], round(v)] for k, v in sorted(who.items(), key=lambda x: -x[1])[:12]], "own_seconds": round(sum(me[:4]), 2),
                        "rows": {k: v for k, v in rows.items() if not k.startswith("app:") or k in keep}}
                with open(path, "a") as h:
                    h.write(json.dumps(line, separators=(",", ":")) + "\n")
            old, old_m, before = new, m, t
        except Exception as e:
            with open(path, "a") as h:
                h.write(json.dumps({"t": int(time.time()), "error": type(e).__name__}) + "\n")
        if time.time() + 60 > end:
            break
        while time.time() < t + 55:
            time.sleep(5)
            try:
                disk()
            except Exception:
                pass
        time.sleep(max(0, t + 60 - time.time()))


if __name__ == "__main__":
    main()
