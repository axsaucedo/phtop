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
    agent: &'static str,
    inside: bool,
    shared: bool,
}

impl Target {
    fn from(r: &Row) -> Option<Self> {
        (!r.ended && r.lock.is_none()).then(|| Self {
            key: r.key,
            name: r.name.clone(),
            session: r.session.clone(),
            agent: match (r.agent, r.kind) {
                (false, _) => "",
                (true, Kind::Resting) => "a resting agent",
                _ => "an agent at work",
            },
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
        [self.agent, if self.inside { "an agent runs in this row" } else { "" }, if self.shared { "others may still use it" } else { "" }]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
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

#[cfg(test)]
mod tests {
    use super::*;
    fn target() -> Target {
        Target { key: (325, 17), name: "fixture".into(), session: "sample".into(), agent: "", inside: false, shared: false }
    }

    #[test]
    fn delivery_checks_each_identity_right_before_the_fake_sender() {
        use std::cell::RefCell;
        let mut t = target();
        let calls = RefCell::new(Vec::new());
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            assert!(deliver(
                &t,
                signal,
                || {
                    calls.borrow_mut().push("lock");
                    Some(t.clone())
                },
                |pid| {
                    calls.borrow_mut().push("start");
                    assert_eq!(pid, t.key.0);
                    Some(t.key.1)
                },
                |pid, sig| {
                    calls.borrow_mut().push("send");
                    assert_eq!((pid, sig), (t.key.0, signal));
                    true
                }
            ));
            assert_eq!(calls.take(), ["lock", "start", "send"]);
        }
        for pid in [-5, 0, 1, std::process::id() as i32] {
            t.key.0 = pid;
            assert!(!deliver(&t, libc::SIGTERM, || Some(t.clone()), |_| Some(t.key.1), |_, _| panic!("forbidden pid")));
        }
        t.key = (325, 0);
        assert!(!deliver(&t, libc::SIGTERM, || Some(t.clone()), |_| Some(0), |_, _| panic!("unknown start")));
    }

    #[test]
    fn reused_pid_and_changed_lock_never_reach_the_sender() {
        let t = target();
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            for start in [None, Some(t.key.1 + 1)] {
                assert!(!deliver(&t, signal, || Some(t.clone()), |_| start, |_, _| panic!("replacement")));
            }
            for fresh in [None, Some(Target { inside: true, ..t.clone() }), Some(Target { session: "other".into(), ..t.clone() })] {
                assert!(!deliver(&t, signal, || fresh, |_| Some(t.key.1), |_, _| panic!("changed or locked")));
            }
        }
    }

    #[test]
    fn question_fits_every_target_and_keeps_text_in_its_field() {
        let t = Target { name: "Yes\r\n\x1b[2J".into(), session: "X".repeat(80), agent: "an agent at work", inside: true, shared: true, ..target() };
        let l = lines(&[t.clone(), t.clone()], (110, 10), true).unwrap();
        assert!(l[0].contains("SIGKILL"));
        assert_eq!(l[1], "325  Yes[2J  session XXXXXXXXXXXXXX~");
        assert_eq!(l[2], "an agent at work, an agent runs in this row, others may still use it");
        assert_eq!(l[3], l[1]);
        assert!(screen(l, "0248").contains("Type 0248"));
        assert!(lines(&[t.clone(), t.clone()], (110, 7), false).is_err());
        assert!(lines(&[t], (60, 10), false).is_err());
    }
}
