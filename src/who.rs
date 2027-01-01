//! Whose a program is: which session of ph started it, and what it is. The rules are those of phtop/measure.py.
use crate::json::Json;
use crate::mac::{self, Home, Key, Proc, Said};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Default, Debug)]
pub struct Pane {
    pub about: String,
    pub state: String,
    /// The phantom's own, as ph says it.
    pub phantom: bool,
}

#[derive(Clone, Default)]
pub struct Guard {
    /// Empty if it doesn't run.
    pub mode: String,
    pub minutes: u64,
    pub holds: bool,
    /// Seconds to connect, the slower of its 2 addresses.
    pub connect: Option<f64>,
}

/// What other programs and files say. It takes longer than a look, so a thread of its own asks every 10 seconds.
#[derive(Clone, Default)]
pub struct Slow {
    pub said: HashMap<i32, Said>,
    pub at: Option<Instant>,
    /// By name.
    pub panes: HashMap<String, Pane>,
    /// The process of each agent, and its pane.
    pub agents: HashMap<i32, String>,
    /// When each of them began.
    began: HashMap<i32, u64>,
    /// By top, which also counts what is compressed: what each program holds, and when it was asked.
    held: Option<(HashMap<i32, u64>, Instant)>,
    /// When ph was asked for its last answer. None if it gave none.
    pub ph_at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Kind {
    Yours,
    InPh,
    Agent,
    Resting,
    InHeavy,
    PastHeavy,
    Codex,
    Detached,
    LeftOver,
    Ph,
    OtherPh,
    Floor,
    Guard,
    Mac,
    Others,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Yours => "yours",
            Kind::InPh => "in ph",
            Kind::Agent => "",
            Kind::Resting => "resting",
            Kind::InHeavy => "in ph heavy",
            Kind::PastHeavy => "past ph heavy",
            Kind::Codex => "a Codex",
            Kind::Detached => "detached",
            Kind::LeftOver => "left over",
            Kind::Ph => "ph itself",
            Kind::OtherPh => "another ph",
            Kind::Floor => "the Floor",
            Kind::Guard => "the guard",
            Kind::Mac => "macOS",
            Kind::Others => "another user's",
        }
    }
    pub fn says(self) -> &'static str {
        match self {
            Kind::Yours => "Nothing of ph is above it. An agent may have let it go.",
            Kind::InPh => "It runs in a pane of ph, perhaps for an agent.",
            Kind::Agent => "An agent or a program that it started.",
            Kind::Resting => "The agent has nothing to do now.",
            Kind::InHeavy => "A run that waits its turn by ph heavy.",
            Kind::PastHeavy => "It uses a whole core for some time now, and not through ph heavy.",
            Kind::Codex => "A Codex and what it started. phtop can't tell its session yet.",
            Kind::Detached => "Its session is there, but what started it has ended. Others may still use it.",
            Kind::LeftOver => "The session that started it has ended. Others may still use it.",
            Kind::Ph => "ph. If it ends, all sessions end.",
            Kind::OtherPh => "A second ph, for tests, with all that runs in it.",
            Kind::Floor => "The page with the cards beside the phantom.",
            Kind::Guard => "The guard of the Mac. It goes on when this screen closes.",
            Kind::Mac => "It belongs to macOS.",
            Kind::Others => "It belongs to another user, so its size is asked only every 10 seconds.",
        }
    }
    /// No program of this kind can ever be chosen.
    fn locked(self) -> bool {
        self >= Kind::Ph
    }
}

/// Its name, number, cores if they are known, and memory.
pub type Part = (String, i32, Option<f64>, u64);

fn part(p: &Proc) -> Part {
    (p.name.clone(), p.pid, (!p.unknown).then_some(p.cores.max(0.0)), p.mem)
}

#[derive(Clone, Debug)]
pub struct Row {
    pub key: Key,
    pub ppid: i32,
    pub name: String,
    /// How many programs it is.
    pub n: usize,
    pub session: String,
    pub piece: String,
    pub cores: f64,
    /// The cores of a part of it aren't known yet.
    pub unknown: bool,
    pub mem: u64,
    pub disk: f64,
    pub age: u64,
    pub kind: Kind,
    /// Why it can't be chosen. None only if phtop surely knows whose it is.
    pub lock: Option<&'static str>,
    /// It is the agent itself, and not something that an agent started.
    pub agent: bool,
    /// An agent runs in another part of the row, or below it.
    pub agent_inside: bool,
    /// A ph that stands below no other ph runs below it. It can be the window in which the sessions are shown.
    pub window: bool,
    /// In the tree.
    pub depth: usize,
    pub parts: Vec<Part>,
    pub ended: bool,
}

/// What has to be kept from look to look.
#[derive(Clone, Default)]
pub struct Memory {
    /// The ph that the sessions are in. Without an agent nothing else says which of 2 it is.
    daemon: Option<Key>,
    answered: Option<Key>,
    seen_agents: HashSet<Key>,
    owners: HashMap<Key, String>, // a program whose session ended still has a name
    groups: HashMap<i32, String>, // process group: a program that was let go by its parent is still in its group
    busy: HashMap<Key, u8>,       // looks in a row with a whole core
}

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// `4-03:02:01`, `02:01` or `61:02.55` in seconds.
fn seconds(t: &str) -> f64 {
    let (days, rest) = t.split_once('-').unwrap_or(("0", t));
    days.parse::<f64>().unwrap_or(0.0) * 86400.0 + rest.split(':').fold(0.0, |s, p| s * 60.0 + p.parse::<f64>().unwrap_or(0.0))
}

/// What top says of each number: `418 8273K`, with a + or - behind it if it has changed.
fn weights(top: &str) -> HashMap<i32, u64> {
    let table = top.lines().skip_while(|l| !l.starts_with("PID")).skip(1);
    let one = |l: &str| {
        let mut w = l.split_whitespace();
        let (pid, size) = (w.next()?.parse().ok()?, w.next()?.trim_end_matches(['+', '-']));
        let unit = match size.chars().last()? {
            'B' => 1.0,
            'K' => 1024.0,
            'M' => 1048576.0,
            'G' => 1073741824.0,
            _ => return None,
        };
        Some((pid, (size[..size.len() - 1].parse::<f64>().ok()? * unit) as u64))
    };
    table.filter_map(one).collect()
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from)
}

pub fn ph_dir() -> PathBuf {
    std::env::var_os("PH_DIR").filter(|d| !d.is_empty()).map_or_else(|| home().join(".ph"), PathBuf::from)
}

fn read(p: &Path) -> Option<Json> {
    Json::read(&std::fs::read_to_string(p).ok()?)
}

/// The process of each agent that has a pane. Of Copilot only the names of files are read, never a content.
fn agents(by_session: &HashMap<String, String>) -> HashMap<i32, String> {
    let mut found = HashMap::new();
    for f in std::fs::read_dir(home().join(".claude/sessions")).into_iter().flatten().flatten() {
        let Some(j) = read(&f.path()) else { continue };
        if let (Some(pane), Some(pid)) = (by_session.get(j.get("sessionId").str()), j.get("pid").num())
            && wrote(pid as i32, &f)
        {
            found.insert(pid as i32, pane.clone());
        }
    }
    let copilot = home().join(".copilot/session-state");
    for (session, pane) in by_session.iter().filter(|(s, _)| !s.contains('/')) {
        for f in std::fs::read_dir(copilot.join(session)).into_iter().flatten().flatten() {
            let name = f.file_name();
            let pid = name.to_str().and_then(|n| n.strip_prefix("inuse.")?.strip_suffix(".lock")?.parse().ok());
            if let Some(pid) = pid.filter(|p| wrote(*p, &f)) {
                found.entry(pid).or_insert_with(|| pane.clone());
            }
        }
    }
    found
}

/// The program of a session writes its file, so it is older. One that began later only has the number of a program that is gone.
fn wrote(pid: i32, f: &std::fs::DirEntry) -> bool {
    let at = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    at.zip(mac::began(pid)).is_some_and(|(at, began)| began / 1_000_000 <= at.as_secs() + 1)
}

/// What `ph ls --json` says of each pane.
fn panes(all: &Json) -> HashMap<String, Pane> {
    let word = |p: &Json, k: &str| p.get(k).str().to_string();
    let pane = |p: &Json| Pane { about: word(p, "about"), state: word(p, "state"), phantom: p.get("phantom") == &Json::Bool(true) };
    all.list().iter().map(|p| (word(p, "pane"), pane(p))).collect()
}

impl Slow {
    fn agent(&self, p: &Proc) -> Option<&String> {
        self.agents.get(&p.pid).filter(|_| self.began.get(&p.pid) == Some(&p.start))
    }

    /// ps says only what isn't compressed, which can be a tenth of it, and top says all. It takes a third of a second.
    pub fn weigh(&mut self) {
        let at = Instant::now();
        let held = weights(&out("/usr/bin/top", &["-l", "1", "-n", "9999", "-stats", "pid,mem"]).unwrap_or_default());
        if !held.is_empty() {
            self.held = Some((held, at));
            self.hold();
        }
    }

    fn hold(&mut self) {
        let Some((held, at)) = &self.held else { return };
        for (pid, s) in &mut self.said {
            // One that began after top had looked is another program with the same number.
            if let Some(m) = held.get(pid).filter(|_| s.age > at.elapsed().as_secs()) {
                s.mem = *m;
            }
        }
    }

    pub fn ask(&mut self) {
        let mut said = HashMap::new();
        for line in out("/bin/ps", &["-axo", "pid=,etime=,time=,rss="]).unwrap_or_default().lines() {
            let mut rest = line;
            let mut word = || {
                rest = rest.trim_start();
                let (w, r) = rest.split_once(' ').unwrap_or((rest, ""));
                rest = r;
                w
            };
            let (pid, age, cpu, rss) = (word(), word(), word(), word());
            let Ok(pid) = pid.parse() else { continue };
            said.insert(pid, Said { age: seconds(age) as u64, cpu: seconds(cpu), mem: rss.parse::<u64>().unwrap_or(0) * 1024 });
        }
        if !said.is_empty() {
            (self.said, self.at) = (said, Some(Instant::now()));
            self.hold();
        }
        let ph = std::env::var("PH_BIN").ok().filter(|p| !p.is_empty()).unwrap_or_else(|| "ph".into());
        let asked = Instant::now();
        let Some(all) = out(&ph, &["ls", "--json"]).and_then(|s| Json::read(&s)) else { return };
        self.sessions(&all, asked);
    }

    pub fn sessions(&mut self, all: &Json, asked: Instant) {
        let word = |p: &Json, k: &str| p.get(k).str().to_string();
        self.panes = panes(all);
        let by_session = all.list().iter().filter(|p| !p.get("session").str().is_empty()).map(|p| (word(p, "session"), word(p, "pane"))).collect();
        let mut found = agents(&by_session);
        // After /clear the agent's file has the new session before ph has it. As long as its program runs it keeps its pane.
        for (pid, pane) in
            self.agents.drain().filter(|(p, pane)| self.panes.contains_key(pane) && mac::began(*p).is_some_and(|start| Some(&start) == self.began.get(p)))
        {
            found.entry(pid).or_insert(pane);
        }
        self.began = found.keys().filter_map(|p| Some((*p, mac::began(*p)?))).collect();
        self.agents = found;
        self.ph_at = Some(asked);
    }
}

/// From the 2 files of the guard. One that is older than 3 minutes says nothing of now.
pub fn guard() -> Guard {
    let dir = ph_dir().join("plugins-data/phtop");
    let Some(now) = read(&dir.join("now.json")) else { return Guard::default() };
    if now.get("t").num().is_none_or(|t| mac::now() as f64 - t > 180.0) {
        return Guard::default();
    }
    let state = read(&dir.join("state.json")).filter(|s| !s.get("mode").str().is_empty());
    let g = state.as_ref().unwrap_or_else(|| now.get("guard"));
    Guard {
        mode: g.get("mode").str().into(),
        minutes: g.get("minutes").num().unwrap_or(0.0) as u64,
        holds: now.get("guard").get("holds") == &Json::Bool(true),
        connect: now.get("connect").list().iter().filter_map(Json::num).reduce(f64::max),
    }
}

/// A program with 1 busy thread is counted a little under a whole core.
const BUSY: f64 = 0.9;

struct Whose {
    root: Key,
    session: Option<String>,
    kind: Kind,
    heavy: bool,
    owner: Owner,
    lock: Option<&'static str>,
}

/// After so long without a new one, what ph said doesn't count any more. It is asked every 10 seconds.
pub const FRESH: Duration = Duration::from_secs(40);

/// Whose a program is, as far as that is sure.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Owner {
    /// Below an agent that is known, or that agent itself.
    Agent,
    /// Seen below an agent before, and let go since.
    Before,
    /// In a pane of ph, started by its first program.
    Pane,
    /// The first program of a pane.
    PaneItself,
    /// No ph stands above it, up to launchd.
    Outside,
    Unsure,
}

/// What is known of a program when it is asked whether it can be chosen.
struct Known {
    kind: Kind,
    owner: Owner,
    /// It belongs to this user, so its start is known too.
    mine: bool,
    ph: bool,
    /// It is the phantom's agent, or was started by it. Which of these keep the phantom alive phtop can't tell, so it is all of them.
    phantom: bool,
    /// An agent runs below it.
    above: bool,
    /// ph has said which sessions there are, a short time ago and since it began.
    told: bool,
    home: Home,
}

/// Why a program can't be chosen. It begins with "locked": only what is surely known gets a None, and what nobody thought of doesn't.
fn lock(k: &Known) -> Option<&'static str> {
    if k.kind.locked() {
        return Some(k.kind.says());
    }
    if !k.mine {
        return Some(Kind::Others.says());
    }
    if k.phantom {
        return Some("The phantom leads all sessions.");
    }
    if k.ph {
        return Some("It is a part of ph.");
    }
    if k.above {
        return Some("An agent runs below it, and would end with it.");
    }
    if k.home == Home::Unknown && matches!(k.owner, Owner::Outside | Owner::Pane) {
        return Some("macOS doesn't say which file it runs.");
    }
    match k.owner {
        Owner::Outside if k.home == Home::Other => None,
        Owner::Outside => Some(Kind::Mac.says()),
        Owner::Agent | Owner::Before | Owner::Pane if !k.told => Some("ph hasn't said yet which sessions there are."),
        Owner::Agent | Owner::Before | Owner::Pane => None,
        Owner::PaneItself => Some("It is the first program of a pane: close the pane in ph."),
        Owner::Unsure => Some("phtop can't tell for sure whose it is."),
    }
}

const SHELLS: [&str; 9] = ["sh", "bash", "zsh", "dash", "env", "ph", "ph-dev", "timeout", "caffeinate"];

/// The program itself, what started it, and so on up to the first one below launchd.
fn line<'a>(at: &'a HashMap<i32, &'a Proc>, p: &'a Proc) -> impl Iterator<Item = &'a Proc> {
    std::iter::successors(Some(p), |q| at.get(&q.ppid).copied().filter(|u| u.pid > 1 && u.pid != q.pid)).take(50)
}

/// ph, and ph-dev, by which a new version of it is tried.
fn is_ph(p: &Proc) -> bool {
    p.name == "ph" || p.name == "ph-dev"
}

fn named_agent(p: &Proc) -> bool {
    ["claude", "copilot", "codex"].iter().any(|a| p.name.starts_with(a))
}

/// Each program with its owner. `folder` says where one works.
fn whose(all: &[Proc], slow: &Slow, memory: &mut Memory, folder: &dyn Fn(i32) -> String) -> Vec<Whose> {
    let at: HashMap<i32, &Proc> = all.iter().map(|p| (p.pid, p)).collect();
    let is_agent = |p: &Proc| slow.agent(p).is_some();
    let mine: Vec<Option<String>> = all.iter().map(|p| line(&at, p).find_map(|q| slow.agent(q)).cloned()).collect();
    // What stands above an agent, such as the shell of its pane, belongs to ph: with it the session would end.
    let above: HashSet<i32> = slow.agents.keys().filter_map(|a| at.get(a)).filter(|a| is_agent(a)).flat_map(|a| line(&at, a).skip(1).map(|q| q.pid)).collect();
    // `ph heavy` and its run share a process group. What a ph starts in a pane has one of its own, and so has the caffeinate of ph heavy.
    let heavy = |q: &Proc| {
        let below = || all.iter().filter(|c| c.ppid == q.pid);
        is_ph(q) && below().any(|c| c.pgid == q.pgid) && !below().any(|c| c.pgid != q.pgid && c.name != "caffeinate")
    };
    // There can be a second ph, for tests. The real one is above the agents.
    let top = |p: &&Proc| is_ph(p) && p.ppid <= 1 && !heavy(p);
    let sure = all.iter().filter(top).find(|p| above.contains(&p.pid)).or_else(|| all.iter().find(|p| Some(p.key()) == memory.daemon));
    memory.daemon = sure.map(Proc::key);
    let daemon = sure.or_else(|| all.iter().find(top)).map(|p| p.pid);
    // With 2 of them and no agent the first one is only a guess.
    let guess = sure.is_none() && (all.iter().filter(top).count() > 1 || !slow.agents.is_empty());
    for (p, s) in all.iter().zip(&mine) {
        if let Some(s) = s {
            memory.groups.insert(p.pgid, s.clone());
        }
    }
    let groups: HashSet<i32> = all.iter().map(|p| p.pgid).collect();
    memory.groups.retain(|g, _| groups.contains(g));
    let (mut kept, mut left) = (HashMap::new(), HashMap::new());
    for (p, s) in all.iter().zip(&mine) {
        if let Some(s) = s {
            kept.insert(p.key(), s.clone());
        } else if !above.contains(&p.pid) && !line(&at, p).any(|q| Some(q.pid) == daemon) {
            // It was a session's before, or is in the group of one, and nothing is above it any more. What still has ph above it, such as
            // the shell of a pane whose agent has ended, isn't left over.
            if let Some(s) = memory.owners.get(&p.key()).or_else(|| memory.groups.get(&p.pgid)) {
                kept.insert(p.key(), s.clone());
                left.insert(p.pid, s.clone());
            }
        }
    }
    memory.owners = kept;
    let mut found = Vec::new();
    for (p, session) in all.iter().zip(mine) {
        // The last one before `stop`, which has all that it started in its row.
        let below = |stop: &dyn Fn(&Proc) -> bool| line(&at, p).take_while(|q| !stop(q)).last().unwrap_or(p);
        let in_ph = line(&at, p).skip(1).any(|q| Some(q.pid) == daemon);
        // `ph heavy` stands above what it runs, in the same process group. What runs in a pane of a second ph has a group of its own.
        let through = |stop: &dyn Fn(&Proc) -> bool| {
            let up: Vec<&Proc> = line(&at, p).take_while(|q| !stop(q)).collect();
            up.windows(2).any(|w| is_ph(w[1]) && w[0].pgid == w[1].pgid)
        };
        // Something between it and `stop` runs in a pane of a ph, so of another one.
        let inner = |stop: &dyn Fn(&Proc) -> bool| {
            let up: Vec<&Proc> = line(&at, p).take_while(|q| !stop(q)).collect();
            up.windows(2).any(|w| is_ph(w[1]) && w[0].pgid != w[1].pgid)
        };
        // A parent that isn't in the list ended just now, and what stood above it isn't known.
        let whole = line(&at, p).last().is_some_and(|q| q.ppid <= 1);
        let other = line(&at, p).last().filter(|q| top(q) && Some(q.pid) != daemon);
        let w = if let Some(s) = session {
            let root = below(&is_agent); // the agent itself has none before it, so it is its own
            let rests = is_agent(p) && slow.panes.get(&s).is_some_and(|p| p.state == "done" || p.state == "idle");
            Whose {
                root: root.key(),
                session: Some(s),
                kind: if rests { Kind::Resting } else { Kind::Agent },
                heavy: through(&is_agent),
                owner: if inner(&is_agent) { Owner::Unsure } else { Owner::Agent },
                lock: None,
            }
        } else if let Some(o) = other {
            Whose { root: o.key(), session: None, kind: Kind::OtherPh, heavy: false, owner: Owner::Unsure, lock: None }
        } else if let Some(s) = left.get(&p.pid) {
            let root = below(&|q| !left.contains_key(&q.pid));
            let there = slow.agents.values().any(|n| n == s);
            Whose {
                root: root.key(),
                session: Some(s.clone()),
                kind: if there { Kind::Detached } else { Kind::LeftOver },
                heavy: false,
                owner: if inner(&|_| false) { Owner::Unsure } else { Owner::Before },
                lock: None,
            }
        } else if is_ph(p) && !(p.ppid <= 1 && heavy(p)) && (!in_ph || Some(p.ppid) == daemon) || above.contains(&p.pid) {
            Whose {
                root: daemon.and_then(|d| at.get(&d)).map_or(p.key(), |d| d.key()),
                session: None,
                kind: Kind::Ph,
                heavy: false,
                owner: Owner::Unsure,
                lock: None,
            }
        } else {
            let stop = |q: &Proc| Some(q.pid) == daemon;
            let root = below(&stop);
            let place = if in_ph { folder(root.pid) } else { String::new() };
            let kind = if line(&at, p).any(|q| q.home == Home::Floor) {
                Kind::Floor
            } else if in_ph {
                if place.ends_with("/plugins/phtop") { Kind::Guard } else { Kind::InPh }
            } else if line(&at, p).any(heavy) {
                Kind::InHeavy
            } else if root.home == Home::System {
                Kind::Mac
            } else if !root.mine {
                Kind::Others
            } else {
                Kind::Yours
            };
            let owner = if in_ph {
                // Without its folder it could be the guard.
                if place.is_empty() || guess || inner(&stop) {
                    Owner::Unsure
                } else if Some(p.ppid) == daemon {
                    Owner::PaneItself
                } else {
                    Owner::Pane
                }
            } else if !whole || line(&at, p).any(is_ph) {
                Owner::Unsure
            } else {
                Owner::Outside
            };
            Whose { root: root.key(), session: None, kind, heavy: in_ph && through(&stop), owner, lock: None }
        };
        found.push(w);
    }
    // An agent in a pane that has no session here: Codex, or one whose file phtop couldn't read. All in that pane can be its.
    let strange: HashSet<Key> = all.iter().zip(&found).filter(|(p, w)| w.kind == Kind::InPh && named_agent(p)).map(|(_, w)| w.root).collect();
    for (p, w) in all.iter().zip(&mut found).filter(|(_, w)| strange.contains(&w.root)) {
        let mut agents = line(&at, p).skip(1).filter(|q| named_agent(q));
        let below_codex = !named_agent(p) && agents.next().is_some_and(|q| q.name.starts_with("codex")) && agents.all(|q| q.name.starts_with("codex"));
        if !below_codex || w.owner != Owner::Pane {
            w.owner = Owner::Unsure;
        }
    }
    // An answer counts by when it was asked for: one from before ph began is about sessions that are gone.
    let since = daemon.and_then(|d| at.get(&d)).map_or(0, |d| d.start / 1_000_000);
    let confirmed = daemon.is_none_or(|d| slow.agents.is_empty() || above.contains(&d));
    let told = confirmed && slow.ph_at.is_some_and(|t| t.elapsed() < FRESH && mac::now().saturating_sub(t.elapsed().as_secs()) > since);
    // ph answers and isn't in the list, or wasn't asked yet: then what looks like an app could run in it.
    if daemon.is_none() && (told || slow.at.is_none()) {
        found.iter_mut().filter(|w| w.owner != Owner::Agent).for_each(|w| w.owner = Owner::Unsure);
    }
    let daemon_key = daemon.and_then(|d| at.get(&d)).map(|p| p.key());
    if told {
        memory.answered = daemon_key;
        memory.seen_agents = all.iter().filter(|p| is_agent(p) && line(&at, p).any(|q| Some(q.pid) == daemon)).map(Proc::key).collect();
    }
    let stale = slow.ph_at.is_some_and(|t| t.elapsed() >= FRESH) && daemon_key.is_some() && memory.answered == daemon_key;
    let missing_phantom = slow.panes.iter().any(|(pane, info)| {
        info.phantom
            && !slow
                .agents
                .iter()
                .any(|(pid, name)| name == pane && at.get(pid).filter(|a| is_agent(a)).is_some_and(|a| line(&at, a).any(|q| Some(q.pid) == daemon)))
    });
    for (p, w) in all.iter().zip(&mut found) {
        if missing_phantom && w.owner == Owner::Pane {
            w.owner = Owner::Unsure;
        }
        let phantom = w.session.as_ref().and_then(|s| slow.panes.get(s)).is_some_and(|p| p.phantom);
        let told = told
            || stale
                && w.owner == Owner::Agent
                && line(&at, p).any(|q| Some(q.pid) == daemon)
                && line(&at, p).find(|q| is_agent(q) || named_agent(q)).is_some_and(|q| is_agent(q) && memory.seen_agents.contains(&q.key()));
        w.lock = lock(&Known { kind: w.kind, owner: w.owner, mine: p.mine, ph: is_ph(p), phantom, above: above.contains(&p.pid), told, home: p.home });
    }
    found
}

/// The rows of the table: a program with all that it started is one, or in the tree each by itself.
pub fn rows(all: &[Proc], slow: &Slow, memory: &mut Memory, tree: bool, folder: &dyn Fn(i32) -> String) -> Vec<Row> {
    let whose = whose(all, slow, memory, folder);
    let mut parts: HashMap<Key, Vec<usize>> = HashMap::new();
    whose.iter().enumerate().for_each(|(i, w)| parts.entry(w.root).or_default().push(i));
    let at: HashMap<i32, usize> = all.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let is_one = |p: &Proc| slow.agent(p).is_some() || named_agent(p);
    // What stands above an agent, by whatever name: if it ends, the agent may end with it.
    let by: HashMap<i32, &Proc> = all.iter().map(|p| (p.pid, p)).collect();
    let holds: HashSet<i32> = all.iter().filter(|p| is_one(p)).flat_map(|p| line(&by, p).skip(1).map(|q| q.pid)).collect();
    let windows = all.iter().filter(|p| is_ph(p) && !line(&by, p).skip(1).any(is_ph));
    let windows: HashSet<i32> = windows.flat_map(|p| line(&by, p).skip(1).map(|q| q.pid)).collect();
    let mut busy = HashMap::new();
    let mut rows = Vec::new();
    for (key, group) in parts {
        let Some(root) = at.get(&key.0).copied() else { continue };
        let is_agent = slow.agent(&all[root]).is_some();
        let mut kind = whose[root].kind;
        if matches!(kind, Kind::Agent | Kind::InPh) && group.iter().any(|i| whose[*i].heavy) {
            kind = Kind::InHeavy;
        }
        if kind == Kind::InPh && group.iter().any(|i| all[*i].name.starts_with("codex")) {
            kind = Kind::Codex;
        }
        let cores: f64 = group.iter().map(|i| all[*i].cores).sum::<f64>().max(0.0);
        if matches!(kind, Kind::Agent | Kind::InPh) && !is_agent {
            let looks = memory.busy.get(&key).copied().unwrap_or(0);
            let looks = if cores >= BUSY { (looks + 1).min(6) } else { looks.saturating_sub(1) };
            busy.insert(key, looks);
            if looks >= 3 {
                kind = Kind::PastHeavy;
            }
        }
        let session = whose[root].session.clone().unwrap_or_default();
        let piece = slow.panes.get(&session).map_or(String::new(), |p| p.about.clone());
        let session = if kind == Kind::LeftOver { format!("{session}, ended") } else { session };
        let mut sorted = group.clone();
        sorted.sort_by_key(|i| (std::cmp::Reverse(all[*i].mem), all[*i].pid));
        let one = |i: usize| {
            let p = &all[i];
            // Of a program of another user macOS doesn't say when it began, so its number alone isn't sure.
            let kind = if p.mine || kind.locked() { kind } else { Kind::Others };
            Row {
                key: p.key(),
                ppid: p.ppid,
                name: p.name.clone(),
                n: 1,
                session: session.clone(),
                piece: piece.clone(),
                cores: p.cores.max(0.0),
                unknown: p.unknown,
                mem: p.mem,
                disk: p.disk,
                age: p.age,
                kind,
                lock: whose[i].lock,
                agent: is_one(p),
                agent_inside: holds.contains(&p.pid),
                window: windows.contains(&p.pid),
                depth: 0,
                parts: vec![part(p)],
                ended: false,
            }
        };
        if tree {
            rows.extend(group.iter().map(|i| one(*i)));
            continue;
        }
        // A shell only starts the program that counts, so the row is that one: its name, its number, and what is ended if it is chosen.
        let mut top = root;
        let mut leads = HashSet::new();
        if SHELLS.contains(&all[root].name.as_str()) {
            for &i in group.iter().filter(|i| !SHELLS.contains(&all[**i].name.as_str())) {
                let mut child = i;
                while child != root && leads.insert(child) {
                    let Some(&parent) = at.get(&all[child].ppid) else { break };
                    child = parent;
                }
            }
        }
        while SHELLS.contains(&all[top].name.as_str()) && !matches!(kind, Kind::Ph | Kind::OtherPh) {
            // The one that began first, so that it stays the same one as long as it runs.
            let under = |shell: bool| {
                let of = group.iter().filter(|i| all[**i].ppid == all[top].pid && (leads.contains(*i) || shell));
                of.min_by_key(|i| (all[**i].start, all[**i].pid))
            };
            let Some(next) = under(false).or_else(|| under(true)) else { break };
            top = *next;
        }
        let mut r = one(top);
        r.agent_inside |= group.iter().any(|&i| i != top && is_one(&all[i]));
        (r.n, r.cores) = (group.len(), cores);
        r.mem = group.iter().map(|i| all[*i].mem).sum();
        r.disk = group.iter().map(|i| all[*i].disk).sum();
        r.parts = sorted.iter().map(|i| part(&all[*i])).collect();
        r.unknown = group.iter().any(|i| all[*i].unknown);
        rows.push(r);
    }
    memory.busy = busy;
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: i32, ppid: i32, pgid: i32, name: &str) -> Proc {
        Proc { pid, ppid, pgid, start: pid as u64 * 10, mine: true, name: name.into(), mem: 100, ..Default::default() }
    }

    /// launchd, ph with a pane of an agent (its shell, the agent, a test through ph heavy, a server), the Floor, the guard and an app.
    fn mac() -> (Vec<Proc>, Slow) {
        let launchd = Proc { mine: false, start: 0, ..p(1, 0, 1, "launchd") };
        let mut all = vec![launchd, p(10, 1, 10, "ph"), p(20, 10, 20, "zsh"), p(21, 20, 20, "agent")];
        all.extend([p(30, 21, 30, "zsh"), p(31, 30, 30, "ph"), p(32, 31, 30, "test-shop"), p(40, 21, 40, "server"), p(41, 40, 40, "helper")]);
        all.extend([
            p(50, 10, 50, "board"),
            p(60, 10, 60, "sh"),
            p(61, 60, 60, "python3"),
            p(70, 1, 70, "browser"),
            p(71, 70, 70, "tab"),
            p(80, 1, 80, "indexer"),
            p(90, 21, 90, "ph"),
            p(92, 10, 92, "zsh"),
            p(93, 92, 93, "codex"),
            p(95, 10, 95, "zsh"),
            p(96, 95, 96, "ph"),
            p(97, 96, 96, "own-test"),
            Proc { mine: false, start: 0, ..p(99, 21, 99, "root-thing") },
        ]);
        all[9].home = Home::Floor;
        all[14].home = Home::System;
        let mut slow = Slow::default();
        slow.began.insert(21, 210);
        slow.agents.insert(21, "lantern-shop".into());
        slow.panes.insert("lantern-shop".into(), Pane { about: "y12".into(), state: "working".into(), phantom: false });
        slow.ph_at = Some(Instant::now());
        (all, slow)
    }

    fn look(all: &[Proc], slow: &Slow, m: &mut Memory) -> HashMap<i32, Row> {
        let folder = |pid| if pid == 60 { "/x/plugins/phtop".into() } else { "/x".into() };
        rows(all, slow, m, false, &folder).into_iter().map(|r| (r.key.0, r)).collect()
    }

    #[test]
    fn top_says_what_a_program_holds_and_a_new_one_with_its_number_has_its_own() {
        let top = "Processes: 9\nPhysMem: 20G used\n\nPID    MEM\n418    8273K\n7      29G+\n8      346M-\nx      1M\n9      none\n";
        let all = weights(top);
        assert_eq!((all.len(), all[&418], all[&7], all[&8]), (3, 8273 * 1024, 29 << 30, 346 << 20));
        let said = |age| Said { age, cpu: 0.0, mem: 5 };
        let ago = Instant::now() - std::time::Duration::from_secs(20);
        let mut slow = Slow { said: HashMap::from([(7, said(500)), (8, said(20)), (10, said(500))]), held: Some((all, ago)), ..Default::default() };
        slow.hold();
        assert_eq!((slow.said[&7].mem, slow.said[&8].mem, slow.said[&10].mem), (29 << 30, 5, 5));
    }

    #[test]
    fn a_row_says_that_the_cores_of_a_part_are_unknown() {
        let (mut all, slow) = mac();
        let at = all.iter().position(|p| p.pid == 41).unwrap();
        (all[at].unknown, all[at].cores) = (true, 0.0);
        let r = look(&all, &slow, &mut Memory::default());
        assert!(r[&40].unknown && !r[&70].unknown);
        assert_eq!(r[&40].parts.iter().map(|p| p.2).collect::<Vec<_>>(), [Some(0.0), None]);
    }

    /// Each program by itself, as in the tree: whether it can be chosen.
    fn free(all: &[Proc], slow: &Slow, m: &mut Memory, pids: &[i32]) -> Vec<bool> {
        let r: HashMap<i32, Row> = rows(all, slow, m, true, &|_| "/x".into()).into_iter().map(|r| (r.key.0, r)).collect();
        pids.iter().map(|p| r[p].lock.is_none()).collect()
    }

    #[test]
    fn the_first_program_of_a_pane_explains_how_to_close_it() {
        let (all, slow) = mac();
        let r = rows(&all, &slow, &mut Memory::default(), true, &|_| "/x".into());
        assert_eq!(r.iter().find(|r| r.key.0 == 95).unwrap().lock, Some("It is the first program of a pane: close the pane in ph."));
    }

    #[test]
    fn a_stale_answer_only_counts_for_agents_seen_under_the_same_daemon() {
        let (mut all, mut slow) = mac();
        let m = &mut Memory::default();
        free(&all, &slow, m, &[21]);
        slow.ph_at = Instant::now().checked_sub(FRESH);
        all.push(p(110, 21, 110, "copilot"));
        assert_eq!(free(&all, &slow, m, &[21, 40, 97, 110]), [true, true, false, false]);
        all[1].start += 1;
        assert_eq!(free(&all, &slow, m, &[21, 40]), [false, false]);
    }

    #[test]
    fn replacing_an_agent_with_the_same_number_invalidates_its_answer() {
        let (mut all, slow) = mac();
        let m = &mut Memory::default();
        assert_eq!(free(&all, &slow, m, &[97]), [true]);
        all.iter_mut().find(|p| p.pid == 21).unwrap().start += 1;
        assert_eq!(free(&all, &slow, m, &[97]), [false]);
    }

    #[test]
    fn only_the_work_below_an_unassigned_codex_is_free() {
        let (mut all, mut slow) = mac();
        all.extend([p(110, 93, 110, "worker"), p(111, 92, 111, "reader")]);
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[93, 110, 111]), [false, true, false]);
        slow.panes.insert("missing".into(), Pane { phantom: true, ..Default::default() });
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[110]), [false]);
    }

    #[test]
    fn an_unlocated_phantom_locks_unassigned_pane_work() {
        let (all, mut slow) = mac();
        slow.panes.insert("missing".into(), Pane { phantom: true, ..Default::default() });
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[97, 40, 70]), [false, true, true]);
    }

    #[test]
    fn named_agents_are_marked_without_a_session() {
        let (mut all, slow) = mac();
        all.push(p(110, 1, 110, "copilot"));
        let r = look(&all, &slow, &mut Memory::default());
        assert!(r[&110].agent && r[&93].agent);
    }

    #[test]
    fn pane_wording_allows_for_an_agent() {
        assert_eq!(Kind::InPh.says(), "It runs in a pane of ph, perhaps for an agent.");
    }

    #[test]
    fn outside_describes_only_current_ancestry() {
        assert_eq!(Kind::Yours.says(), "Nothing of ph is above it. An agent may have let it go.");
    }

    #[test]
    fn a_remembered_daemon_needs_a_surviving_agent_from_its_answer() {
        let (mut all, slow) = mac();
        let m = &mut Memory::default();
        assert_eq!(free(&all, &slow, m, &[97]), [true]);
        all.retain(|p| p.pid != 21);
        assert_eq!(free(&all, &slow, m, &[97]), [false]);
    }

    #[test]
    fn a_lone_second_ph_during_restart_is_only_a_guess() {
        let (mut all, slow) = mac();
        all.retain(|p| p.pid != 10);
        all.extend([p(5, 1, 5, "ph"), p(6, 5, 6, "sh"), p(7, 6, 7, "reader")]);
        assert_eq!(look(&all, &slow, &mut Memory::default())[&7].lock, Some("phtop can't tell for sure whose it is."));
    }

    #[test]
    fn an_earlier_script_keeps_its_row_in_a_pipe() {
        let (mut all, slow) = mac();
        all.push(p(98, 95, 95, "reader"));
        let r = look(&all, &slow, &mut Memory::default());
        assert_eq!((r[&97].name.as_str(), r[&97].n), ("own-test", 4));
    }

    #[test]
    fn the_shell_of_a_pane_is_locked_and_what_it_runs_is_not() {
        let (all, slow) = mac();
        let m = &mut Memory::default();
        // The person's own shell in ph, its ph heavy, and the test; the shell above an agent, the agent, and its server; an app.
        assert_eq!(free(&all, &slow, m, &[95, 96, 97, 20, 21, 40, 70]), [false, false, true, false, true, true, true]);
        assert_eq!(free(&all, &slow, m, &[1, 10, 50, 80, 90, 99]), [false; 6]);
    }

    #[test]
    fn what_is_above_an_agent_is_locked_also_when_no_ph_is_found() {
        let (mut all, mut slow) = mac();
        all.retain(|p| p.pid != 10);
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[20, 21, 40]), [false, true, true]);
        slow.began.insert(41, 410);
        slow.agents.insert(41, "glass-works".into()); // an agent that the server of another one started
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[20, 21, 40, 41]), [false, false, false, true]);
    }

    #[test]
    fn each_program_has_its_session_and_what_it_is() {
        let (all, slow) = mac();
        let r = look(&all, &slow, &mut Memory::default());
        let is = |pid: i32| (r[&pid].name.as_str(), r[&pid].n, r[&pid].session.as_str(), r[&pid].kind);
        assert_eq!(is(21), ("agent", 1, "lantern-shop", Kind::Agent));
        assert_eq!(is(32), ("test-shop", 3, "lantern-shop", Kind::InHeavy));
        assert_eq!(is(40), ("server", 2, "lantern-shop", Kind::Agent));
        assert_eq!(is(10), ("ph", 2, "", Kind::Ph)); // with the shell of the pane
        assert_eq!(is(50), ("board", 1, "", Kind::Floor));
        assert_eq!(is(61), ("python3", 2, "", Kind::Guard));
        assert_eq!(is(70), ("browser", 2, "", Kind::Yours));
        assert_eq!(is(80), ("indexer", 1, "", Kind::Mac));
        assert_eq!(r[&32].piece, "y12");
        assert_eq!(is(90), ("ph", 1, "lantern-shop", Kind::Agent)); // such as ph wait
        assert_eq!(is(93), ("codex", 2, "", Kind::Codex));
        assert_eq!(is(97), ("own-test", 3, "", Kind::InHeavy)); // from a shell of the person's own in ph
        assert_eq!(is(99), ("root-thing", 1, "lantern-shop", Kind::Others));
        for pid in [10, 50, 61, 80, 99] {
            assert!(r[&pid].lock.is_some());
        }
    }

    #[test]
    fn a_program_whose_session_ended_is_left_over_and_a_new_one_with_its_number_is_not() {
        let (mut all, mut slow) = mac();
        let mut m = Memory::default();
        look(&all, &slow, &mut m);
        all.retain(|p| ![20, 21, 30, 31, 32].contains(&p.pid));
        slow.agents.clear();
        all.iter_mut().filter(|p| p.pid == 40).for_each(|p| p.ppid = 1);
        let r = look(&all, &slow, &mut m);
        assert_eq!((r[&40].session.as_str(), r[&40].kind, r[&40].n), ("lantern-shop, ended", Kind::LeftOver, 2));
        all.retain(|p| p.pid != 41 && p.pid != 40);
        all.push(Proc { start: 999, ..p(40, 1, 45, "other") });
        assert_eq!(look(&all, &slow, &mut m)[&40].kind, Kind::Yours);
    }

    #[test]
    fn the_shell_of_a_pane_is_not_left_over_when_its_agent_has_ended() {
        let (mut all, mut slow) = mac();
        let mut m = Memory::default();
        look(&all, &slow, &mut m);
        all.retain(|p| ![21, 30, 31, 32].contains(&p.pid));
        slow.agents.clear();
        all.iter_mut().filter(|p| p.pid == 40).for_each(|p| (p.ppid, p.pgid) = (1, 20)); // in the group of the shell and the agent
        let r = look(&all, &slow, &mut m);
        assert_eq!((r[&20].session.as_str(), r[&20].kind), ("", Kind::InPh));
        assert_eq!(r[&40].kind, Kind::LeftOver);
    }

    #[test]
    fn the_shell_above_an_agent_is_not_left_over_when_no_ph_is_found() {
        let (mut all, slow) = mac();
        all.retain(|p| p.pid != 10);
        assert!(!look(&all, &slow, &mut Memory::default()).values().any(|r| r.kind == Kind::Detached));
    }

    #[test]
    fn a_second_ph_is_a_row_of_its_own_and_not_ph_heavy() {
        let (mut all, mut slow) = mac();
        let mut m = Memory::default();
        all.splice(0..0, [p(5, 1, 5, "ph"), p(6, 5, 6, "zsh"), p(7, 6, 7, "ph")]); // it stands first in the list
        all.extend([p(34, 21, 34, "ph"), p(35, 34, 35, "pane-test")]); // and one that an agent started
        let r = look(&all, &slow, &mut m);
        assert_eq!((r[&5].name.as_str(), r[&5].n, r[&5].kind), ("ph", 3, Kind::OtherPh));
        assert_eq!((r[&10].n, r[&10].kind), (2, Kind::Ph));
        assert_eq!((r[&35].n, r[&35].kind), (2, Kind::Agent));
        assert_eq!(r[&32].kind, Kind::InHeavy);
        // The real one is known also after its last agent.
        all.retain(|p| ![21, 30, 31, 32, 34, 35].contains(&p.pid));
        slow.agents.clear();
        let r = look(&all, &slow, &mut m);
        assert_eq!((r[&5].kind, r[&10].kind, r[&20].kind), (Kind::OtherPh, Kind::Ph, Kind::InPh));
    }

    #[test]
    fn a_row_is_the_program_that_it_names_and_not_the_shell_above_it() {
        let (mut all, slow) = mac();
        all.push(Proc { mem: 9999, ..p(98, 96, 96, "larger-one") }); // it began later, so the row stays the first one
        let r = look(&all, &slow, &mut Memory::default());
        assert_eq!((r[&97].name.as_str(), r[&97].n), ("own-test", 4));
        assert!([95, 96, 98].iter().all(|pid| !r.contains_key(pid)));
    }

    #[test]
    fn nothing_in_ph_can_be_chosen_before_ph_has_said_its_sessions() {
        let (mut all, mut slow) = mac();
        let ours = [21, 40, 97, 70]; // an agent, its server, a run in the person's own pane, and an app, which has nothing to do with ph
        slow.ph_at = None;
        assert_eq!(free(&all, &slow, &mut Memory::default(), &ours), [false, false, false, true]);
        slow.ph_at = Instant::now().checked_sub(FRESH);
        assert_eq!(free(&all, &slow, &mut Memory::default(), &ours), [false, false, false, true]);
        slow.ph_at = Some(Instant::now());
        assert_eq!(free(&all, &slow, &mut Memory::default(), &ours), [true; 4]);
        all[1].start = (mac::now() + 5) * 1_000_000; // ph began anew after its last answer
        assert_eq!(free(&all, &slow, &mut Memory::default(), &ours), [false, false, false, true]);
    }

    #[test]
    fn the_agent_itself_has_a_mark() {
        let (all, slow) = mac();
        let r = look(&all, &slow, &mut Memory::default());
        assert_eq!((r[&21].agent, r[&40].agent, r[&70].agent), (true, false, false));
    }

    #[test]
    fn the_phantom_is_locked_with_all_that_it_started() {
        let (mut all, mut slow) = mac();
        let m = &mut Memory::default();
        all.extend([p(24, 10, 24, "zsh"), p(25, 24, 25, "agent")]); // another agent, which stays free as long as it isn't the phantom
        slow.began.insert(25, 250);
        slow.agents.insert(25, "glass-works".into());
        let some = [21, 32, 40, 41, 25, 97, 70];
        assert_eq!(free(&all, &slow, m, &some), [true; 7]);
        slow.panes.get_mut("lantern-shop").unwrap().phantom = true;
        assert_eq!(free(&all, &slow, m, &some), [false, false, false, false, true, true, true]);
        assert_eq!(look(&all, &slow, m)[&21].lock, Some("The phantom leads all sessions."));
        all.iter_mut().filter(|p| p.pid == 40).for_each(|p| p.ppid = 1); // let go by the phantom
        assert_eq!(free(&all, &slow, m, &[40, 41]), [false; 2]);
    }

    #[test]
    fn ph_ls_says_which_pane_is_the_phantoms() {
        let said = r#"[{"pane":"a","about":"x","state":"idle","phantom":true},{"pane":"b","phantom":false},{"pane":"c"}]"#;
        let panes = panes(&Json::read(said).unwrap());
        assert_eq!((panes["a"].about.as_str(), panes["a"].state.as_str()), ("x", "idle"));
        assert_eq!((panes["a"].phantom, panes["b"].phantom, panes["c"].phantom), (true, false, false));
    }

    #[test]
    fn ph_dev_is_a_ph_too_with_all_that_runs_in_it() {
        let (mut all, slow) = mac();
        all.splice(0..0, [p(5, 1, 5, "ph-dev"), p(6, 5, 6, "zsh"), p(7, 6, 7, "shop")]);
        let m = &mut Memory::default();
        let r = look(&all, &slow, m);
        assert_eq!((r[&5].n, r[&5].kind, r[&10].kind), (3, Kind::OtherPh, Kind::Ph));
        assert_eq!(free(&all, &slow, m, &[5, 6, 7]), [false; 3]);
    }

    #[test]
    fn what_has_no_path_or_no_folder_is_locked() {
        let (mut all, slow) = mac();
        let lost = |pid| if pid == 60 { String::new() } else { "/x".into() }; // the guard's folder can't be read
        let r = rows(&all, &slow, &mut Memory::default(), false, &lost);
        let is = |pid| r.iter().find(|r| r.key.0 == pid).is_some_and(|r| r.lock.is_none());
        assert_eq!((is(61), is(97)), (false, true));
        for home in [(40, Home::Unknown), (70, Home::Unknown), (71, Home::System), (97, Home::Unknown)] {
            all.iter_mut().filter(|p| p.pid == home.0).for_each(|p| p.home = home.1);
        }
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[40, 70, 71, 97]), [true, false, false, false]);
    }

    #[test]
    fn a_ph_that_an_agent_started_is_another_ph_also_when_its_starter_is_gone() {
        let (mut all, slow) = mac();
        let m = &mut Memory::default();
        all.extend([p(36, 21, 36, "ph"), p(37, 36, 37, "zsh"), p(38, 37, 38, "shop")]);
        look(&all, &slow, m);
        all.iter_mut().filter(|p| p.pid == 36).for_each(|p| p.ppid = 1);
        let r = look(&all, &slow, m);
        assert_eq!((r[&36].n, r[&36].kind), (3, Kind::OtherPh));
        assert_eq!(free(&all, &slow, m, &[36, 37, 38]), [false; 3]);
    }

    #[test]
    fn a_ph_heavy_whose_shell_has_ended_is_not_another_ph() {
        let (mut all, slow) = mac();
        let known = &mut Memory::default();
        look(&all, &slow, known);
        all.retain(|p| p.pid != 30);
        all.iter_mut().filter(|p| p.pid == 31).for_each(|p| p.ppid = 1);
        all.push(p(33, 31, 33, "caffeinate"));
        all.swap(1, 4); // it stands before the real ph
        assert_eq!(all[1].pid, 31);
        // Seen below its agent before it is that session's, and else nobody's.
        assert_eq!((look(&all, &slow, known)[&32].kind, free(&all, &slow, known, &[31, 32])), (Kind::Detached, vec![false, true]));
        let new = &mut Memory::default();
        let r = look(&all, &slow, new);
        assert_eq!((r[&32].kind, r[&10].kind, r[&10].n), (Kind::InHeavy, Kind::Ph, 2));
        assert_eq!(free(&all, &slow, new, &[31, 32]), [false, false]);
    }

    #[test]
    fn in_doubt_it_is_locked() {
        let (mut all, mut slow) = mac();
        // An agent without a session in a pane, and what it started; a ph that an agent started, and what runs in its pane.
        all.extend([p(100, 10, 100, "zsh"), p(101, 100, 101, "claude"), p(102, 101, 102, "server")]);
        all.extend([p(34, 21, 34, "ph"), p(35, 34, 35, "zsh"), p(36, 35, 36, "shop")]);
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[93, 101, 102, 34, 35, 36]), [false; 6]);
        // An app whose parent isn't in the list.
        all.iter_mut().filter(|p| p.pid == 71).for_each(|p| p.ppid = 999);
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[70, 71, 97]), [true, false, true]);
        // 2 of them, and no agent that says which one is the real ph.
        all.splice(0..0, [p(5, 1, 5, "ph"), p(6, 5, 6, "zsh"), p(7, 6, 7, "shop")]);
        slow.agents.clear();
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[7, 97, 70]), [false, false, true]);
        all.drain(0..3);
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[97, 70]), [true, true]);
    }

    #[test]
    fn an_app_is_locked_while_ph_answers_and_is_not_found() {
        let (mut all, mut slow) = mac();
        all[1].name = "renamed".into();
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[92, 70, 21]), [false, false, true]);
        slow.ph_at = None; // it wasn't asked yet
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[92, 70]), [false, false]);
        all.retain(|p| p.pid != 10);
        slow.agents.clear();
        slow.at = Some(Instant::now()); // it was, and there is none
        assert_eq!(free(&all, &slow, &mut Memory::default(), &[70]), [true]);
    }

    #[test]
    fn past_ph_heavy_is_said_after_3_looks_with_a_core() {
        let (mut all, slow) = mac();
        let mut m = Memory::default();
        all[7].cores = 1.5; // the server
        all[6].cores = 3.0; // the test in ph heavy
        look(&all, &slow, &mut m);
        assert_eq!(look(&all, &slow, &mut m)[&40].kind, Kind::Agent);
        let r = look(&all, &slow, &mut m);
        assert_eq!((r[&40].kind, r[&32].kind), (Kind::PastHeavy, Kind::InHeavy));
        all[7].cores = 0.0;
        assert_eq!(look(&all, &slow, &mut m)[&40].kind, Kind::Agent);
    }
}

#[cfg(test)]
mod ending_tests {
    use super::*;
    #[test]
    fn an_agent_in_another_part_of_a_row_is_reported() {
        let p = |pid, ppid, name: &str| Proc { pid, ppid, pgid: pid, start: 1, mine: true, name: name.into(), ..Default::default() };
        let all = [p(12, 1, "fixture"), p(13, 12, "helper"), p(14, 13, "codex")];
        let rows = rows(&all, &Slow::default(), &mut Memory::default(), false, &|_| String::new());
        assert!(!rows[0].agent);
        assert!(rows[0].agent_inside);
        // Beside the program that names the row, and not below it.
        let all = [p(12, 1, "sh"), p(13, 12, "fixture"), p(14, 12, "codex")];
        let row = super::rows(&all, &Slow::default(), &mut Memory::default(), false, &|_| String::new()).remove(0);
        assert_eq!((row.key.0, row.agent_inside), (13, true));
    }

    #[test]
    fn an_agent_below_a_program_is_reported_in_the_tree_too() {
        let p = |pid, ppid, name: &str| Proc { pid, ppid, pgid: pid, start: 1, mine: true, name: name.into(), ..Default::default() };
        let all = [p(12, 1, "fixture"), p(13, 12, "helper"), p(14, 13, "codex"), p(15, 12, "other")];
        let rows = rows(&all, &Slow::default(), &mut Memory::default(), true, &|_| String::new());
        let mut inside: Vec<_> = rows.iter().map(|r| (r.key.0, r.agent_inside)).collect();
        inside.sort();
        assert_eq!(inside, [(12, true), (13, true), (14, false), (15, false)]);
    }

    #[test]
    fn a_window_of_ph_is_reported_and_what_runs_in_ph_is_not() {
        let p = |pid, ppid, name: &str| Proc { pid, ppid, pgid: pid, start: 1, mine: true, name: name.into(), ..Default::default() };
        // A terminal with a shell and ph in it, an app, and the daemon with an agent that waits by a ph of its own.
        let all = [p(12, 1, "fixture"), p(13, 12, "zsh"), p(14, 13, "ph"), p(15, 1, "other"), p(20, 1, "ph"), p(21, 20, "codex"), p(22, 21, "ph")];
        for (tree, says) in [(false, vec![12]), (true, vec![12, 13])] {
            let rows = rows(&all, &Slow::default(), &mut Memory::default(), tree, &|_| String::new());
            let mut windows: Vec<_> = rows.iter().filter(|r| r.window).map(|r| r.key.0).collect();
            windows.sort();
            assert_eq!(windows, says);
        }
    }
}
