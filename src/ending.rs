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
    window: bool,
    others: &'static str,
    /// What else is in its row, only to be said: it changes all the time, and that is no other program.
    more: usize,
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
            window: r.window,
            others: match r.kind {
                Kind::Detached | Kind::LeftOver => "others may still use it",
                Kind::Yours => "an agent may have let it go",
                _ => "",
            },
            more: r.n.saturating_sub(1),
        })
    }

    /// Still the program that the question named, in all that it said of it.
    fn is(&self, named: &Target) -> bool {
        Target { more: named.more, ..self.clone() } == *named
    }

    fn label(&self) -> String {
        format!("{}  {}", self.key.0, self.named())
    }

    fn named(&self) -> String {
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
        // No space stays in a name, or it could look like the field of the session.
        format!("{}  session {}", short(&self.name).replace(' ', "_"), short(&self.session))
    }

    fn warning(&self) -> String {
        [self.agent, if self.inside { "an agent runs in this row" } else { "" }, self.others]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Many programs in few lines: those with the same words have them once, and each still has its number.
fn together(targets: &[Target], width: usize) -> Vec<String> {
    let mut groups: Vec<(Vec<String>, Vec<&Target>)> = Vec::new();
    for t in targets {
        let window = if t.window { "a window of ph runs in it and may close" } else { "" };
        let more = if t.more > 0 { "other programs in its row get no signal" } else { "" };
        let says: Vec<String> = [t.named(), t.warning(), window.into(), more.into()].into_iter().filter(|s| !s.is_empty()).collect();
        // By the whole name, which the line may cut.
        match groups.iter_mut().find(|(s, all)| *s == says && (&all[0].name, &all[0].session) == (&t.name, &t.session)) {
            Some(g) => g.1.push(t),
            None => groups.push((says, vec![t])),
        }
    }
    let mut lines = Vec::new();
    for (says, all) in groups {
        lines.push(format!("{} x {}", all.len(), says[0]));
        lines.extend(says[1..].iter().map(|s| format!("  {s}")));
        let mut line = String::from(" ");
        for t in all {
            let number = format!(" {}", t.key.0);
            if line.len() + number.len() > width {
                lines.push(std::mem::replace(&mut line, " ".into()));
            }
            line += &number;
        }
        lines.push(line);
    }
    lines
}

/// What ph shows of the question, and by which phtop knows it again.
fn message(verb: &str, targets: &[Target], stamp: u128) -> Result<String, &'static str> {
    let each = targets.iter().map(Target::label).collect::<Vec<_>>().join(", ");
    let whole = |s: String| Some(format!("{verb} {s}? [{stamp}]")).filter(|m| m.len() <= 2048);
    whole(each).or_else(|| whole(together(targets, usize::MAX).join("; "))).ok_or("Too many programs for one question.")
}

fn lines(targets: &[Target], size: (usize, usize), force: bool) -> Result<Vec<String>, &'static str> {
    let mut lines = vec![if force { "Force the survivors to end (SIGKILL)?" } else { "End the chosen programs (SIGTERM)?" }.into()];
    for t in targets {
        let more = match t.more {
            0 => String::new(),
            1 => "1 more program in this row gets no signal".into(),
            n => format!("{n} more programs in this row get no signal"),
        };
        let window = if t.window { "a window of ph runs in it and may close" } else { "" };
        lines.extend([t.label(), more, t.warning(), window.into()].into_iter().filter(|l| !l.is_empty()));
    }
    if lines.len() + 3 > size.1 {
        lines.truncate(1);
        lines.extend(together(targets, size.0.saturating_sub(5)));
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

/// What a number and a start are now, by these programs and what ph has just said. In a table one of them can have lost its row to
/// another, and then it is looked at by itself.
fn again(key: Key, all: &[mac::Proc], slow: &who::Slow, memory: &who::Memory, tree: bool, folder: &dyn Fn(i32) -> String) -> Option<Target> {
    let row = |tree| who::rows(all, slow, &mut memory.clone(), tree, folder).into_iter().find(|r| r.key == key);
    Target::from(&row(tree).or_else(|| row(true))?)
}

/// The only way to a signal. Between the last look at the start and the signal are microseconds in which a number could go to another program.
fn deliver(
    t: &Target,
    signal: i32,
    fresh: impl FnOnce() -> Option<Target>,
    ends: impl FnOnce() -> bool,
    began: impl FnOnce(i32) -> Option<u64>,
    send: impl FnOnce(i32, i32) -> bool,
) -> bool {
    let (pid, start) = t.key;
    pid > 1 && pid != std::process::id() as i32 && start != 0 && fresh().is_some_and(|f| f.is(t)) && !ends() && began(pid) == Some(start) && send(pid, signal)
}

/// Whether an agent below it had its signal in this same answer. Then it can be gone by now, and that is no other program than the named one.
fn lost_its_agent(t: &Target, rows: &[Row], sent: &[(Target, bool)]) -> bool {
    let below = |agent: &Target| {
        let first = rows.iter().find(|r| r.key == agent.key);
        let mut up = std::iter::successors(first, |r| rows.iter().find(|q| !q.ended && q.key.0 == r.ppid)).take(50).skip(1);
        up.any(|r| r.key == t.key)
    };
    sent.iter().any(|(a, sent)| *sent && !a.agent.is_empty() && below(a))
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
        self.finish_with(app, mac::alive);
    }

    fn finish_with(&mut self, app: &mut App, alive: impl Fn(Key) -> Option<bool>) {
        if self.due().is_none_or(|t| Instant::now() < t) {
            return;
        }
        self.survivors.clear();
        let mut lines = vec!["Results after 3 seconds".into()];
        for (t, sent) in self.pending.take().unwrap().1 {
            let state = match alive(t.key) {
                // Also without a signal: a shell ends by itself once the program that it started has ended.
                Some(false) => "ended",
                _ if !sent => "skipped",
                Some(true) => {
                    self.survivors.push(t.clone());
                    "stayed"
                }
                None => "unknown",
            };
            lines.push(format!("{state}  {}", t.label()));
        }
        if lines.len() + 5 > app.size.1 {
            // The box has no room for all, and those that didn't end count more.
            let all = lines.len();
            lines.retain(|l| !l.starts_with("ended  "));
            lines.insert(1, format!("{} ended", all - lines.len()));
            let room = app.size.1.saturating_sub(5).max(2);
            if lines.len() > room {
                let more = lines.len() - room;
                lines.truncate(room);
                lines.push(format!("and {more} more that didn't end or are unknown"));
            }
        }
        if !self.survivors.is_empty() {
            lines.push("f asks to force the survivors to end.".into());
        }
        app.results = lines;
    }

    fn selection(&self, app: &App, force: bool) -> Result<Vec<Target>, &'static str> {
        let mut targets: Vec<_> = if force {
            // By what is known of them now: once its parent has ended, a program is left over, and the question has to say so.
            self.survivors.iter().filter_map(|t| Target::from(app.rows.iter().find(|r| r.key == t.key)?)).collect()
        } else {
            let picked: Vec<_> = app.rows.iter().filter(|r| app.chosen.contains(&r.key)).filter_map(Target::from).collect();
            if picked.len() != app.chosen.len() {
                return Err("The choice changed. Choose again.");
            }
            picked
        };
        let no_row = |t: &Target| app.rows.iter().all(|r| r.key != t.key);
        if targets.is_empty() {
            return Err(if force && self.survivors.iter().any(no_row) {
                "The survivors have no row here. Choose them again."
            } else if force {
                "No survivors to force."
            } else {
                "Choose programs with space first."
            });
        }
        // The youngest first, so a child before its parent: what a program started has another owner once that has ended, and would be left out.
        targets.sort_by_key(|t| std::cmp::Reverse(t.key.1));
        Ok(targets)
    }

    pub fn ask(&mut self, app: &App, force: bool, slow: &who::Slow, memory: &who::Memory) -> Result<&'static str, &'static str> {
        let pane = question::pane()?;
        if self.pending.is_some() {
            return Err("Waiting three seconds for the previous answer.");
        }
        let targets = self.selection(app, force)?;
        let lines = lines(&targets, app.size, force)?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_| "Clock unavailable.")?.as_nanos();
        let verb = if force { "Force" } else { "End" };
        let msg = message(verb, &targets, stamp)?;
        let _report = question::confirm(&pane, &msg, |code| screen(lines, code))?;
        let mut result = Vec::new();
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        for t in targets {
            let lost = lost_its_agent(&t, &app.rows, &result);
            let fresh = || {
                let mut slow = slow.clone();
                let asked = Instant::now();
                let all = question::listing(asked + Duration::from_secs(1)).ok()?;
                if question::pane().ok().as_ref() != Some(&pane) || !question::blocked(&all, &pane, &msg) {
                    return None;
                }
                slow.sessions(&all, asked);
                let now = again(t.key, &mac::Looks::default().look(&slow.said, slow.at), &slow, memory, app.tree, &mac::folder)?;
                Some(Target { inside: now.inside || lost, ..now })
            };
            let sent = deliver(
                &t,
                signal,
                fresh,
                || crate::ENDS.load(std::sync::atomic::Ordering::Relaxed),
                mac::began,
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
        Target { key: (325, 17), name: "fixture".into(), session: "sample".into(), agent: "", inside: false, window: false, others: "", more: 0 }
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
                || false,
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
            assert!(!deliver(&t, libc::SIGTERM, || Some(t.clone()), || false, |_| Some(t.key.1), |_, _| panic!("forbidden pid")));
        }
        t.key = (325, 0);
        assert!(!deliver(&t, libc::SIGTERM, || Some(t.clone()), || false, |_| Some(0), |_, _| panic!("unknown start")));
    }

    #[test]
    fn reused_pid_and_changed_lock_never_reach_the_sender() {
        let t = target();
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            for start in [None, Some(t.key.1 + 1)] {
                assert!(!deliver(&t, signal, || Some(t.clone()), || false, |_| start, |_, _| panic!("replacement")));
            }
            let other = [
                Target { inside: true, ..t.clone() },
                Target { window: true, ..t.clone() },
                Target { session: "other".into(), ..t.clone() },
                Target { name: "other".into(), ..t.clone() },
                Target { agent: "an agent at work", ..t.clone() },
                Target { others: "others may still use it", ..t.clone() },
                Target { key: (t.key.0 + 1, t.key.1), ..t.clone() },
            ];
            for fresh in other.into_iter().map(Some).chain([None]) {
                assert!(!deliver(&t, signal, || fresh, || false, |_| Some(t.key.1), |_, _| panic!("changed or locked")));
            }
        }
    }

    #[test]
    fn once_phtop_has_to_end_nothing_more_gets_a_signal() {
        let t = target();
        assert!(!deliver(&t, libc::SIGTERM, || Some(t.clone()), || true, |_| Some(t.key.1), |_, _| panic!("phtop ends")));
    }

    #[test]
    fn another_number_of_programs_in_the_row_is_still_the_same_program() {
        let t = target();
        assert!(deliver(&t, libc::SIGTERM, || Some(Target { more: 5, ..t.clone() }), || false, |_| Some(t.key.1), |_, _| true));
    }

    #[test]
    fn only_an_agent_below_it_that_had_its_signal_may_be_gone() {
        let p = |pid, ppid, name: &str| mac::Proc { pid, ppid, start: pid as u64, mine: true, name: name.into(), ..Default::default() };
        let all = [p(12, 1, "fixture"), p(13, 12, "sh"), p(14, 13, "codex"), p(15, 13, "helper"), p(16, 1, "codex")];
        let rows = who::rows(&all, &who::Slow::default(), &mut who::Memory::default(), true, &|_| String::new());
        let t = |pid: i32, agent| Target { key: (pid, pid as u64), agent, ..target() };
        let lost = |of, agent, sent| lost_its_agent(&t(of, ""), &rows, &[(agent, sent)]);
        let agent = |pid| t(pid, "an agent at work");
        assert!(lost(12, agent(14), true) && lost(13, agent(14), true));
        // It was skipped, it is no agent, it runs somewhere else, or it is the program itself.
        assert!(!lost(12, agent(14), false) && !lost(12, t(15, ""), true));
        assert!(!lost(12, agent(16), true) && !lost(14, agent(14), true));
        assert!(!lost_its_agent(&t(12, ""), &rows, &[]));
    }

    #[test]
    fn a_program_is_looked_at_again_with_its_lock_and_never_the_one_beside_it() {
        let p = |pid, ppid, name: &str| mac::Proc { pid, ppid, pgid: 12, start: pid as u64, mine: true, name: name.into(), ..Default::default() };
        let all = [p(12, 1, "sh"), p(13, 12, "first"), p(14, 12, "second")];
        let mut slow = who::Slow::default();
        slow.at = Some(Instant::now());
        let name = |key, all: &[mac::Proc], slow: &who::Slow, tree| again(key, all, slow, &who::Memory::default(), tree, &|_| String::new()).map(|t| t.name);
        for tree in [false, true] {
            assert_eq!(name((13, 13), &all, &slow, tree).as_deref(), Some("first"));
            // The table names only the first, and the other one is found all the same.
            assert_eq!(name((14, 14), &all, &slow, tree).as_deref(), Some("second"));
            // It has ended, and the row has the name of the other one. Or its number has a new program.
            assert_eq!(name((13, 13), &[all[0].clone(), all[2].clone()], &slow, tree), None);
            assert_eq!(name((13, 12), &all, &slow, tree), None);
        }
        // A new lock: ph has answered and isn't among the programs, so they could be its own.
        slow.ph_at = Some(Instant::now());
        for tree in [false, true] {
            assert_eq!(name((13, 13), &all, &slow, tree), None);
        }
    }

    #[test]
    fn question_fits_every_target_and_keeps_text_in_its_field() {
        let t = Target {
            name: "Yes\r\n\x1b[2J".into(),
            session: "X".repeat(80),
            agent: "an agent at work",
            inside: true,
            others: "others may still use it",
            ..target()
        };
        let l = lines(&[t.clone(), t.clone()], (110, 10), true).unwrap();
        assert!(l[0].contains("SIGKILL"));
        assert_eq!(l[1], "325  Yes[2J  session XXXXXXXXXXXXXX~");
        assert_eq!(l[2], "an agent at work, an agent runs in this row, others may still use it");
        assert_eq!(l[3], l[1]);
        let named = Target { name: "x  session y".into(), ..target() };
        assert_eq!(named.label(), "325  x__session_y  session sample");
        assert!(screen(l, "0248").contains("Type 0248"));
        // The longest of all still fits into 80 columns.
        let long = Target { key: (99999, 17), name: "X".repeat(80), agent: "a resting agent", others: "an agent may have let it go", ..t.clone() };
        for (more, says) in [(1, "1 more program in this row gets no signal"), (1234, "1234 more programs in this row get no signal")] {
            let l = lines(&[Target { more, window: true, ..long.clone() }], (80, 10), false).unwrap();
            assert_eq!((l[1].as_str(), l[2].as_str()), ("99999  XXXXXXXXXXXXXX~  session XXXXXXXXXXXXXX~", says));
            assert_eq!((l[3].as_str(), l[4].as_str()), (long.warning().as_str(), "a window of ph runs in it and may close"));
        }
        assert!(lines(&[t.clone(), t.clone()], (110, 6), false).is_err());
        assert!(lines(&[t], (60, 10), false).is_err());
    }

    #[test]
    fn many_programs_fit_into_one_question_and_each_keeps_its_number() {
        let mut all: Vec<Target> = (1000..1040).map(|n| Target { key: (n, 17), name: "tab".into(), ..target() }).collect();
        all.push(Target { key: (999, 5), name: "browser".into(), window: true, ..target() });
        let l = lines(&all, (80, 20), false).unwrap();
        assert!(l.len() < 12 && l.iter().any(|l| l == "40 x tab  session sample") && l.iter().any(|l| l == "1 x browser  session sample"), "{l:?}");
        assert!(l.iter().any(|l| l.contains("a window of ph runs in it")));
        let numbers: Vec<i32> =
            l[1..l.len() - 1].iter().filter(|l| l.starts_with("  ")).flat_map(|l| l.split_whitespace()).filter_map(|n| n.parse().ok()).collect();
        assert_eq!(numbers, (1000..1040).chain([999]).collect::<Vec<_>>());
        // Those with other words stand apart, and few programs are named one by one as before.
        let other = [all[0].clone(), Target { others: "others may still use it", ..all[1].clone() }];
        assert_eq!(together(&other, 70).iter().filter(|l| l.starts_with("1 x tab")).count(), 2);
        assert!(lines(&all[..2], (80, 20), false).unwrap()[1].starts_with("1000  tab"));
        let more = [Target { more: 3, ..all[0].clone() }, all[1].clone()];
        assert_eq!(
            together(&more, 70),
            ["1 x tab  session sample", "  other programs in its row get no signal", "  1000", "1 x tab  session sample", "  1001"]
        );
        let alike = ["a name that is cut one", "a name that is cut two"].map(|n| Target { name: n.into(), ..target() });
        assert_eq!(together(&alike, 70).iter().filter(|l| l.starts_with("1 x a_name")).count(), 2);
        let hundred: Vec<Target> = (2000..2100).map(|n| Target { key: (n, 17), name: "tab".into(), ..target() }).collect();
        for these in [&all[..2], &all[..], &hundred[..]] {
            let m = message("End", these, 7).unwrap();
            assert!(m.len() <= 2048 && m.ends_with("[7]") && these.iter().all(|t| m.contains(&t.key.0.to_string())));
        }
        let many: Vec<Target> = (10000..11000).map(|n| Target { key: (n, 17), ..target() }).collect();
        assert!(message("End", &many, 7).is_err() && lines(&many, (80, 20), false).is_err());
    }

    #[test]
    fn of_many_results_those_that_stayed_are_named() {
        let batch = (100..140).map(|pid| (Target { key: (pid, 10), ..target() }, true)).collect();
        let mut ending = Ending { pending: Some((Instant::now(), batch)), survivors: vec![] };
        let mut app = App::new();
        ending.finish_with(&mut app, |(pid, _)| Some(pid == 120));
        assert_eq!(app.results.len(), 4);
        assert!(app.results[1] == "39 ended" && app.results[2].starts_with("stayed  120"), "{:?}", app.results);
        // More than the box has room for: it says how many, and how to go on.
        let batch = (100..140).map(|pid| (Target { key: (pid, 10), ..target() }, true)).collect();
        ending.pending = Some((Instant::now(), batch));
        ending.finish_with(&mut app, |_| Some(true));
        let l = &app.results;
        assert!(l.len() <= app.size.1 - 2 && l[l.len() - 2].starts_with("and 23 more") && l[l.len() - 1].starts_with("f asks"), "{l:?}");
        assert_eq!(ending.survivors.len(), 40);
    }

    #[test]
    fn the_question_says_whether_an_agent_works_or_rests_and_what_others_may_use() {
        let p = mac::Proc { pid: 325, start: 17, mine: true, name: "fixture".into(), ..Default::default() };
        let mut r = who::rows(&[p], &who::Slow::default(), &mut who::Memory::default(), true, &|_| String::new()).remove(0);
        r.lock = None;
        assert_eq!(Target::from(&Row { n: 4, ..r.clone() }).unwrap().more, 3);
        assert!(Target::from(&Row { window: true, ..r.clone() }).unwrap().window);
        for (agent, kind, says) in [
            (true, Kind::Agent, "an agent at work"),
            (true, Kind::Codex, "an agent at work"),
            (true, Kind::Resting, "a resting agent"),
            (false, Kind::Agent, ""),
            (false, Kind::Yours, "an agent may have let it go"),
            (false, Kind::Detached, "others may still use it"),
            (false, Kind::LeftOver, "others may still use it"),
        ] {
            (r.agent, r.kind) = (agent, kind);
            assert_eq!(Target::from(&r).unwrap().warning(), says);
        }
    }

    #[test]
    fn the_question_freezes_only_free_live_rows_and_force_uses_only_survivors() {
        let p = mac::Proc { pid: 325, start: 17, mine: true, name: "fixture".into(), ..Default::default() };
        let mut app = App::new();
        app.rows = who::rows(&[p], &who::Slow::default(), &mut who::Memory::default(), true, &|_| String::new());
        app.rows[0].lock = None;
        app.chosen.insert((325, 17));
        let mut ending = Ending::default();
        // A chosen program is no survivor.
        assert!(ending.selection(&app, true).is_err());
        let picked = ending.selection(&app, false).unwrap();
        assert_eq!(picked[0].name, "fixture");
        // One that was chosen and has no row any more: not even the other one is asked about.
        app.chosen.insert((326, 17));
        assert!(ending.selection(&app, false).is_err());
        app.chosen.remove(&(326, 17));
        app.rows[0].name = "other".into();
        app.rows[0].ended = true;
        assert!(ending.selection(&app, false).is_err());
        app.rows[0].ended = false;
        app.rows[0].lock = Some("locked");
        assert!(ending.selection(&app, false).is_err());
        assert!(ending.selection(&app, true).is_err());
        ending.survivors = picked;
        assert!(ending.selection(&app, true).is_err());
        (app.rows[0].lock, app.rows[0].kind) = (None, Kind::LeftOver);
        let force = ending.selection(&app, true).unwrap();
        assert_eq!((force[0].name.as_str(), force[0].others), ("other", "others may still use it"));
        app.rows[0].ended = true;
        assert_eq!(ending.selection(&app, true), Err("No survivors to force."));
        app.rows.clear();
        assert_eq!(ending.selection(&app, true), Err("The survivors have no row here. Choose them again."));
    }

    #[test]
    fn a_child_gets_its_signal_before_its_parent_however_the_table_is_sorted() {
        let p = |pid, start| mac::Proc { pid, start, mine: true, name: "fixture".into(), ..Default::default() };
        let mut app = App::new();
        app.rows = who::rows(&[p(7, 30), p(9, 10), p(8, 20)], &who::Slow::default(), &mut who::Memory::default(), true, &|_| String::new());
        app.rows.iter_mut().for_each(|r| r.lock = None);
        app.chosen = app.rows.iter().map(|r| r.key).collect();
        let mut ending = Ending::default();
        for _ in 0..2 {
            let starts = |force| ending.selection(&app, force).unwrap().iter().map(|t| t.key.1).collect::<Vec<_>>();
            assert_eq!(starts(false), [30, 20, 10]);
            app.rows.reverse();
        }
        ending.survivors = app.rows.iter().filter_map(Target::from).collect();
        ending.survivors.sort_by_key(|t| t.key.1);
        assert_eq!(ending.selection(&app, true).unwrap().iter().map(|t| t.key.1).collect::<Vec<_>>(), [30, 20, 10]);
    }

    #[test]
    fn only_delivered_survivors_can_be_forced_after_three_seconds() {
        let batch = (2..=7).map(|pid| (Target { key: (pid, 10), ..target() }, pid < 5)).collect();
        let mut ending = Ending { pending: Some((Instant::now() + Duration::from_secs(3), batch)), survivors: vec![] };
        let mut app = App::new();
        ending.finish_with(&mut app, |_| panic!("too soon"));
        assert!(app.results.is_empty() && ending.survivors.is_empty());
        ending.pending.as_mut().unwrap().0 = Instant::now();
        ending.finish_with(&mut app, |(pid, _)| match pid {
            2 | 6 => Some(false),
            3 | 5 => Some(true),
            _ => None,
        });
        for (i, text) in ["ended  2", "stayed  3", "unknown  4", "skipped  5", "ended  6", "skipped  7"].iter().enumerate() {
            assert!(app.results[i + 1].starts_with(text));
        }
        assert_eq!(ending.survivors.iter().map(|t| t.key).collect::<Vec<_>>(), [(3, 10)]);
    }
}
