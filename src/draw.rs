//! The picture, in letters and colours of the terminal.
use crate::app::{App, Col};
use crate::who::{Kind, Row};

pub type Rgb = (u8, u8, u8);
/// ph turns this very colour into that of the theme (docs/look.md there, "Neon in a pane"), and the deep one is the ground of a selection.
const LEAD: Rgb = (184, 44, 255);
const DEEP: Rgb = (55, 13, 77);
const BLUE: Rgb = (0, 176, 255);
const WHITE: Rgb = (255, 255, 255);
const DIM: Rgb = (140, 132, 155);
const DARK: Rgb = (66, 58, 80);
const AMBER: Rgb = (255, 184, 60);
const RED: Rgb = (255, 94, 110);

#[derive(Clone, Copy, PartialEq, Default)]
struct Style {
    fg: Option<Rgb>,
    bg: Option<Rgb>,
    bold: bool,
}

#[derive(Clone, Copy)]
struct Cell {
    c: char, // '\0' is the right half of a wide one
    s: Style,
}
const EMPTY: Cell = Cell { c: ' ', s: Style { fg: None, bg: None, bold: false } };

struct Page {
    w: usize,
    lines: Vec<Vec<Cell>>,
}

/// How many cells a letter takes. Control characters and marks without a width take none and aren't drawn.
fn wide(c: char) -> usize {
    match c as u32 {
        0..=0x1f | 0x7f..=0x9f | 0x300..=0x36f | 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xe0000..=0xe0fff => 0,
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn length(s: &str) -> usize {
    s.chars().map(wide).sum()
}

/// At most n cells of it, with a sign if it was longer.
fn fit(s: &str, n: usize) -> String {
    let drawn = s.chars().filter(|c| wide(*c) > 0);
    if length(s) <= n {
        return drawn.collect();
    }
    let mut w = 1;
    let mut out: String = drawn
        .take_while(|c| {
            w += wide(*c);
            w <= n
        })
        .collect();
    if n > 0 {
        out.push('…');
    }
    out
}

impl Page {
    fn new(w: usize, h: usize) -> Page {
        Page { w, lines: vec![vec![EMPTY; w]; h] }
    }
    /// Writes at x, and gives the place after it.
    fn put(&mut self, x: usize, y: usize, text: &str, fg: Option<Rgb>, bold: bool) -> usize {
        let Some(line) = self.lines.get_mut(y) else { return x };
        let mut at = x;
        for c in text.chars() {
            let n = wide(c);
            if at + n > self.w {
                break;
            }
            for i in 0..n {
                line[at + i] = Cell { c: if i == 0 { c } else { '\0' }, s: Style { fg, bold, bg: line[at + i].s.bg } };
            }
            at += n;
        }
        at
    }
    fn right(&mut self, end: usize, y: usize, text: &str, fg: Option<Rgb>) {
        self.put(end.saturating_sub(length(text)), y, text, fg, false);
    }
    fn out(self, full: bool) -> Vec<String> {
        let colour = |c: Rgb| {
            if full {
                return format!("2;{};{};{}", c.0, c.1, c.2);
            }
            let six = |v: u8| match v {
                0..48 => 0,
                48..115 => 1,
                _ => (v as u32 - 35) / 40,
            };
            format!("5;{}", 16 + 36 * six(c.0) + 6 * six(c.1) + six(c.2))
        };
        let line = |l: Vec<Cell>| {
            let (mut s, mut last) = (String::from("\x1b[m"), Style::default());
            for c in l.iter().filter(|c| c.c != '\0') {
                if c.s != last {
                    s += if c.s.bold { "\x1b[0;1" } else { "\x1b[0" };
                    s += &c.s.fg.map_or(String::new(), |f| format!(";38;{}", colour(f)));
                    s += &c.s.bg.map_or(String::new(), |b| format!(";48;{}", colour(b)));
                    s.push('m');
                    last = c.s;
                }
                s.push(c.c);
            }
            s + "\x1b[m"
        };
        self.lines.into_iter().map(line).collect()
    }
}

/// How many lines stand above the first row, and how many rows there is room for.
pub fn head(h: usize) -> usize {
    if h >= 20 { 7 } else { 3 }
}
pub fn room(h: usize) -> usize {
    h.saturating_sub(head(h) + 2).max(1)
}

/// The columns that this width has room for: each with its first cell and its width.
pub fn columns(w: usize) -> Vec<(Col, usize, usize)> {
    let mut all = vec![(Col::Cores, 6), (Col::Memory, 8)];
    if w >= 96 {
        all.insert(0, (Col::Id, 6));
    }
    if w >= 84 {
        all.extend([(Col::Disk, 9), (Col::Runs, 9)]);
    }
    all.push((Col::What, 14));
    let rest = w.saturating_sub(all.iter().map(|c| c.1 + 1).sum::<usize>() + 5);
    let names = if w >= 112 { vec![(Col::Program, 35), (Col::Session, 25), (Col::Piece, 40)] } else { vec![(Col::Program, 55), (Col::Session, 45)] };
    let mut x = 4;
    let names = names.into_iter().map(|(c, share)| (c, (rest * share / 100).saturating_sub(1)));
    names
        .chain(all)
        .map(|(c, n)| {
            let from = x;
            x += n + 1;
            (c, from, n)
        })
        .collect()
}

fn title(c: Col) -> &'static str {
    match c {
        Col::Program => "Program",
        Col::Session => "Session",
        Col::Piece => "Piece",
        Col::Id => "Id",
        Col::Cores => "Cores",
        Col::Memory => "Memory",
        Col::Disk => "Disk/s",
        Col::Runs => "Runs for",
        Col::What => "What it is",
    }
}

/// `?` as long as nobody knows, and never a 0 that isn't one.
fn cores(n: f64, unknown: bool) -> String {
    if unknown && n < 0.05 { "?".into() } else { format!("{n:.1}") }
}

fn size(b: f64) -> String {
    const MB: f64 = 1048576.0;
    if b >= 1000.0 * MB { format!("{:.1} GB", b / MB / 1024.0) } else { format!("{:.0} MB", b / MB) }
}
fn disk(b: f64) -> String {
    match b {
        ..50_000.0 => "0".into(),
        ..1_000_000.0 => format!("{:.0} kB", b / 1024.0),
        _ => size(b),
    }
}
fn long(s: u64) -> String {
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} m", s / 60),
        3600..=86399 => format!("{} h {:02} m", s / 3600, s / 60 % 60),
        _ => format!("{} d", s / 86400),
    }
}

fn colour(k: Kind) -> Rgb {
    match k {
        Kind::PastHeavy | Kind::Detached => AMBER,
        Kind::LeftOver => RED,
        Kind::Ph | Kind::Floor | Kind::Guard => LEAD,
        _ => DIM,
    }
}

fn guard(app: &App) -> (String, Rgb) {
    let g = &app.guard;
    let warns = match app.machine.pressure {
        ..=1 => "macOS doesn't warn of memory.",
        2..=3 => "macOS warns of memory.",
        _ => "macOS says that memory is critical.",
    };
    let holds = if g.holds { "lets new runs of ph heavy wait, since memory is short" } else { "holds no run" };
    let says = match g.mode.as_str() {
        "trial" => format!("The guard is on trial, minute {} of 60, and {holds}.", g.minutes),
        "on" => format!("The guard is on and {holds}."),
        "off" => "The guard is off: it only records.".into(),
        "over" => format!("The guard's trial is over after {} minutes: it only records.", g.minutes),
        _ => "The guard doesn't run.".into(),
    };
    (format!("{says} {warns}"), if g.holds || app.machine.pressure > 1 || g.mode.is_empty() { AMBER } else { DIM })
}

fn gauges(p: &mut Page, app: &App, y: usize, bars: bool) {
    let (m, slow) = (&app.machine, app.guard.connect);
    let part = |a: f64, b: f64| if b > 0.0 { (a / b).clamp(0.0, 1.0) } else { 0.0 };
    let wide = p.w >= 84;
    let w = (p.w - 1) / if wide { 6 } else { 5 };
    let short = w < 20;
    let name = |long: &'static str, brief: &'static str| if short { brief } else { long };
    let net = slow.map_or("?".into(), |s| format!("{s:.2} s"));
    let all = [
        ("Cores", format!("{:.1}", m.busy), format!("of {:.0}", m.cores), part(m.busy, m.cores), LEAD),
        // 120 is the limit over which ph heavy lets nothing begin.
        ("Load", format!("{:.0}", m.load), String::new(), part(m.load, 120.0), if m.load > 120.0 { AMBER } else { LEAD }),
        (name("Memory", "Mem"), format!("{:.1}", m.used), format!("of {:.0} GB", m.memory), part(m.used, m.memory), if m.pressure > 1 { AMBER } else { BLUE }),
        ("Swap", format!("{:.1}", m.swap), format!("of {:.0} GB", m.swap_total), part(m.swap, m.swap_total), BLUE),
        (name("Connection", "Net"), net, String::new(), part(slow.unwrap_or(0.0), 2.0), if slow.is_some_and(|s| s > 2.0) { AMBER } else { LEAD }),
    ];
    let packed = (name("Compressed", "Packed"), format!("{:.1}", m.compressed), "GB".to_string(), part(m.compressed, m.memory), BLUE);
    let mut all = Vec::from(all);
    if wide {
        all.insert(3, packed);
    }
    for (i, (name, value, of, share, c)) in all.into_iter().enumerate() {
        let x = 1 + i * w;
        let at = p.put(x, y, name, Some(DIM), false);
        let at = p.put(at + 1, y, &value, (c == AMBER).then_some(AMBER), true);
        if !short && at + 1 + length(&of) < x + w {
            p.put(at + 1, y, &of, Some(DIM), false);
        }
        if bars {
            let n = w.saturating_sub(2);
            let full = ((share * n as f64).round() as usize).max(usize::from(share > 0.0));
            let at = p.put(x, y + 1, &"━".repeat(full), Some(c), false);
            p.put(at, y + 1, &"━".repeat(n - full), Some(DARK), false);
        }
    }
}

fn row(p: &mut Page, app: &App, r: &Row, y: usize, at: bool) {
    let chosen = app.chosen.contains(&r.key);
    if chosen || at {
        p.lines[y].iter_mut().for_each(|c| c.s.bg = Some(DEEP));
    }
    let quiet = r.lock.is_some() || r.ended;
    let fg = if quiet { Some(DIM) } else { (chosen || at).then_some(WHITE) };
    if at {
        p.put(0, y, "▌", Some(LEAD), false);
    }
    let mark = if chosen {
        "✓"
    } else if quiet {
        " "
    } else {
        "·"
    };
    p.put(2, y, mark, Some(if chosen { LEAD } else { DIM }), chosen);
    for (c, x, n) in columns(p.w) {
        match c {
            Col::Program => {
                let count = if r.n > 1 { format!(", {}", r.n) } else { String::new() };
                let indent = if app.tree && r.depth > 0 { "  ".repeat(r.depth.min(6) - 1) + "└ " } else { String::new() };
                let name = fit(&r.name, n.saturating_sub(length(&count) + length(&indent)));
                let x = p.put(x, y, &fit(&indent, n), Some(DIM), false);
                let x = p.put(x, y, &name, fg, false);
                p.put(x, y, &count, Some(DIM), false);
            }
            Col::Session => drop(p.put(x, y, &fit(&r.session, n), fg, false)),
            Col::Piece => drop(p.put(x, y, &fit(&r.piece, n), Some(DIM), false)),
            Col::Id => p.right(x + n, y, &r.key.0.to_string(), Some(DIM)),
            Col::Cores => p.right(x + n, y, &cores(r.cores, r.unknown), fg),
            Col::Memory => p.right(x + n, y, &size(r.mem as f64), fg),
            Col::Disk => p.right(x + n, y, &disk(r.disk), fg),
            Col::Runs => p.right(x + n, y, &long(r.age), fg),
            Col::What if r.ended => drop(p.put(x + 1, y, "ended", Some(DIM), false)),
            Col::What => drop(p.put(x + 1, y, &fit(r.kind.word(), n), Some(colour(r.kind)), false)),
        }
    }
}

/// What it is: a box over the table.
fn detail(p: &mut Page, app: &App, r: &Row) {
    let state = match app.states.get(&r.session).map_or("", String::as_str) {
        "working" => ", at work",
        "blocked" => ", waits for you",
        "done" | "idle" => ", resting",
        _ => "",
    };
    let of = if r.n > 1 { format!("number {}, and {} more that belong to it", r.key.0, r.n - 1) } else { format!("number {}", r.key.0) };
    let mut l = vec![(r.name.clone(), None, true), (format!("It is {of}. It has run for {}.", long(r.age)), Some(DIM), false)];
    if !r.session.is_empty() {
        l.push((format!("Session {}{state}", r.session), None, false));
    }
    if !r.piece.is_empty() {
        l.push((r.piece.clone(), Some(DIM), false));
    }
    let says = match r.kind {
        _ if r.ended => "It has ended.",
        Kind::Agent if r.agent => "It is the agent itself.",
        Kind::Agent => "An agent started it.",
        k => k.says(),
    };
    l.push((says.into(), Some(colour(r.kind)), false));
    if let Some(why) = r.lock.filter(|w| !r.ended && *w != r.kind.says()) {
        l.push((format!("It can't be chosen. {why}"), Some(DIM), false));
    }
    let most = p.lines.len().saturating_sub(l.len() + 4).min(10);
    if most > 0 {
        l.push((String::new(), None, false));
    }
    for (name, pid, used, mem) in r.parts.iter().take(most) {
        let name = fit(name, 24);
        let gap = " ".repeat(24 - length(&name));
        l.push((format!("{name}{gap} {pid:>7} {:>5} cores {:>8}", cores(used.unwrap_or(0.0), used.is_none()), size(*mem as f64)), None, false));
    }
    if most > 0 && r.parts.len() > most {
        l.push((format!("and {} smaller ones", r.parts.len() - most), Some(DIM), false));
    }
    boxed(p, l);
}

fn keys(p: &mut Page) {
    let all = [
        ("j k, arrows", "move, also PageUp, PageDown, g and G"),
        ("space, click", "choose a program, or let it go"),
        ("a", "choose it with all that it started, or let them go"),
        ("x, f", "ask to end chosen programs, or force survivors"),
        ("enter", "what it is"),
        ("s, click", "sort by the next column, or by the one that you click"),
        ("P  M  r", "sort by processor, by memory, turn the order round"),
        ("/", "find by name, session, piece or process id"),
        ("t", "as a tree, or as a table again"),
        ("esc", "let go of what is chosen, then of the search"),
        ("q, F10, ctrl+c", "close. The guard goes on"),
    ];
    let mut l = vec![("The keys".to_string(), None, true)];
    l.extend(all.map(|(k, does)| (format!("{k:<15} {does}"), None, false)));
    l.push(("The rows stay in their place for 10 seconds after a key or a move".into(), Some(DIM), false));
    l.push(("of the mouse, and while something is chosen.".into(), Some(DIM), false));
    boxed(p, l);
}

/// Lines in a box over the table.
fn boxed(p: &mut Page, mut l: Vec<(String, Option<Rgb>, bool)>) {
    l.truncate(p.lines.len() - 2);
    let w = p.w.saturating_sub(4).min(76);
    let (x, y) = ((p.w - w) / 2, (p.lines.len() - l.len() - 2) / 2);
    p.put(x, y, &format!("╭{}╮", "─".repeat(w - 2)), Some(LEAD), false);
    for (i, (text, fg, bold)) in l.iter().enumerate() {
        let y = y + 1 + i;
        p.lines[y][x..x + w].fill(EMPTY);
        p.put(x, y, "│", Some(LEAD), false);
        p.put(x + 2, y, &fit(text, w - 4), *fg, *bold);
        p.put(x + w - 1, y, "│", Some(LEAD), false);
    }
    p.put(x, y + 1 + l.len(), &format!("╰{}╯", "─".repeat(w - 2)), Some(LEAD), false);
}

pub fn frame(app: &App, full: bool) -> Vec<String> {
    let (w, h) = app.size;
    let mut p = Page::new(w, h);
    if w < 60 || h < 8 {
        p.put(0, 0, "phtop needs 60 columns, 8 rows", None, false);
        return p.out(full);
    }
    let (head, room, shown) = (head(h), room(h), app.shown());
    let tall = head == 7;
    if tall {
        p.put(1, 0, "The Mac", None, true);
        let all: usize = app.rows.iter().filter(|r| !r.ended).map(|r| r.n).sum();
        p.right(w - 1, 0, &format!("{}{all} programs in {} rows", if app.still() { "rows held   " } else { "" }, app.rows.len()), Some(DIM));
    }
    gauges(&mut p, app, if tall { 2 } else { 0 }, tall);
    let (says, c) = guard(app);
    let says = if app.ph_silent { format!("ph gives no answer, so the sessions are missing or old. {says}") } else { says };
    p.put(1, if tall { 4 } else { 1 }, &fit(&says, w - 2), Some(c), false);
    for (c, x, n) in columns(w) {
        let on = c == app.col;
        let sign = if !on {
            ""
        } else if app.down {
            "▼"
        } else {
            "▲"
        };
        let (name, fg) = (format!("{}{sign}", title(c)), Some(if on { LEAD } else { DIM }));
        if c.number() {
            p.right(x + n + usize::from(on), head - 1, &name, fg);
        } else {
            p.put(x + usize::from(c == Col::What), head - 1, &name, fg, false);
        }
    }
    for (i, r) in shown.iter().skip(app.top).take(room).enumerate() {
        row(&mut p, app, &app.rows[*r], head + i, app.top + i == app.at);
    }
    if shown.is_empty() && !app.rows.is_empty() {
        p.put(4, head, "nothing has that in its name, session, piece or id", Some(DIM), false);
    }
    let chosen: Vec<&Row> = app.rows.iter().filter(|r| app.chosen.contains(&r.key)).collect();
    if !app.note.is_empty() {
        p.put(1, h - 2, &fit(&app.note, w - 2), Some(AMBER), false);
    } else {
        if app.finding || !app.find.is_empty() {
            let x = p.put(1, h - 2, "find ", Some(LEAD), false);
            let x = p.put(x, h - 2, &app.find, None, false);
            let x = p.put(x, h - 2, if app.finding { "▏" } else { "" }, Some(LEAD), false);
            p.put(x + 2, h - 2, &format!("{} rows", shown.len()), Some(DIM), false);
        }
        if !chosen.is_empty() {
            let (mem, cores): (u64, f64) = (chosen.iter().map(|r| r.mem).sum(), chosen.iter().map(|r| r.cores).sum());
            p.right(w - 1, h - 2, &format!("{} chosen: {}, {cores:.1} cores", chosen.len(), size(mem as f64)), Some(LEAD));
        }
    }
    let mut x = 1;
    let tree = if app.tree { "as a table" } else { "as a tree" };
    let searching = [("enter", "keeps it"), ("esc", "clears it"), ("ctrl+c", "closes phtop")];
    let usual = [
        ("j k", "move"),
        ("space", "choose"),
        ("a", "with all it started"),
        ("enter", "what it is"),
        ("x", "end"),
        ("q", "close"),
        ("?", "keys"),
        ("s", "sort"),
        ("/", "find"),
        ("t", tree),
    ];
    for (key, does) in if app.finding { &searching[..] } else { &usual[..] } {
        if x + length(key) + length(does) + 1 < w {
            x = p.put(x, h - 1, key, Some(LEAD), false);
            x = p.put(x + 1, h - 1, does, Some(DIM), false) + 2;
        }
    }
    if !app.results.is_empty() {
        boxed(&mut p, app.results.iter().map(|l| (l.clone(), None, false)).collect());
    } else if app.help {
        keys(&mut p);
    }
    if let Some(r) = app.open.and_then(|k| app.rows.iter().find(|r| r.key == k)) {
        detail(&mut p, app, r);
    }
    p.out(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_write_to_the_terminal_or_break_a_line() {
        assert_eq!(fit("a\x1b[2Jb\n", 20), "a[2Jb");
        assert_eq!(fit("日本語", 5), "日本…");
        let mut p = Page::new(5, 1);
        p.put(0, 0, "\x1b]日本語", None, false);
        assert_eq!(p.out(true), ["\x1b[m]日本\x1b[m"]);
    }

    #[test]
    fn cores_that_nobody_knows_yet_are_no_0() {
        assert_eq!([cores(0.0, true), cores(0.0, false), cores(0.7, true)], ["?", "0.0", "0.7"]);
    }

    #[test]
    fn every_column_fits_at_every_size() {
        let mut app = App::new();
        let r = |i: i32| Row {
            key: (i, 1),
            ppid: 1,
            name: "a very long name of a program".into(),
            n: 1234,
            session: "日本語".repeat(9),
            piece: "x".repeat(90),
            cores: 10.0,
            unknown: false,
            mem: 1 << 40,
            disk: 1e12,
            age: 86399,
            kind: Kind::Others,
            lock: None,
            agent: false,
            agent_inside: false,
            window: false,
            depth: 0,
            parts: vec![("日本".into(), 1, None, 1); 30],
            ended: false,
        };
        app.update((1..60).map(r).collect());
        for (w, h) in [(20, 3), (59, 8), (60, 8), (60, 15), (83, 19), (84, 20), (95, 24), (96, 24), (111, 24), (112, 24), (140, 40), (300, 90)] {
            app.size = (w, h);
            for open in [None, Some((1, 1))] {
                (app.open, app.help) = (open, open.is_none() && w % 2 == 0);
                assert_eq!(frame(&app, true).len(), h);
            }
            let c = columns(w.max(60));
            assert!(c.iter().all(|c| c.2 >= 6), "{w} {c:?}");
            assert!(c.last().is_some_and(|c| c.1 + c.2 < w.max(60)), "{w} {c:?}");
        }
    }
}
