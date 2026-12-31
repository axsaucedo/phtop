//! For phtop/screen-check.py: a program under whatever name it is copied to. It ends by itself after 4 minutes.
//! NAME busy        keeps 1 core busy
//! NAME later/A     starts A once there is a file named go in its folder
//! NAME many/N      starts N programs called tab from its folder, and rests
//! NAME A B/C/busy  starts A, and B that starts a busy C, all from its own folder, and rests
use std::time::{Duration, Instant};

fn main() {
    let (mut args, end) = (std::env::args().skip(1).collect::<Vec<_>>(), Instant::now() + Duration::from_secs(240));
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
    if let [only] = args.as_slice()
        && let Some(n) = only.strip_prefix("many/")
    {
        args = vec!["tab".into(); n.parse().unwrap()];
    }
    if let [only] = args.as_mut_slice()
        && let Some(name) = only.strip_prefix("later/")
    {
        *only = name.into();
        while !folder.join("go").exists() {
            if Instant::now() > end {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let start = |a: &String| {
        let (name, rest) = a.split_once('/').unwrap_or((a, ""));
        std::process::Command::new(folder.join(name)).args((!rest.is_empty()).then_some(rest)).spawn().unwrap()
    };
    let _children: Vec<_> = args.iter().map(start).collect();
    std::thread::sleep(end - Instant::now());
}
