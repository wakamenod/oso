//! Ending what `android` left waiting for the next drawing (ADR 0360, step 5): Gradle, with
//! Kotlin's compiler, its child, and the renderer.
//!
//! Must not depend on: the editor. It reads the disk and waits, so it runs on a thread, but for
//! [`leave`], at oso's exit, which waits for nothing.
//!
//! They are no children of oso's, and the person may have others of the same programs. So oso
//! signals only what it can prove a drawing of its own started:
//!
//! - **Gradle writes a log named by its process ID** in the register that only this oso's drawings
//!   are given, a private folder of this process's ([`Place::register`]). The process that has the ID
//!   now is that Gradle if it started before the log was made. This rests on one thing: Gradle had
//!   the ID as the log was made, so one that took it later started later. So the log's creation
//!   counts, not its last change, and equal times prove nothing.
//! - **The renderer is one for all of the person's `android`s,** and a file of theirs names it. It
//!   is oso's if it is in the process group of a drawing of oso's and started during it: `android`
//!   leaves it in the group it was started in, whose number stays taken until it has gone. The drawing
//!   began when the system says that `android` started, as [`began`] says why.
//! - All of it is looked at again for each signal, and [`Carried`] looks at the start once more just
//!   before. Gradle leads its group, so what is in it is what it started, and the group gets the
//!   signal. The renderer gets it alone.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::file_meta::open_regular_here;
use oso_platform::privacy::is_this_users;
use oso_platform::process::{self, Carried, Signal};

use super::compose::Place;

/// How long one has between `SIGTERM` and `SIGKILL`.
const GRACE: Duration = Duration::from_secs(5);
/// How often one that ends is looked at.
const POLL: Duration = Duration::from_millis(50);
/// How long before its log a Gradle can have started.
const SLOW: Duration = Duration::from_secs(60);
/// The most entries looked at in a folder of the register.
const MAX_ENTRIES: usize = 1000;
/// Where `android` says which its renderer is, in its home, and the most bytes read of it.
const RENDERER: &str = "preview/daemon.info";
const MAX_INFO: u64 = 4096;

/// The process group a drawing was in, and when that drawing ran.
#[derive(Clone, Copy)]
pub(super) struct Group {
    pub(super) leader: u32,
    pub(super) from: SystemTime,
    pub(super) until: SystemTime,
}

/// When the drawing began whose `android` is the process `leader`, just started at about `now`.
///
/// `started` says when a process did. Linux may say it up to a second too early, so what the drawing
/// starts at once would seem older than a time from another clock.
pub(super) fn began(
    leader: u32,
    now: SystemTime,
    started: impl Fn(u32) -> io::Result<Option<SystemTime>>,
) -> SystemTime {
    started(leader).ok().flatten().unwrap_or(now)
}

/// What waits, and whether it leads a group that goes with it.
struct Waits {
    process: Carried,
    leads: bool,
}

impl Waits {
    fn signal(&self, signal: Signal) {
        // One that has gone by itself is no failure.
        let _ = match self.leads {
            true => self.process.signal_group(signal),
            false => self.process.signal(signal),
        };
    }
}

/// Ends what waits, on a thread of its own, once no drawing runs.
pub(super) fn end(place: Arc<Place>) {
    let ends = move || end_all(&place, android_home().as_deref());
    if let Err(e) = (thread::Builder::new().name("oso-preview-end".into())).spawn(ends) {
        log::error!("the tools of the previews were not ended: {e}");
    }
}

/// Ends what waits, whose `android`'s home is `home`, and waits until it has gone.
pub(super) fn end_all(place: &Place, home: Option<&Path>) {
    // None starts meanwhile, which would find a Gradle that ends.
    let _turn = place.turn();
    for one in all(place, home) {
        one.signal(Signal::Terminate);
    }
    let until = Instant::now() + GRACE;
    while Instant::now() < until {
        if all(place, home).is_empty() {
            return;
        }
        thread::sleep(POLL);
    }
    // Proven again, not remembered.
    for one in all(place, home) {
        one.signal(Signal::Kill);
    }
}

/// Asks what waits to end and removes oso's folder, at oso's exit.
pub(super) fn leave(place: &Place) {
    for one in all(place, android_home().as_deref()) {
        one.signal(Signal::Terminate);
    }
    place.remove();
}

fn all(place: &Place, home: Option<&Path>) -> Vec<Waits> {
    let gradles = (place.register())
        .map_or_else(Vec::new, |register| gradles(&register, process::start_time));
    let renderer = home
        .and_then(|home| named(&home.join(RENDERER)))
        .and_then(|pid| {
            let (started, group) = process::start_and_group(pid).ok()??;
            ours(&place.groups(), group, started).then(|| Carried::new(pid, started))
        });
    let waits = |leads| move |process| Waits { process, leads };
    (gradles.into_iter().map(waits(true)))
        .chain(renderer.map(waits(false)))
        .collect()
}

/// Where `android` keeps its files.
fn android_home() -> Option<PathBuf> {
    let given = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    (given("ANDROID_USER_HOME").map(PathBuf::from))
        .or_else(|| Some(PathBuf::from(given("HOME")?).join(".android")))
}

/// The process ID in `android`'s file about its renderer. The rest of it, a password among that,
/// goes nowhere.
fn named(info: &Path) -> Option<u32> {
    let (file, found) = open_regular_here(info).ok()??;
    if !is_this_users(&found) {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_INFO).read_to_string(&mut text).ok()?;
    (text
        .lines()
        .find_map(|line| line.strip_prefix("pid="))?
        .trim())
    .parse()
    .ok()
}

/// Whether a process of the group `group` that started at `started` was started by one of the
/// drawings that were in `groups`.
fn ours(groups: &[Group], group: u32, started: SystemTime) -> bool {
    (groups.iter()).any(|one| one.leader == group && (one.from..=one.until).contains(&started))
}

/// The Gradles that wait of those that `register` was given to, proven as the module says.
/// `started` gives when a process started.
fn gradles(
    register: &Path,
    started: impl Fn(u32) -> io::Result<Option<SystemTime>>,
) -> Vec<Carried> {
    let entries = |folder: &Path| {
        (fs::read_dir(folder).into_iter().flatten().flatten())
            .take(MAX_ENTRIES)
            .map(|entry| entry.path())
            .collect::<Vec<_>>()
    };
    (entries(register).iter())
        // A folder for each version of Gradle. A link leads to none.
        .filter(|path| fs::symlink_metadata(path).is_ok_and(|found| found.is_dir()))
        .flat_map(|version| entries(version))
        .filter_map(|log| {
            let pid = pid_of(log.file_name()?.to_str()?)?;
            let found = fs::symlink_metadata(&log).ok()?;
            let made = found.created().ok()?;
            let start = started(pid).ok()??;
            let before = made.duration_since(start).ok()?;
            let first = !before.is_zero() && before <= SLOW;
            (found.is_file() && is_this_users(&found) && first).then(|| Carried::new(pid, start))
        })
        .collect()
}

/// The process ID in the name of a Gradle's log.
fn pid_of(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("daemon-")?.strip_suffix(".out.log")?;
    let pid: u32 = digits.parse().ok()?;
    (pid.to_string() == digits).then_some(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saver::tests::Scratch;

    #[test]
    fn a_renderer_is_ended_only_if_a_drawing_of_osos_started_it() {
        let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let drawing = |leader, from, until| Group {
            leader,
            from: at(from),
            until: at(until),
        };
        let groups = [drawing(50, 100, 120), drawing(60, 200, 210)];
        assert!(ours(&groups, 50, at(110)));
        assert!(!ours(&groups, 51, at(110)), "the person's, meanwhile");
        assert!(
            !ours(&groups, 50, at(130)),
            "a group of the same number, later"
        );
        assert!(!ours(&groups, 60, at(110)));
        assert!(!ours(&[], 50, at(110)));
    }

    #[test]
    fn a_renderer_started_at_once_is_ended_where_starts_are_told_too_early() {
        let now = SystemTime::now();
        let ms = Duration::from_millis;
        // The drawing 50 starts at `now`, its renderer 51 just after, and 49 was there before.
        let told = |early: Duration| {
            move |pid: u32| {
                let at = match pid {
                    49 => now - ms(20),
                    50 => now + ms(1),
                    _ => now + ms(5),
                };
                Ok(Some(at - early))
            }
        };
        for early in [Duration::ZERO, ms(500), ms(999)] {
            let told = told(early);
            let group = Group {
                leader: 50,
                from: began(50, now, told),
                until: now + ms(10),
            };
            let is_ours = |pid| ours(&[group], 50, told(pid).unwrap().unwrap());
            assert!(is_ours(51), "{early:?}");
            assert!(!is_ours(49), "{early:?}");
        }
        // One the system says nothing of began when oso started it.
        assert_eq!(began(50, now, |_| Ok(None)), now);
        assert_eq!(began(50, now, |_| Err(io::Error::other("not said"))), now);
    }

    #[test]
    fn the_renderers_file_gives_its_number_alone() {
        let scratch = Scratch::new("preview-renderer");
        let info = scratch.file("daemon.info", b"#Sat\nport=5\npid=47165\ntoken=abc\n");
        assert_eq!(named(&info), Some(47165));
        for text in ["pid=\n", "pid=-1\n", "pid=1 2\n", "port=5\n", ""] {
            fs::write(&info, text).unwrap();
            assert_eq!(named(&info), None, "{text:?}");
        }
        assert_eq!(named(&scratch.path().join("none")), None);
    }

    #[test]
    fn a_gradle_is_ended_only_if_it_runs_since_before_its_own_log() {
        let scratch = Scratch::new("preview-gradles");
        let version = scratch.path().join("8.11.1");
        fs::create_dir(&version).unwrap();
        for name in [
            "daemon-101.out.log",
            "daemon-102.out.log",
            "daemon-103.out.log",
            "daemon-104.out.log",
            "daemon-105.out.log",
            "daemon-0105.out.log",
            "daemon-+106.out.log",
            "registry.bin",
        ] {
            fs::write(version.join(name), "").unwrap();
        }
        #[cfg(unix)]
        {
            let log = version.join("daemon-101.out.log");
            std::os::unix::fs::symlink(&log, version.join("daemon-107.out.log")).unwrap();
            let linked = scratch.path().join("9.0");
            std::os::unix::fs::symlink(&version, linked).unwrap();
        }
        let made = |pid: u32| {
            let log = version.join(format!("daemon-{pid}.out.log"));
            fs::symlink_metadata(log).unwrap().created().unwrap()
        };
        let second = Duration::from_secs(1);
        let started = |pid: u32| match pid {
            101 | 107 => Ok(Some(made(101) - second)),
            // Another process took its number since.
            102 => Ok(Some(made(102) + second)),
            103 => Ok(None),
            105 => Ok(Some(made(105))),
            104 => Err(io::Error::other("not said")),
            _ => Ok(Some(SystemTime::UNIX_EPOCH)),
        };
        let found = gradles(scratch.path(), started);
        let pids: Vec<u32> = found.iter().map(Carried::id).collect();
        assert_eq!(pids, [101]);
        assert_eq!(found[0].started(), made(101) - second);
        assert!(gradles(&scratch.path().join("none"), started).is_empty());
    }
}
