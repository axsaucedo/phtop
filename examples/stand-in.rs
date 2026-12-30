//! For phtop/screen-check.py: a program under whatever name it is copied to. It ends by itself after 2 minutes.
//! NAME busy        keeps 1 core busy
//! NAME A B/C/busy  starts A, and B that starts a busy C, all from its own folder, and rests
use std::time::{Duration, Instant};

fn main() {
    let (args, end) = (std::env::args().skip(1).collect::<Vec<_>>(), Instant::now() + Duration::from_secs(120));
    let folder = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    if args == ["stay"] {
        unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
        std::thread::sleep(end - Instant::now());
        return;
    }
    if args == ["busy"] {
        while Instant::now() < end {
            std::hint::spin_loop();
        }
        return;
    }
    let start = |a: &String| {
        let (name, rest) = a.split_once('/').unwrap_or((a, ""));
        std::process::Command::new(folder.join(name)).args((!rest.is_empty()).then_some(rest)).spawn().unwrap()
    };
    let _children: Vec<_> = args.iter().map(start).collect();
    std::thread::sleep(end - Instant::now());
}
