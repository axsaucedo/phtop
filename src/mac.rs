//! What macOS says of its programs, without root: their size, processor time and disk. No command line and no environment is read here.
use libc::{c_int, c_void};
use std::collections::HashMap;
use std::ffi::CStr;
use std::mem::{size_of, zeroed};
use std::time::Instant;

/// A process id and when it began: a number that was given to a new program is another key.
pub type Key = (i32, u64);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Home {
    #[default]
    Other,
    /// In a folder that belongs to macOS.
    System,
    Floor,
    /// macOS gives no path, as when the file was replaced while it runs.
    Unknown,
}

#[derive(Clone, Default, Debug)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    /// Microseconds since 1970, 0 for a program of somebody else: macOS doesn't say it there.
    pub start: u64,
    pub mine: bool,
    /// By macOS, never what the program calls itself: that can be a command line. Of a program of others it has 15 letters.
    pub name: String,
    pub home: Home,
    /// Seconds of the processor, with the children that it has waited for.
    pub cpu: f64,
    pub cores: f64,
    /// Nobody knows its cores yet: that takes 2 looks, and for a program of somebody else 2 times ps.
    pub unknown: bool,
    /// What it holds, also compressed.
    pub mem: u64,
    /// Bytes a second, read and written.
    pub disk: f64,
    /// Seconds.
    pub age: u64,
}

impl Proc {
    pub fn key(&self) -> Key {
        (self.pid, self.start)
    }
}

/// A line of ps, which may look at the programs of others too.
#[derive(Clone, Default)]
pub struct Said {
    pub age: u64,
    pub cpu: f64,
    /// By ps only the part that isn't compressed, until top has said it.
    pub mem: u64,
}

#[derive(Default)]
struct Before {
    cpu: f64,
    disk: u64,
    ppid: i32,
}

/// Which file a program runs, by the mark that its maker's tools put into it. Zeros for a program of somebody else.
type Exe = [u8; 16];

#[derive(Default)]
pub struct Looks {
    before: HashMap<Key, Before>,
    at: Option<Instant>,
    homes: HashMap<Key, (Exe, Home)>,
    others: HashMap<i32, (f64, Option<f64>)>, // processor time and cores, from one ps to the next
    said_at: Option<Instant>,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Fills a struct of macOS. None if it has ended or belongs to somebody else.
fn info<T>(pid: i32, what: c_int) -> Option<T> {
    // SAFETY: T is one of libc's plain structs, for which all zeros is a value, and macOS writes at most the size that it is told.
    unsafe {
        let mut t: T = zeroed();
        let n = libc::proc_pidinfo(pid, what, 0, (&raw mut t).cast(), size_of::<T>() as c_int);
        (n as usize == size_of::<T>()).then_some(t)
    }
}

/// When it began, in microseconds since 1970. None if it isn't there or belongs to somebody else.
pub fn began(pid: i32) -> Option<u64> {
    info::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO).map(|b| b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec)
}

/// None means macOS could not establish whether the same program is still alive.
pub fn alive((pid, start): Key) -> Option<bool> {
    if let Some(b) = info::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) {
        return Some(b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec == start && b.pbi_status != libc::SZOMB);
    }
    (std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)).then_some(false)
}

fn usage(pid: i32) -> Option<libc::rusage_info_v4> {
    // SAFETY: as above. The flavour is the one of this struct.
    unsafe {
        let mut u: libc::rusage_info_v4 = zeroed();
        (libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut u).cast()) == 0).then_some(u)
    }
}

fn text(c: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = c.iter().take_while(|b| **b != 0).map(|b| *b as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn path(pid: i32) -> String {
    let mut b = [0u8; 4096];
    // SAFETY: the buffer is as long as is said.
    let n = unsafe { libc::proc_pidpath(pid, b.as_mut_ptr().cast(), b.len() as u32) };
    String::from_utf8_lossy(&b[..n.max(0) as usize]).into_owned()
}

fn home(path: &str) -> Home {
    let apps = path.contains("/System/Applications/");
    if path.is_empty() {
        Home::Unknown
    } else if path.contains("/shipped/floor/") {
        Home::Floor
    } else if !apps && ["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/", "/Library/Apple/"].iter().any(|p| path.starts_with(p)) {
        Home::System
    } else {
        Home::Other
    }
}

/// A program can become another one and keep its number and its start, as the Floor does, which begins as a script. Then its path is
/// asked again, and also as long as there was none.
fn home_of(known: Option<&(Exe, Home)>, exe: Exe, path: impl Fn() -> String) -> Home {
    known.filter(|k| k.0 == exe && k.1 != Home::Unknown).map_or_else(|| home(&path()), |k| k.1)
}

/// The folder that it works in. It is only compared, never kept.
pub fn folder(pid: i32) -> String {
    let v: Option<libc::proc_vnodepathinfo> = info(pid, libc::PROC_PIDVNODEPATHINFO);
    v.map_or(String::new(), |v| text(v.pvi_cdir.vip_path.as_flattened()))
}

fn pids() -> Vec<i32> {
    let mut all = vec![0i32; 16384];
    // SAFETY: the buffer is as long as is said.
    let n = unsafe { libc::proc_listallpids(all.as_mut_ptr().cast::<c_void>(), (all.len() * 4) as c_int) };
    all.truncate(n.max(0) as usize);
    all
}

/// Seconds in one tick of the clock that proc_pid_rusage counts in.
fn tick() -> f64 {
    // SAFETY: plain struct, filled by macOS.
    #[allow(deprecated)]
    unsafe {
        let mut t: libc::mach_timebase_info = zeroed();
        libc::mach_timebase_info(&mut t);
        t.numer as f64 / t.denom.max(1) as f64 / 1e9
    }
}

impl Looks {
    /// Every program now. `said`: the last ps, and when that was.
    pub fn look(&mut self, said: &HashMap<i32, Said>, said_at: Option<Instant>) -> Vec<Proc> {
        let (t, tick, clock) = (Instant::now(), tick(), now());
        let passed = self.at.map_or(0.0, |a| (t - a).as_secs_f64());
        if said_at != self.said_at {
            let dt = said_at.zip(self.said_at).map_or(0.0, |(new, old)| (new - old).as_secs_f64());
            self.others = said
                .iter()
                .map(|(pid, s)| {
                    let old = self.others.get(pid).filter(|o| dt > 0.0 && o.0 <= s.cpu && s.age as f64 >= dt);
                    (*pid, (s.cpu, old.map(|o| (s.cpu - o.0) / dt)))
                })
                .collect();
            self.said_at = said_at;
        }
        let (mut all, mut before, mut homes) = (Vec::new(), HashMap::new(), HashMap::new());
        for pid in pids() {
            let word = said.get(&pid);
            let (mut p, mut exe) = (Proc { pid, ..Default::default() }, Exe::default());
            if let Some(b) = info::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) {
                let Some(u) = usage(pid) else { continue }; // it has ended, and nobody has waited for it yet
                (p.mine, exe, p.unknown) = (true, u.ri_uuid, passed <= 0.0);
                (p.ppid, p.pgid, p.start) = (b.pbi_ppid as i32, b.pbi_pgid as i32, b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec);
                p.age = clock.saturating_sub(b.pbi_start_tvsec);
                p.cpu = (u.ri_user_time + u.ri_system_time + u.ri_child_user_time + u.ri_child_system_time) as f64 * tick;
                p.mem = u.ri_phys_footprint;
                // Claude Code's program is called claude.exe, on a Mac too.
                let name = [text(&b.pbi_name), text(&b.pbi_comm)].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| "unknown".into());
                p.name = name.trim_end_matches(".exe").into();
                let disk = u.ri_diskio_bytesread + u.ri_diskio_byteswritten;
                if let Some(old) = self.before.get(&p.key()).filter(|_| passed > 0.0) {
                    p.cores = (p.cpu - old.cpu) / passed;
                    p.disk = disk.saturating_sub(old.disk) as f64 / passed;
                } else if passed > 0.0 {
                    (p.cores, p.disk) = (p.cpu / passed, disk as f64 / passed);
                }
                before.insert(p.key(), Before { cpu: p.cpu, disk, ppid: p.ppid });
            } else if let Some(b) = info::<libc::proc_bsdshortinfo>(pid, libc::PROC_PIDT_SHORTBSDINFO) {
                (p.ppid, p.pgid) = (b.pbsi_ppid as i32, b.pbsi_pgid as i32);
                p.name = text(&b.pbsi_comm);
                p.unknown = true;
                if let Some(w) = word {
                    (p.age, p.mem) = (w.age + said_at.map_or(0, |a| a.elapsed().as_secs()), w.mem);
                    let cores = self.others.get(&pid).and_then(|o| o.1);
                    (p.cores, p.unknown) = (cores.unwrap_or(0.0), cores.is_none());
                }
            } else {
                continue;
            }
            p.home = home_of(self.homes.get(&p.key()), exe, || path(pid));
            homes.insert(p.key(), (exe, p.home));
            all.push(p);
        }
        if passed > 0.0 {
            self.settle(&mut all, &before, passed);
        }
        (self.before, self.homes, self.at) = (before, homes, Some(t));
        all
    }

    /// What a program that has ended used is counted once more in the parent that waited for it, so it is taken off there.
    fn settle(&self, all: &mut [Proc], now: &HashMap<Key, Before>, passed: f64) {
        let parents: HashMap<i32, i32> = self.before.iter().map(|(k, b)| (k.0, b.ppid)).collect();
        let at: HashMap<i32, usize> = all.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
        for (_, gone) in self.before.iter().filter(|(k, _)| !now.contains_key(k)) {
            let mut up = gone.ppid;
            for _ in 0..50 {
                if let Some(i) = at.get(&up) {
                    if up > 1 {
                        all[*i].cores -= gone.cpu / passed;
                    }
                    break;
                }
                let Some(next) = parents.get(&up) else { break };
                up = *next;
            }
        }
    }
}

#[derive(Default, Clone)]
pub struct Machine {
    /// How many cores were in use since the last look, and how many there are.
    pub busy: f64,
    pub cores: f64,
    ticks: [u32; 4],
    pub load: f64,
    pub used: f64,
    /// What the compressed memory takes, a part of what is used.
    pub compressed: f64,
    pub memory: f64,
    pub swap: f64,
    pub swap_total: f64,
    /// macOS's own word: 1 is fine, 2 a warning, 4 critical.
    pub pressure: i32,
}

fn sysctl<T>(name: &CStr) -> Option<T> {
    // SAFETY: T is a plain number or struct, and macOS writes at most the size that it is told.
    unsafe {
        let (mut t, mut n): (T, usize) = (zeroed(), size_of::<T>());
        (libc::sysctlbyname(name.as_ptr(), (&raw mut t).cast(), &mut n, std::ptr::null_mut(), 0) == 0).then_some(t)
    }
}

/// In GB. The memory is what the Activity Monitor calls used: of programs, wired and compressed.
pub fn machine(before: &Machine) -> Machine {
    const GB: f64 = 1073741824.0;
    let swap = sysctl::<libc::xsw_usage>(c"vm.swapusage");
    // SAFETY: plain structs, with the length that belongs to them.
    #[allow(deprecated)]
    let (load, pages, packed, ticks) = unsafe {
        let mut load = [0f64; 3];
        libc::getloadavg(load.as_mut_ptr(), 3);
        let (mut v, mut n): (libc::vm_statistics64, _) = (zeroed(), libc::HOST_VM_INFO64_COUNT);
        static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
        libc::host_statistics64(*HOST.get_or_init(|| libc::mach_host_self()), libc::HOST_VM_INFO64, (&raw mut v).cast(), &mut n);
        let pages = v.internal_page_count.saturating_sub(v.purgeable_count) as f64 + v.wire_count as f64 + v.compressor_page_count as f64;
        let (mut c, mut n): (libc::host_cpu_load_info, _) = (zeroed(), libc::HOST_CPU_LOAD_INFO_COUNT);
        libc::host_statistics64(*HOST.get_or_init(|| libc::mach_host_self()), libc::HOST_CPU_LOAD_INFO, (&raw mut c).cast(), &mut n);
        let page = libc::sysconf(libc::_SC_PAGESIZE) as f64;
        (load[0], pages * page, v.compressor_page_count as f64 * page, c.cpu_ticks)
    };
    let cores = sysctl::<i32>(c"hw.logicalcpu").unwrap_or(1) as f64;
    let new: Vec<f64> = ticks.iter().zip(before.ticks).map(|(a, b)| a.wrapping_sub(b) as f64).collect();
    let share = 1.0 - new[libc::CPU_STATE_IDLE as usize] / new.iter().sum::<f64>().max(1.0);
    Machine {
        busy: if before.ticks == [0; 4] { 0.0 } else { share.clamp(0.0, 1.0) * cores },
        cores,
        ticks,
        load,
        used: pages / GB,
        compressed: packed / GB,
        memory: sysctl::<u64>(c"hw.memsize").unwrap_or(0) as f64 / GB,
        swap: swap.map_or(0.0, |s| s.xsu_used as f64 / GB),
        swap_total: swap.map_or(0.0, |s| s.xsu_total as f64 / GB),
        pressure: sysctl::<i32>(c"kern.memorystatus_vm_pressure_level").unwrap_or(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floor_is_seen_also_when_the_first_look_met_its_script() {
        let script = home_of(None, [1; 16], || "/bin/sh".into());
        assert_eq!(script, Home::Other);
        let known = ([1; 16], script);
        let none = home_of(None, [3; 16], String::new);
        assert_eq!(none, Home::Unknown);
        assert_eq!(home_of(Some(&([3; 16], none)), [3; 16], || "/x/shipped/floor/target/board".into()), Home::Floor);
        assert_eq!(home_of(Some(&known), [2; 16], || "/x/shipped/floor/target/board".into()), Home::Floor);
        assert_eq!(home_of(Some(&known), [1; 16], || panic!("the path is asked once for each file")), Home::Other);
    }

    #[test]
    fn the_cores_of_a_program_of_somebody_else_are_unknown_until_the_second_ps() {
        let mut looks = Looks::default();
        let first = Instant::now();
        let said = |cpu, age| HashMap::from([(1, Said { age, cpu, mem: 5 })]); // launchd, which is never ours
        let mut one = |cpu, age, at| {
            let p = looks.look(&said(cpu, age), Some(at)).into_iter().find(|p| p.pid == 1).unwrap();
            (p.mine, p.unknown, p.cores, p.mem)
        };
        assert_eq!(one(10.0, 100, first), (false, true, 0.0, 5));
        assert_eq!(one(12.0, 104, first + std::time::Duration::from_secs(4)), (false, false, 0.5, 5));
        // It began after the last ps, so it is another program with the same number.
        assert_eq!(one(13.0, 2, first + std::time::Duration::from_secs(8)), (false, true, 0.0, 5));
    }

    #[test]
    fn the_cores_of_our_own_programs_are_unknown_in_the_first_look_only() {
        let (mut looks, me) = (Looks::default(), std::process::id() as i32);
        let mut one = || looks.look(&HashMap::new(), None).into_iter().find(|p| p.pid == me).unwrap().unknown;
        assert_eq!((one(), one()), (true, false));
    }

    #[test]
    fn macos_own_programs_are_told_by_their_folder() {
        for path in ["/System/Library/x", "/usr/libexec/x", "/usr/sbin/x", "/sbin/x", "/Library/Apple/x"] {
            assert_eq!(home(path), Home::System, "{path}");
        }
        for path in ["/System/Applications/X.app/Contents/MacOS/x", "/Applications/X.app/Contents/MacOS/x"] {
            assert_eq!(home(path), Home::Other, "{path}");
        }
    }

    #[test]
    fn only_the_same_number_and_start_is_the_same_program() {
        let me = std::process::id() as i32;
        let start = began(me).unwrap();
        assert_eq!((alive((me, start)), alive((me, start + 1))), (Some(true), Some(false)));
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        child.wait().unwrap();
        assert_eq!(alive((child.id() as i32, 1)), Some(false));
    }
}
