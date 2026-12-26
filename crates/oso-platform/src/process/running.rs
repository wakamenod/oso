//! Whether a process runs a program from a directory (ADR 0320): the updater keeps an app
//! bundle it would remove while one does, as the system names no code for a running process
//! whose file is gone, and a session's host could not be proven again (ADR 0312, "P2's
//! certificate half, as measured").
//!
//! Must not depend on: `pty`, `control` or what a process runs; it reads the process table and
//! signals nothing.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

/// Room for the processes that start between the count and the list.
const MORE: usize = 64;

/// Whether a process of the system runs a program inside `dir`, as the system names that
/// program now: the name follows a rename, so a bundle moved aside is still the one its
/// processes run from. A process the system does not name, or that ended meanwhile, is passed
/// over. Asks the system once for each process, so never on the UI thread.
///
/// # Errors
///
/// If `dir` cannot be resolved, or the process table cannot be read.
pub fn running_from(dir: &Path) -> io::Result<bool> {
    let dir = dir.canonicalize()?;
    Ok(pids()?
        .into_iter()
        .filter_map(program)
        .any(|program| program.starts_with(&dir)))
}

/// The IDs of the system's processes.
fn pids() -> io::Result<Vec<libc::c_int>> {
    // SAFETY: a null buffer of no size asks only for the count, and nothing is written.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let count = usize::try_from(count).map_err(|_| io::Error::last_os_error())?;
    let mut pids: Vec<libc::c_int> = vec![0; count + MORE];
    let bytes = libc::c_int::try_from(pids.len() * size_of::<libc::c_int>())
        .map_err(|_| io::Error::other("too many processes"))?;
    // SAFETY: `pids` is valid for `bytes` bytes, and the call writes at most that many.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    let listed = usize::try_from(listed).map_err(|_| io::Error::last_os_error())?;
    pids.truncate(listed.min(pids.len()));
    Ok(pids)
}

/// The path of the program process `pid` runs, as the system names it now.
pub(super) fn program(pid: libc::c_int) -> Option<PathBuf> {
    let mut buffer = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let size = u32::try_from(buffer.len()).ok()?;
    // SAFETY: `buffer` is valid for `size` bytes, and the call writes at most that many.
    let written = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), size) };
    let written = usize::try_from(written).ok().filter(|&n| n > 0)?;
    buffer.truncate(written);
    Some(PathBuf::from(OsStr::from_bytes(&buffer)))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use super::running_from;
    use crate::process::{Child, Executable, Sink, Source, Spawn, spawn};

    /// Set in the process [`sleeping_copy_in`] starts.
    const ROLE: &str = "OSO_RUNNING_TEST_ROLE";
    /// How long a check waits for the copy to run, and how long the copy sleeps at most.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oso-running-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// What the sleeping copy says once it runs.
    const SLEEPING: &str = "running: sleeping";

    /// A copy of this test binary in `dir`, started in its sleeping role, once it says so: a
    /// process whose directory is renamed while it is still starting may be ended by the system.
    /// Not a copy of a system program: macOS ends one of those as it starts outside the system's
    /// folders.
    fn sleeping_copy_in(dir: &Path) -> Child {
        let copy = dir.join("sleeping");
        fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
        let mut child = spawn(&Spawn {
            executable: &Executable::absolute(&copy).unwrap(),
            args: &[
                "process::running::tests::sleeping_role".into(),
                "--exact".into(),
                "--ignored".into(),
                "--test-threads=1".into(),
                "--nocapture".into(),
            ],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[(ROLE, OsStr::new("sleeper"))],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        // After what the test harness writes on the same line.
        let said = stdout
            .lines()
            .map_while(Result::ok)
            .any(|line| line.ends_with(SLEEPING));
        assert!(said, "the copy did not start");
        child
    }

    /// Whether `running_from(dir)` says `want` within [`PATIENCE`].
    fn says(dir: &Path, want: bool) -> bool {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if running_from(dir).unwrap() == want {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What the process [`sleeping_copy_in`] starts runs. Nothing without [`ROLE`].
    #[test]
    #[ignore = "run only by a_copy_runs_from_its_directory_until_it_ends"]
    fn sleeping_role() {
        if std::env::var(ROLE).as_deref() == Ok("sleeper") {
            let mut out = std::io::stdout();
            writeln!(out, "{SLEEPING}").unwrap();
            out.flush().unwrap();
            std::thread::sleep(PATIENCE * 6);
        }
    }

    /// This test runs from the directory its binary is in.
    #[test]
    fn this_process_runs_from_its_own_directory() {
        let exe = std::env::current_exe().unwrap();
        assert!(running_from(exe.parent().unwrap()).unwrap());
    }

    /// A directory no program runs from, and one that is not there.
    #[test]
    fn nothing_runs_from_an_empty_directory() {
        let dir = scratch("empty");
        assert!(!running_from(&dir).unwrap());
        fs::remove_dir_all(&dir).unwrap();
        assert!(running_from(&dir).is_err());
    }

    /// A copy of a program runs from where it was copied while it runs, after a rename too, and
    /// not once it has ended.
    #[test]
    fn a_copy_runs_from_its_directory_until_it_ends() {
        let dir = scratch("copy");
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let mut child = sleeping_copy_in(&bin);
        assert!(says(&dir, true), "it runs");
        let aside = dir.join("aside");
        fs::rename(&bin, &aside).unwrap();
        let still = child.try_wait().unwrap();
        assert!(still.is_none(), "it ended: {still:?}");
        assert!(
            running_from(&aside).unwrap(),
            "it runs from the directory moved aside"
        );
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(says(&dir, false), "it ended");
        fs::remove_dir_all(&dir).unwrap();
    }
}
