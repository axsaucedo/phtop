//! The terminal owns the question from the status report until its guard drops.
use crate::{ENDS, RESIZED, json::Json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
const CANCEL: &str = "Question closed.";
pub const OUTSIDE: &str = "phtop ends no program outside its own foreground pane in ph.";
const NO_BLOCK: &str = "ph did not confirm keyboard permission within a second.";

fn output(s: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(s.as_bytes()).and_then(|()| out.flush()).map_err(|_| "The terminal stopped answering.")
}

/// While a question is open the terminal says nothing of the mouse: a move over the pane would close it.
/// 1007 makes arrows of the wheel where a program doesn't hear the mouse, and is on by default.
const NO_MOUSE: &str = "\x1b[?1006l\x1b[?1003l\x1b[?1007l";
const MOUSE: &str = "\x1b[?1003h\x1b[?1006h\x1b[?1007h";

pub struct Report(fn(&str) -> Result<()>);
impl Drop for Report {
    fn drop(&mut self) {
        let _ = (self.0)(&format!("\x1b]7501;state=clear\x1b\\{MOUSE}"));
    }
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let bits = u32::from_be_bytes([0, part[0], *part.get(1).unwrap_or(&0), *part.get(2).unwrap_or(&0)]);
        for i in 0..4 {
            out.push(if i <= part.len() { ABC[((bits >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn foreground(me: i32, session: i32, input: i32, output: i32) -> bool {
    me == session && me == input && me == output
}

pub fn pane() -> Result<String> {
    let me = std::process::id() as i32;
    // ph starts the pane program as the session leader on its own controlling tty.
    if !unsafe { foreground(me, libc::getsid(0), libc::tcgetpgrp(0), libc::tcgetpgrp(1)) } {
        return Err(OUTSIDE);
    }
    ph()?;
    std::env::var("PH_PANE").ok().filter(|s| !s.is_empty()).ok_or(OUTSIDE)
}

/// The ph that started phtop, and no other that the environment names.
fn ph() -> Result<PathBuf> {
    // SAFETY: it takes nothing and can't fail.
    ph_binary(crate::mac::path(unsafe { libc::getppid() }).into(), std::env::var_os("PH_BIN").filter(|b| !b.is_empty()))
}

fn ph_binary(parent: PathBuf, bin: Option<std::ffi::OsString>) -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    if !matches!(parent.file_name().and_then(|s| s.to_str()), Some("ph" | "ph-dev")) {
        return Err(OUTSIDE);
    }
    let bin = bin.map_or_else(|| parent.clone(), PathBuf::from);
    let stat = |p| std::fs::metadata(p).map(|m| (m.dev(), m.ino())).map_err(|_| OUTSIDE);
    if !bin.is_absolute() || stat(&bin)? != stat(&parent)? {
        return Err(OUTSIDE);
    }
    Ok(bin)
}

// Drain the pipe concurrently: a large listing must not fill it while the child waits to exit.
pub fn listing(until: Instant) -> Result<Json> {
    let bin = ph()?;
    let mut child = Command::new(bin).args(["ls", "--json"]).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|_| NO_BLOCK)?;
    let mut pipe = child.stdout.take().ok_or(NO_BLOCK)?;
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = send.send(pipe.read_to_string(&mut s).ok().and_then(|_| Json::read(&s)));
    });
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return recv.recv_timeout(until.saturating_duration_since(Instant::now())).ok().flatten().ok_or(NO_BLOCK),
            Ok(Some(_)) => return Err(NO_BLOCK),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(NO_BLOCK)
}

pub fn blocked(all: &Json, pane: &str, msg: &str) -> bool {
    let mut own = all.list().iter().filter(|p| p.get("pane").str() == pane);
    own.next().is_some_and(|p| {
        p.get("program").str() == "phtop"
            && p.get("session").str().is_empty()
            && p.get("state").str() == "blocked"
            && p.get("kind").str() == "permission"
            && p.get("message").str() == msg
    }) && own.next().is_none()
}

fn input(until: Instant, buf: &mut [u8]) -> Result<usize> {
    loop {
        if ENDS.load(Relaxed) || RESIZED.load(Relaxed) {
            return Err(CANCEL);
        }
        let left = until.saturating_duration_since(Instant::now());
        let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut fd, 1, left.as_millis().min(100) as i32 + i32::from(!left.is_zero())) };
        if ready == 0 {
            if left.is_zero() {
                return Ok(0);
            }
            continue;
        }
        if ready < 0 || fd.revents != libc::POLLIN {
            return Err(CANCEL);
        }
        let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
        return (n > 0).then_some(n as usize).ok_or(CANCEL);
    }
}

fn quiet(now: impl Fn() -> Instant, mut drain: impl FnMut(Instant) -> Result<usize>) -> Result<()> {
    let limit = now() + Duration::from_secs(2);
    loop {
        let quiet = now() + Duration::from_millis(300);
        if quiet > limit {
            return Err("Input did not settle within two seconds.");
        }
        if drain(quiet)? == 0 {
            return Ok(());
        }
    }
}

fn digits(mut source: impl Read) -> Result<String> {
    loop {
        let mut pair = [0; 2];
        source.read_exact(&mut pair).map_err(|_| "No random answer was available.")?;
        let n = u16::from_be_bytes(pair);
        if n < 60_000 {
            return Ok(format!("{:04}", n % 10_000));
        }
    }
}

fn answer(code: &str, mut next: impl FnMut() -> Result<u8>) -> Result<()> {
    for digit in code.bytes() {
        if next()? != digit {
            return Err(CANCEL);
        }
    }
    Ok(())
}

/// All from the report to the last digit, in the only order that is safe: no digit is made before ph has shown the report and no key comes any more.
fn steps(
    say: fn(&str) -> Result<()>,
    msg: &str,
    limit: Duration,
    mut seen: impl FnMut(Instant) -> Result<bool>,
    settle: impl FnOnce() -> Result<()>,
    make: impl FnOnce() -> Result<String>,
    read: impl FnOnce(&str) -> Result<()>,
) -> Result<Report> {
    let clear = Report(say);
    say(&format!("\x1b]7501;state=blocked:kind=permission:msg={}\x1b\\{NO_MOUSE}", base64(msg.as_bytes())))?;
    let until = Instant::now() + limit;
    loop {
        let ok = seen(until)?;
        if Instant::now() >= until {
            return Err(NO_BLOCK);
        }
        if ok {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    settle()?;
    read(&make()?)?;
    if seen(Instant::now() + limit)? { Ok(clear) } else { Err(CANCEL) }
}

pub fn confirm(pane_name: &str, msg: &str, screen: impl FnOnce(&str) -> String) -> Result<Report> {
    let report = steps(
        output,
        msg,
        Duration::from_secs(1),
        |until| Ok(pane()? == pane_name && blocked(&listing(until)?, pane_name, msg)),
        || quiet(Instant::now, |until| input(until, &mut [0; 1024])),
        || digits(std::fs::File::open("/dev/urandom").map_err(|_| "No random answer was available.")?),
        |code| {
            output(&screen(code))?;
            answer(code, || {
                let mut b = [0];
                if input(Instant::now() + Duration::from_secs(3600), &mut b)? == 1 { Ok(b[0]) } else { Err(CANCEL) }
            })
        },
    )?;
    if RESIZED.load(Relaxed) || ENDS.load(Relaxed) { Err(CANCEL) } else { Ok(report) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_this_permission_for_this_pane_counts() {
        let row = r#"{"pane":"box","program":"phtop","session":"","state":"blocked","kind":"permission","message":"End 2?"}"#;
        let sees = |rows| blocked(&Json::read(&format!("[{rows}]")).unwrap(), "box", "End 2?");
        assert!(sees(row.to_string()));
        for (a, b) in [
            ("box", "other"),
            ("phtop", "agent"),
            ("blocked", "working"),
            ("permission", "needs"),
            ("End 2?", "old"),
            (r#""session":"""#, r#""session":"active""#),
        ] {
            assert!(!sees(row.replace(a, b)));
        }
        assert!(!sees(format!("{row},{row}")));
        assert_eq!(base64(b"End?"), "RW5kPw==");
    }

    #[test]
    fn input_must_stay_quiet_and_has_a_deadline() {
        let start = Instant::now();
        let elapsed = Cell::new(0u64);
        let mut ends = Vec::new();
        let now = || start + Duration::from_millis(elapsed.get());
        quiet(now, |end| {
            ends.push(end.duration_since(start).as_millis());
            elapsed.set(elapsed.get() + 100);
            Ok(usize::from(ends.len() < 3))
        })
        .unwrap();
        assert_eq!(ends, [300, 400, 500]);
        elapsed.set(0);
        assert!(
            quiet(now, |end| {
                assert!(end <= start + Duration::from_secs(2));
                elapsed.set(elapsed.get() + 100);
                Ok(1)
            })
            .is_err()
        );
        assert_eq!(elapsed.get(), 1800);
    }

    #[test]
    fn random_answers_have_four_digits_and_no_modulo_bias() {
        assert_eq!(digits(&[0, 0][..]), Ok("0000".into()));
        assert_eq!(digits(&[0xea, 0x60, 0xea, 0x5f][..]), Ok("9999".into()));
        assert!(digits(&[0xff, 0xff][..]).is_err());
    }

    #[test]
    fn the_first_wrong_byte_closes_the_question() {
        for keys in [&b"0273"[..], b"0274", b"y0273", b"0123456789", b"\x1b[200~0273\x1b[201~", b"\x1b[<0;1;1M", b"0\x03", b""] {
            let mut bytes = keys.iter().copied();
            assert_eq!(answer("0273", || bytes.next().ok_or(CANCEL)).is_ok(), keys == b"0273");
            if keys.len() > 4 && keys[0] != b'0' {
                assert_eq!(bytes.len(), keys.len() - 1);
            }
        }
    }

    #[test]
    fn clearing_the_report_also_runs_on_error_and_unwind() {
        use std::sync::atomic::AtomicUsize;
        static CLEARS: AtomicUsize = AtomicUsize::new(0);
        let guard = || {
            Report(|s| {
                assert_eq!(s, "\x1b]7501;state=clear\x1b\\\x1b[?1003h\x1b[?1006h\x1b[?1007h");
                CLEARS.fetch_add(1, Relaxed);
                Ok(())
            })
        };
        let fail = || -> Result<()> {
            let _clear = guard();
            Err(CANCEL)
        };
        assert!(fail().is_err());
        let _ = std::panic::catch_unwind(|| {
            let _clear = guard();
            panic!("fixture");
        });
        assert_eq!(CLEARS.load(Relaxed), 2);
    }

    #[test]
    fn only_the_file_that_the_parent_runs_is_asked_for_the_state() {
        let dir = std::env::temp_dir().join(format!("phtop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["ph", "zsh", "fake"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        std::os::unix::fs::symlink(dir.join("ph"), dir.join("link")).unwrap();
        let asks = |parent: &str, bin: Option<&str>| ph_binary(dir.join(parent), bin.map(|b| dir.join(b).into())).is_ok();
        let all = [asks("ph", None), asks("ph", Some("link")), asks("ph", Some("fake")), asks("ph", Some("none")), asks("zsh", None)];
        let bare = ph_binary(dir.join("ph"), Some("ph".into())).is_ok();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((all, bare), ([true, true, false, false, false], false));
    }

    #[test]
    fn only_the_session_leader_in_front_of_both_terminal_fds_can_ask() {
        assert!(foreground(3, 3, 3, 3));
        for (session, input, output) in [(2, 3, 3), (3, 2, 3), (3, 3, 2), (3, -1, -1)] {
            assert!(!foreground(3, session, input, output));
        }
    }

    /// What each step did, with the report written as its state. `fails` is the step that says no, and `shown` how often ph shows the report.
    fn run(fails: &str, shown: usize) -> (bool, Vec<String>) {
        thread_local!(static DID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) });
        fn did(s: &str) {
            DID.with_borrow_mut(|d| d.push(s.into()));
        }
        fn say(s: &str) -> Result<()> {
            let clear = s.contains("state=clear");
            assert!(
                s.ends_with(if clear { "\x1b[?1003h\x1b[?1006h\x1b[?1007h" } else { "\x1b[?1006l\x1b[?1003l\x1b[?1007l" }),
                "the mouse is off exactly as long as the report stands"
            );
            did(if clear { "clear" } else { "blocked" });
            Ok(())
        }
        let step = |s: &str| {
            did(s);
            if s == fails { Err(CANCEL) } else { Ok(()) }
        };
        let mut looks = 0;
        let seen = |_| {
            looks += 1;
            step("look").map(|()| looks <= shown)
        };
        let ok = steps(say, "End 2?", Duration::from_millis(50), seen, || step("quiet"), || step("digits").map(|()| "0273".into()), &step).map(drop).is_ok();
        let mut all = DID.take();
        all.dedup();
        (ok, all)
    }

    #[test]
    fn the_digits_are_made_only_after_ph_has_shown_the_report_and_the_keys_are_quiet() {
        assert_eq!(run("", 9), (true, ["blocked", "look", "quiet", "digits", "0273", "look", "clear"].map(String::from).to_vec()));
        // The report was gone when the digits had been typed.
        assert_eq!(run("", 1), (false, ["blocked", "look", "quiet", "digits", "0273", "look", "clear"].map(String::from).to_vec()));
        // Never shown within the time.
        assert_eq!(run("", 0), (false, ["blocked", "look", "clear"].map(String::from).to_vec()));
        for (i, fails) in ["look", "quiet", "digits", "0273"].iter().enumerate() {
            let (ok, all) = run(fails, 9);
            assert!(!ok);
            assert_eq!(all, [&["blocked", "look", "quiet", "digits", "0273"][..i + 2], &["clear"]].concat());
        }
    }
}
