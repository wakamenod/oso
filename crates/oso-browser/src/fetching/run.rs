//! Running `/usr/bin/curl` and `/usr/bin/tar` for the updater and the extensions, through
//! `oso-platform::process`, bounded: in a session of their own, with no input (or, for a dist's
//! curl, its configuration written to it and closed, ADR 0212) and their output thrown away, and killed, with what they started, once they take longer than they may or what
//! they write grows past its limit, which a program's own limits do not always hold (curl's
//! `--max-filesize` on a body of no length, before curl 8.4; tar on a stream that expands without
//! end).
//!
//! Must not depend on: `fetch` or its callers, which give the program and the bounds.

use std::ffi::OsString;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};

use oso_platform::process::{self, Executable, Signal, Sink, Source, Spawn};

/// The one tar started: the system's bsdtar, which refuses absolute names, `..` and extracting
/// through a link unless asked otherwise (`-P`), and reads ZIP too; never one on `PATH`.
pub(crate) const TAR: &str = "/usr/bin/tar";

/// tar's arguments to extract `archive` into `into`, bzip2 with `bzip2`, all of it or only
/// `member`: with this user as owner, the modes masked, and no extended attributes, access
/// lists, file flags or Mac metadata from the archive.
pub(crate) fn tar_arguments(
    archive: &Path,
    into: &Path,
    bzip2: bool,
    member: Option<&str>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-x".into()];
    if bzip2 {
        args.push("-j".into());
    }
    args.extend(["-f".into(), archive.into(), "-C".into(), into.into()]);
    for flag in [
        "--no-same-owner",
        "--no-same-permissions",
        "--no-xattrs",
        "--no-acls",
        "--no-fflags",
        "--no-mac-metadata",
    ] {
        args.push(flag.into());
    }
    if let Some(member) = member {
        args.push("--".into());
        args.push(member.into());
    }
    args
}

/// How long after it starts a run is looked at again: each wait is twice the one before, up to
/// [`POLL`], so that a run that ends at once is seen at once and a long one is looked at no
/// more often than before.
const FIRST_POLL: Duration = Duration::from_millis(2);

/// The longest wait between two looks at a run.
const POLL: Duration = Duration::from_millis(200);

/// The wait after `wait`: twice as long, at most [`POLL`].
fn later(wait: Duration) -> Duration {
    wait.saturating_mul(2).min(POLL)
}

/// At most this many entries are counted when what a run wrote is measured.
const MOST_COUNTED: usize = 50_000;

/// How a bounded run ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// It exited with this code.
    Exited(i32),
    /// A signal ended it.
    Signalled,
    /// It took longer than it may, and was killed.
    TooLong,
    /// What it wrote grew past its limit, and it was killed.
    TooLarge,
}

/// Runs `program` with `args` in `cwd`, killed after `limit` or once `watched` (a file or a
/// directory) holds more than `bytes`.
///
/// # Errors
///
/// If it could not be started or waited for, in words for the person.
pub(crate) fn run(
    program: &str,
    args: &[OsString],
    cwd: &Path,
    watched: &Path,
    bytes: u64,
    limit: Duration,
) -> Result<Ended, String> {
    let watch = Watch {
        path: watched,
        most: bytes,
        grew: &|_| {},
        stop: &|| false,
    };
    run_with(program, args, cwd, &watch, limit, None)
}

/// What a run writes, looked at while it runs: at first after 2 ms, then up to every [`POLL`].
pub(crate) struct Watch<'a> {
    /// The file or directory it writes.
    pub(crate) path: &'a Path,
    /// The most bytes that may hold.
    pub(crate) most: u64,
    /// Told how many bytes it holds, at each look.
    pub(crate) grew: &'a dyn Fn(u64),
    /// Asked at each look whether to end the run.
    pub(crate) stop: &'a dyn Fn() -> bool,
}

/// As [`run`], looking at what `watch` says, with `input`, when given, written to the program's standard input and closed;
/// and then its arguments kept out of the log, as they may name what only the person should
/// see (a private repository, an address signed for one download).
///
/// # Errors
///
/// If it could not be started, given its input or waited for, in words for the person.
pub(crate) fn run_with(
    program: &str,
    args: &[OsString],
    cwd: &Path,
    watch: &Watch<'_>,
    limit: Duration,
    input: Option<&[u8]>,
) -> Result<Ended, String> {
    bounded(program, args, cwd, watch, limit, input, false).map(|(ended, _)| ended)
}

/// The most of a program's standard error [`run_said`] keeps.
const MOST_SAID: u64 = 4096;

/// As [`run`], in `cwd`, which nothing watches, with what the program wrote to its standard
/// error kept, at most [`MOST_SAID`] bytes, for a program whose answer is in its words
/// (`spctl`, ADR 0212). Nothing of it is logged.
///
/// # Errors
///
/// If it could not be started or waited for, in words for the person.
pub(crate) fn run_said(
    program: &str,
    args: &[OsString],
    cwd: &Path,
    limit: Duration,
) -> Result<(Ended, Vec<u8>), String> {
    let watch = Watch {
        path: cwd,
        most: u64::MAX,
        grew: &|_| {},
        stop: &|| false,
    };
    bounded(program, args, cwd, &watch, limit, None, true)
}

/// Runs `program` bounded, as [`run`] says, with `input` written to it and its standard error
/// kept if `said`.
fn bounded(
    program: &str,
    args: &[OsString],
    cwd: &Path,
    watch: &Watch<'_>,
    limit: Duration,
    input: Option<&[u8]>,
    said: bool,
) -> Result<(Ended, Vec<u8>), String> {
    let name = Path::new(program)
        .file_name()
        .map_or_else(|| program.into(), |n| n.to_string_lossy());
    let executable = Executable::absolute(program).map_err(|e| e.to_string())?;
    let mut child = process::spawn(&Spawn {
        executable: &executable,
        args,
        cwd: Some(cwd),
        project: None,
        inherit: &[],
        stdin: if input.is_some() {
            Source::Piped
        } else {
            Source::Closed
        },
        stdout: Sink::Null,
        stderr: if said { Sink::Piped } else { Sink::Null },
        own_process_group: false,
        own_session: true,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: input.is_none() && !said,
    })
    .map_err(|e| format!("{name} could not be started: {e}"))?;
    if let Some(input) = input {
        let written = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("no input"))
            .and_then(|mut stdin| stdin.write_all(input));
        if let Err(e) = written {
            let _ = child.signal_group(Signal::Kill);
            let _ = child.wait();
            return Err(format!("{name} could not be given its input: {e}"));
        }
    }
    let started = Instant::now();
    let mut wait = FIRST_POLL;
    loop {
        let status = child
            .try_wait()
            .map_err(|e| format!("{name} could not be waited for: {e}"))?;
        if let Some(status) = status {
            let mut kept = Vec::new();
            if let Some(stderr) = child.stderr.take() {
                // What it wrote waits in the pipe, which it closed by exiting.
                let _ = stderr.take(MOST_SAID).read_to_end(&mut kept);
            }
            return Ok((status.code().map_or(Ended::Signalled, Ended::Exited), kept));
        }
        let holds = size(watch.path);
        (watch.grew)(holds);
        let over = if (watch.stop)() {
            // As its end by a signal, which it is: the caller knows that it asked.
            Some(Ended::Signalled)
        } else if started.elapsed() > limit {
            Some(Ended::TooLong)
        } else if holds > watch.most {
            Some(Ended::TooLarge)
        } else {
            None
        };
        if let Some(over) = over {
            // It leads its own session's group, so this reaches what it started too.
            let _ = child.signal_group(Signal::Kill);
            let _ = child.wait();
            return Ok((over, Vec::new()));
        }
        std::thread::sleep(wait);
        wait = later(wait);
    }
}

/// How many bytes `path` holds: a file's length, or the lengths of the files under a directory,
/// links not followed; past [`MOST_COUNTED`] entries, the most a `u64` holds.
pub(super) fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let mut total = 0_u64;
    let mut counted = 0;
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(list) = fs::read_dir(&dir) else {
            continue;
        };
        for item in list.flatten() {
            counted += 1;
            if counted > MOST_COUNTED {
                return u64::MAX;
            }
            let Ok(meta) = fs::symlink_metadata(item.path()) else {
                continue;
            };
            if meta.is_dir() {
                pending.push(item.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::time::{Duration, Instant};

    use super::{Ended, FIRST_POLL, POLL, Watch, later, run, run_with, size};

    #[test]
    fn the_waits_between_looks_double_from_2_ms_up_to_200_ms() {
        let mut waits = vec![FIRST_POLL];
        while waits.len() < 10 {
            waits.push(later(*waits.last().unwrap()));
        }
        let ms: Vec<u128> = waits.iter().map(Duration::as_millis).collect();
        assert_eq!(ms, [2, 4, 8, 16, 32, 64, 128, 200, 200, 200]);
    }

    #[test]
    fn a_run_that_ends_at_once_is_seen_well_before_200_ms_and_a_long_one_is_still_killed() {
        let dir = std::env::temp_dir().join(format!("oso-cef-soon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The quickest of a few, as a loaded machine may be slow to start one: with one look
        // every POLL, none is seen before the first POLL has passed.
        let quickest = (0..5)
            .map(|_| {
                let started = Instant::now();
                let ended = run(
                    "/usr/bin/true",
                    &[],
                    &dir,
                    &dir,
                    u64::MAX,
                    Duration::from_secs(10),
                );
                assert_eq!(ended, Ok(Ended::Exited(0)));
                started.elapsed()
            })
            .min()
            .unwrap();
        assert!(quickest < POLL / 2, "{quickest:?}");
        let limit = Duration::from_millis(50);
        let started = Instant::now();
        let slow = run(
            "/bin/sleep",
            &[OsString::from("30")],
            &dir,
            &dir,
            u64::MAX,
            limit,
        );
        assert_eq!(slow, Ok(Ended::TooLong));
        assert!(started.elapsed() >= limit);
        assert!(started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_past_its_time_or_size_is_killed() {
        let dir = std::env::temp_dir().join(format!("oso-cef-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let args = |a: &[&str]| -> Vec<OsString> { a.iter().map(OsString::from).collect() };
        let started = Instant::now();
        let slow = run(
            "/bin/sleep",
            &args(&["30"]),
            &dir,
            &dir,
            1 << 20,
            Duration::from_millis(300),
        );
        assert_eq!(slow, Ok(Ended::TooLong));
        assert!(started.elapsed() < Duration::from_secs(10));
        let file = dir.join("grows");
        let big = run(
            "/bin/dd",
            &args(&[
                "if=/dev/zero",
                &format!("of={}", file.display()),
                "bs=1m",
                "count=4096",
            ]),
            &dir,
            &file,
            1 << 20,
            Duration::from_secs(60),
        );
        assert_eq!(big, Ok(Ended::TooLarge));
        // The same looks tell how much is there.
        let most = std::cell::Cell::new(0);
        let watch = Watch {
            path: &file,
            most: u64::MAX,
            grew: &|bytes| most.set(bytes),
            stop: &|| false,
        };
        let looked = run_with(
            "/bin/sleep",
            &args(&["0.05"]),
            &dir,
            &watch,
            Duration::from_secs(10),
            None,
        );
        assert_eq!(looked, Ok(Ended::Exited(0)));
        assert_eq!(most.get(), size(&file));
        assert_eq!(
            run(
                "/usr/bin/false",
                &[],
                &dir,
                &dir,
                u64::MAX,
                Duration::from_secs(10)
            ),
            Ok(Ended::Exited(1))
        );
        assert!(size(&dir) > 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
