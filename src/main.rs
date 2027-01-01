//! phtop: the programs of the Mac as a table, with the session of ph and the piece of work that each belongs to.
mod app;
mod draw;
mod ending;
mod json;
mod mac;
mod question;
mod who;

use app::{App, Press};
use std::collections::{HashMap, HashSet};
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(2);
/// ps, ph ls and the files of the sessions and the guard cost more than a look.
const SLOW: Duration = Duration::from_secs(10);
const HELP: &str = "phtop [--below NUMBER]
The programs of this Mac by the session of ph that started them. A new look every 2 seconds.
--below NUMBER shows only what the program with that number started.
Its keys are behind ?, and q closes it. In its own ph pane, x asks to end chosen programs and f asks to force survivors.";
const ON: &str = "\x1b[?1049h\x1b[?25l\x1b[?1003h\x1b[?1006h\x1b[?2004h\x1b[2J";
const OFF: &str = "\x1b[?2004l\x1b[?1006l\x1b[?1003l\x1b[?25h\x1b[?1049l";

static ENDS: AtomicBool = AtomicBool::new(false);
static RESIZED: AtomicBool = AtomicBool::new(true);

extern "C" fn signal(n: libc::c_int) {
    if n == libc::SIGWINCH { RESIZED.store(true, Relaxed) } else { ENDS.store(true, Relaxed) }
}

struct Terminal(libc::termios);

impl Terminal {
    fn take() -> Option<Terminal> {
        // SAFETY: plain structs, on the terminal that was asked for just before. The handler only sets a flag.
        unsafe {
            let mut old: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut old) != 0 {
                return None;
            }
            let mut raw = old;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(0, libc::TCSANOW, &raw) != 0 {
                return None;
            }
            for n in [libc::SIGWINCH, libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
                libc::signal(n, signal as *const () as libc::sighandler_t);
            }
            print!("{ON}");
            Some(Terminal(old))
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = write!(std::io::stdout(), "{OFF}").and_then(|()| std::io::stdout().flush());
        // SAFETY: the settings that were there before.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.0) };
    }
}

fn size() -> (usize, usize) {
    // SAFETY: a plain struct, filled by the terminal.
    unsafe {
        let mut w: libc::winsize = std::mem::zeroed();
        libc::ioctl(1, libc::TIOCGWINSZ, &mut w);
        if w.ws_col == 0 { (80, 24) } else { (w.ws_col as usize, w.ws_row as usize) }
    }
}

/// Whether a key came before the time was over. A signal ends the wait too.
fn wait(d: Duration) -> bool {
    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: one struct, as is said.
    unsafe { libc::poll(&mut p, 1, d.as_millis() as i32 + 1) > 0 }
}

/// Takes the first key or click from what was typed, and says how long it is. None: it isn't whole yet.
fn key(b: &[u8]) -> Option<(Option<Press>, usize)> {
    let one = |p| Some((Some(p), 1));
    match *b.first()? {
        3 => one(Press::Quit),
        b'\r' | b'\n' => one(Press::Enter),
        8 | 127 => one(Press::Back),
        27 => {
            let kind = *b.get(1)?;
            if kind != b'[' && kind != b'O' {
                return one(Press::Escape);
            }
            let end = 2 + b[2..].iter().position(|c| (0x40..=0x7e).contains(c))?;
            let word = std::str::from_utf8(&b[2..end]).unwrap_or_default();
            let press = match (b[end], word) {
                (b'A', _) => Some(Press::Up),
                (b'B', _) => Some(Press::Down),
                (b'H', _) | (b'~', "1" | "7") => Some(Press::Home),
                (b'F', _) | (b'~', "4" | "8") => Some(Press::End),
                (b'P', _) | (b'~', "11") => Some(Press::Char('?')), // F1
                (b'~', "21") => Some(Press::Quit),                  // F10
                (b'~', "5") => Some(Press::PageUp),
                (b'~', "6") => Some(Press::PageDown),
                (b'M', w) if w.starts_with('<') => {
                    let n: Vec<usize> = w[1..].split(';').filter_map(|n| n.parse().ok()).collect();
                    match n[..] {
                        [0, x, y] => Some(Press::Click(x.saturating_sub(1), y.saturating_sub(1))),
                        [64, ..] => Some(Press::Wheel(true)),
                        [65, ..] => Some(Press::Wheel(false)),
                        [b, ..] if b & 32 != 0 => Some(Press::Over),
                        _ => None,
                    }
                }
                _ => None,
            };
            Some((press, end + 1))
        }
        c if c < 32 => Some((None, 1)),
        c => {
            let n = match c {
                0xf0.. => 4,
                0xe0.. => 3,
                0xc0.. => 2,
                _ => 1,
            };
            let s = b.get(..n)?;
            Some((std::str::from_utf8(s).ok().and_then(|s| s.chars().next()).map(Press::Char), n))
        }
    }
}

/// The numbers of all that `top` started.
fn below(all: &[mac::Proc], top: i32) -> HashSet<i32> {
    let up: HashMap<i32, i32> = all.iter().map(|p| (p.pid, p.ppid)).collect();
    let line = |p| std::iter::successors(Some(p), |q| up.get(q).copied().filter(|q| *q > 0)).take(50);
    up.keys().copied().filter(|p| *p != top && line(*p).any(|q| q == top)).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let only = match args[..] {
        [] => None,
        ["--below", n] if n.parse::<i32>().is_ok() => n.parse().ok(),
        ["--help" | "-h"] => return println!("{HELP}"),
        _ => {
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    };
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        eprintln!("phtop needs a terminal");
        std::process::exit(1);
    }
    let (tell, hear) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = who::Slow::default();
        for n in 0usize.. {
            s.ask();
            if tell.send(s.clone()).is_err() {
                return;
            }
            if n.is_multiple_of(3) {
                s.weigh();
                if tell.send(s.clone()).is_err() {
                    return;
                }
            }
            std::thread::sleep(if n == 0 { EVERY } else { SLOW }); // the cores of others need a second ps
        }
    });
    let Some(terminal) = Terminal::take() else { return };
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        print!("{OFF}");
        hook(p);
    }));
    run(&hear, only);
    drop(terminal);
}

fn run(hear: &Receiver<who::Slow>, only: Option<i32>) {
    let full = std::env::var("COLORTERM").is_ok_and(|c| c.contains("truecolor") || c.contains("24bit"));
    let (mut app, mut looks, mut memory) = (App::new(), mac::Looks::default(), who::Memory::default());
    let (mut before, mut typed) = (Vec::<String>::new(), Vec::new());
    let (began, mut next, mut early) = (Instant::now(), Instant::now(), 2);
    let mut ending = ending::Ending::default();
    app.size = size();
    app.note = "The first look takes a moment.".into();
    print!("{}", draw::frame(&app, full).join("\r\n"));
    let _ = std::io::stdout().flush();
    app.note.clear();
    // The first table waits a moment for the sessions, so that it needn't change at once.
    let mut slow = hear.recv_timeout(Duration::from_millis(1500)).unwrap_or_default();
    while !app.quit && !ENDS.load(Relaxed) {
        if RESIZED.swap(false, Relaxed) {
            app.size = size();
            app.keep_in();
            before.clear();
        }
        if Instant::now() >= next || app.tree_asked {
            if let Some(s) = hear.try_iter().last() {
                slow = s;
            }
            let mut all = looks.look(&slow.said, slow.at);
            let mut visible = None;
            if let Some(top) = only {
                let (under, me) = (below(&all, top), std::process::id() as i32);
                let own = below(&all, me);
                let keep = |pid: i32| under.contains(&pid) && pid != me && !own.contains(&pid);
                if app.tree {
                    visible = Some(all.iter().filter(|p| keep(p.pid)).map(mac::Proc::key).collect::<HashSet<_>>());
                } else {
                    all.retain(|p| keep(p.pid));
                }
            }
            let mut rows = who::rows(&all, &slow, &mut memory, app.tree, &mac::folder);
            if let Some(keys) = visible {
                rows.retain(|r| keys.contains(&r.key));
            }
            (app.machine, app.guard) = (mac::machine(&app.machine), who::guard());
            app.ph_silent = slow.ph_at.map_or(began.elapsed() > SLOW, |t| t.elapsed() > who::FRESH);
            app.states = slow.panes.iter().map(|(name, p)| (name.clone(), p.state.clone())).collect();
            app.update(rows);
            next = Instant::now() + if early > 0 { EVERY / 4 } else { EVERY }; // the first look knows no cores yet
            early -= i32::from(early > 0);
        }
        ending.finish(&mut app);
        if let Some(due) = ending.due() {
            next = next.min(due);
        }
        let lines = draw::frame(&app, full);
        let mut out = String::new();
        for (i, l) in lines.iter().enumerate().filter(|(i, l)| before.get(*i) != Some(*l)) {
            out += &format!("\x1b[{};1H{l}", i + 1);
        }
        if !out.is_empty() {
            let clear = if before.is_empty() { "\x1b[2J" } else { "" };
            let mut o = std::io::stdout();
            if write!(o, "\x1b[?2026h{clear}{out}\x1b[?2026l").and_then(|()| o.flush()).is_err() {
                return;
            }
        }
        before = lines;
        let mut draws = false;
        while !draws && Instant::now() < next && !ENDS.load(Relaxed) && !RESIZED.load(Relaxed) {
            if !wait(next.saturating_duration_since(Instant::now())) {
                continue;
            }
            let mut b = [0u8; 1024];
            // SAFETY: the buffer is as long as is said. Not through stdin(), whose own buffer poll doesn't see.
            match unsafe { libc::read(0, b.as_mut_ptr().cast(), b.len()) } {
                0 => return, // the terminal is gone
                n if n > 0 => typed.extend(&b[..n as usize]),
                _ if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => continue,
                _ => return,
            }
            // An Escape by itself looks like the beginning of an arrow, until nothing follows.
            if typed == [27] && !wait(Duration::from_millis(30)) {
                typed.clear();
                app.press(Press::Escape);
                draws = true;
            }
            while let Some((p, n)) = key(&typed) {
                typed.drain(..n);
                if let Some(p) = p {
                    app.press(p);
                    if let Some(force) = app.ending.take() {
                        typed.clear();
                        app.note = ending.ask(&app, force, &slow, &memory).unwrap_or_else(|e| e).into();
                        // The rest of a click, a paste or an arrow that closed the question isn't a key for the table.
                        // SAFETY: it only throws away what waits at the terminal.
                        unsafe { libc::tcflush(0, libc::TCIFLUSH) };
                        before.clear();
                        draws = true;
                        break;
                    }
                    draws |= p != Press::Over; // a move of the mouse only says that somebody is there
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_clicks_are_read_also_when_they_come_in_halves() {
        assert_eq!(key(b"\x1b[Aj"), Some((Some(Press::Up), 3)));
        assert_eq!(key(b"\x03"), Some((Some(Press::Quit), 1)));
        assert_eq!(key(b"\x1b[21~"), Some((Some(Press::Quit), 5)));
        assert_eq!(key(b"\x1bOP"), Some((Some(Press::Char('?')), 3)));
        assert_eq!(key(b"\x1bOB"), Some((Some(Press::Down), 3)));
        assert_eq!(key(b"\x1b[<0;12;5M"), Some((Some(Press::Click(11, 4)), 10)));
        assert_eq!(key(b"\x1b[<0;12;5m"), Some((None, 10)));
        assert_eq!(key(b"\x1b[<35;12;5M"), Some((Some(Press::Over), 11)));
        assert_eq!(key(b"\x1b[<65;1;1M"), Some((Some(Press::Wheel(false)), 10)));
        assert_eq!(key("ä".as_bytes()), Some((Some(Press::Char('ä')), 2)));
        for half in [&b"\x1b"[..], b"\x1b[", b"\x1b[<0;1", &"ä".as_bytes()[..1]] {
            assert_eq!(key(half), None);
        }
    }
}
