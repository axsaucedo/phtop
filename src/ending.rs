//! Keep the identity on the screen through confirmation, delivery and the later survivor check.
use crate::{app::App, mac, question, who};
use mac::Key;
use std::time::{Duration, Instant};
use who::{Kind, Row};

#[derive(Clone, Debug, PartialEq)]
struct Target {
    key: Key,
    name: String,
    session: String,
    agent: bool,
    inside: bool,
    shared: bool,
}

impl Target {
    fn from(r: &Row) -> Option<Self> {
        (!r.ended && r.lock.is_none()).then(|| Self {
            key: r.key,
            name: r.name.clone(),
            session: r.session.clone(),
            agent: r.agent,
            inside: r.agent_inside,
            shared: matches!(r.kind, Kind::Detached | Kind::LeftOver | Kind::Yours),
        })
    }

    fn label(&self) -> String {
        fn short(s: &str) -> String {
            let mut chars = s.chars().filter(|c| !c.is_control()).map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '?' });
            let mut out: String = chars.by_ref().take(14).collect();
            if chars.next().is_some() {
                out.push('~');
            }
            if out.trim().is_empty() {
                return "(none)".into();
            }
            out
        }
        format!("{}  {}  session {}", self.key.0, short(&self.name), short(&self.session))
    }

    fn warning(&self) -> String {
        let mut warnings = Vec::new();
        if self.agent {
            warnings.push("an agent at work");
        }
        if self.inside {
            warnings.push("an agent runs in this row");
        }
        if self.shared {
            warnings.push("others may still use it");
        }
        warnings.join(", ")
    }
}

fn lines(targets: &[Target], size: (usize, usize), force: bool) -> Result<Vec<String>, &'static str> {
    let mut lines = vec![if force { "Force the survivors to end (SIGKILL)?" } else { "End the chosen programs (SIGTERM)?" }.into()];
    for t in targets {
        lines.push(t.label());
        let warning = t.warning();
        if !warning.is_empty() {
            lines.push(warning);
        }
    }
    lines.push("Type 0000 to confirm. Any other key cancels.".into());
    if size.0 < 60 || lines.len() + 2 > size.1 || lines.iter().any(|l| l.len() + 4 >= size.0) {
        return Err("The whole question will not fit. Nothing ended.");
    }
    Ok(lines)
}

fn screen(mut lines: Vec<String>, code: &str) -> String {
    *lines.last_mut().unwrap() = format!("Type {code} to confirm. Any other key cancels.");
    let width = lines.iter().map(String::len).max().unwrap();
    let edge = format!("+{}+", "-".repeat(width + 2));
    let mut out = format!("\x1b[?2026h\x1b[m\x1b[2J\x1b[H{edge}");
    for l in lines {
        out += &format!("\r\n| {l:width$} |");
    }
    format!("{out}\r\n{edge}\x1b[?2026l")
}

fn deliver(
    t: &Target,
    signal: i32,
    fresh: impl FnOnce() -> Option<Target>,
    began: impl FnOnce(i32) -> Option<u64>,
    send: impl FnOnce(i32, i32) -> bool,
) -> bool {
    let (pid, start) = t.key;
    pid > 1 && pid != std::process::id() as i32 && start != 0 && fresh().as_ref() == Some(t) && began(pid) == Some(start) && send(pid, signal)
}

type Batch = (Instant, Vec<(Target, bool)>);

#[derive(Default)]
pub struct Ending {
    pending: Option<Batch>,
    survivors: Vec<Target>,
}

impl Ending {
    pub fn due(&self) -> Option<Instant> {
        self.pending.as_ref().map(|p| p.0)
    }

    pub fn finish(&mut self, app: &mut App) {
        if self.due().is_none_or(|t| Instant::now() < t) {
            return;
        }
        self.survivors.clear();
        let mut lines = vec!["Results after 3 seconds".into()];
        for (t, sent) in self.pending.take().unwrap().1 {
            let state = if !sent {
                "skipped"
            } else {
                match mac::alive(t.key) {
                    Some(true) => {
                        self.survivors.push(t.clone());
                        "stayed"
                    }
                    Some(false) => "ended",
                    None => "unknown",
                }
            };
            lines.push(format!("{state}  {}", t.label()));
        }
        if !self.survivors.is_empty() {
            lines.push("f asks to force the survivors to end.".into());
        }
        app.results = lines;
    }

    pub fn ask(&mut self, app: &App, force: bool, slow: &who::Slow, memory: &who::Memory) -> Result<&'static str, &'static str> {
        let pane = question::pane()?;
        if self.pending.is_some() {
            return Err("Waiting three seconds for the previous answer.");
        }
        let targets = if force {
            self.survivors.clone()
        } else {
            let picked: Vec<_> = app.rows.iter().filter(|r| app.chosen.contains(&r.key)).filter_map(Target::from).collect();
            if picked.len() != app.chosen.len() {
                return Err("The choice changed. Choose again.");
            }
            picked
        };
        if targets.is_empty() {
            return Err(if force { "No survivors to force." } else { "Choose programs with space first." });
        }
        let lines = lines(&targets, app.size, force)?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_| "Clock unavailable.")?.as_nanos();
        let verb = if force { "Force" } else { "End" };
        let msg = format!("{verb} {}? [{stamp}]", targets.iter().map(Target::label).collect::<Vec<_>>().join(", "));
        if msg.len() > 2048 {
            return Err("Too many programs for one question.");
        }
        let _report = question::confirm(&pane, &msg, |code| screen(lines, code))?;
        let mut result = Vec::new();
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        for t in targets {
            let fresh = || {
                let mut slow = slow.clone();
                let asked = Instant::now();
                let all = question::listing(asked + Duration::from_secs(1)).ok()?;
                if question::pane().ok().as_ref() != Some(&pane) || !question::blocked(&all, &pane, &msg) {
                    return None;
                }
                slow.sessions(&all, asked);
                let procs = mac::Looks::default().look(&slow.said, slow.at);
                let mut memory = memory.clone();
                let rows = who::rows(&procs, &slow, &mut memory, app.tree, &mac::folder);
                if let Some(row) = rows.iter().find(|r| r.key == t.key) {
                    return Target::from(row);
                }
                let parts = who::rows(&procs, &slow, &mut memory, true, &mac::folder);
                Target::from(parts.iter().find(|r| r.key == t.key)?)
            };
            let sent = deliver(
                &t,
                signal,
                fresh,
                |pid| {
                    if crate::ENDS.load(std::sync::atomic::Ordering::Relaxed) { None } else { mac::began(pid) }
                },
                |pid, sig| unsafe { libc::kill(pid, sig) == 0 },
            );
            result.push((t, sent));
        }
        self.survivors.clear();
        self.pending = Some((Instant::now() + Duration::from_secs(3), result));
        Ok("Checking which programs stayed in three seconds.")
    }
}
