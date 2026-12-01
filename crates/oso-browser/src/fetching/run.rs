//! Running `/usr/bin/curl` and `/usr/bin/tar` for the updater and the extensions, through
//! `oso-platform::process`, bounded: in a session of their own, with no input and their output
//! thrown away, and killed, with what they started, once they take longer than they may or what
//! they write grows past its limit, which a program's own limits do not always hold (curl's
//! `--max-filesize` on a body of no length, before curl 8.4; tar on a stream that expands without
//! end).
//!
//! Must not depend on: `fetch` or its callers, which give the program and the bounds.

use std::ffi::OsString;
use std::fs;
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

/// How often a run is looked at.
const POLL: Duration = Duration::from_millis(200);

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
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: true,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .map_err(|e| format!("{name} could not be started: {e}"))?;
    let started = Instant::now();
    loop {
        let status = child
            .try_wait()
            .map_err(|e| format!("{name} could not be waited for: {e}"))?;
        if let Some(status) = status {
            return Ok(status.code().map_or(Ended::Signalled, Ended::Exited));
        }
        let over = if started.elapsed() > limit {
            Some(Ended::TooLong)
        } else if size(watched) > bytes {
            Some(Ended::TooLarge)
        } else {
            None
        };
        if let Some(over) = over {
            // It leads its own session's group, so this reaches what it started too.
            let _ = child.signal_group(Signal::Kill);
            let _ = child.wait();
            return Ok(over);
        }
        std::thread::sleep(POLL);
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

    use super::{Ended, run, size};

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
