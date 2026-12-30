//! The terminal owns the question from the status report until its guard drops.
use crate::{ENDS, RESIZED, json::Json};
use std::io::{Read, Write};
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

pub struct Report(fn(&str) -> Result<()>);
impl Drop for Report {
    fn drop(&mut self) {
        let _ = (self.0)("\x1b]7501;state=clear\x1b\\");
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

pub fn pane() -> Result<String> {
    let me = std::process::id() as i32;
    // ph starts the pane program as the session leader on its own controlling tty.
    if unsafe { libc::getsid(0) != me || libc::tcgetpgrp(0) != me || libc::tcgetpgrp(1) != me } {
        return Err(OUTSIDE);
    }
    std::env::var("PH_PANE").ok().filter(|s| !s.is_empty()).ok_or(OUTSIDE)
}

// Drain the pipe concurrently: a large listing must not fill it while the child waits to exit.
pub fn listing(until: Instant) -> Result<Json> {
    let bin = std::env::var_os("PH_BIN").filter(|s| !s.is_empty()).ok_or(OUTSIDE)?;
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
        if left.is_zero() {
            return Ok(0);
        }
        let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut fd, 1, left.as_millis().min(100) as i32 + 1) };
        if ready == 0 {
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

pub fn confirm(pane_name: &str, msg: &str, screen: impl FnOnce(&str) -> String) -> Result<Report> {
    let clear = Report(output);
    output(&format!("\x1b]7501;state=blocked:kind=permission:msg={}\x1b\\", base64(msg.as_bytes())))?;
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        let ok = blocked(&listing(until)?, pane_name, msg);
        if Instant::now() >= until {
            return Err(NO_BLOCK);
        }
        if ok {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    quiet(Instant::now, |until| input(until, &mut [0; 1024]))?;
    let code = digits(std::fs::File::open("/dev/urandom").map_err(|_| "No random answer was available.")?)?;
    output(&screen(&code))?;
    answer(&code, || {
        let mut b = [0];
        if input(Instant::now() + Duration::from_secs(3600), &mut b)? == 1 { Ok(b[0]) } else { Err(CANCEL) }
    })?;
    if pane()? != pane_name || RESIZED.load(Relaxed) || ENDS.load(Relaxed) || !blocked(&listing(Instant::now() + Duration::from_secs(1))?, pane_name, msg) {
        return Err(CANCEL);
    }
    Ok(clear)
}
