//! `jejeje-test`'s and `jejeje-info`'s jobs on jejeje's thread (ADR 0191): the compile, then
//! `je test --command … --tle …`, or `je info`, each streamed into `*jejeje*` as it comes.
//!
//! Must not depend on: the editor or the UI thread; a job is what the UI read of the buffer
//! and the configuration, and what it finds goes back as [`Done`]s.
//!
//! - Every program is oso's to find: `je` as J1 finds it, a compiler and the run's program on
//!   `PATH` without the project, or by the absolute path the person wrote ([`super::plan`]).
//! - The compile runs in the file's directory, as `je test` does, which reads `test/` there;
//!   `{out}` is in a directory of oso's own, for this user alone.
//! - Each run is in a session of its own and ends with its whole group past its limit, at a new
//!   test or at oso's exit ([`super::stream`]).

use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use oso_platform::process::Executable;

use super::results::{Chunk, Lines, Paint};
use super::stream::{Ended, stream};
use super::{Done, je, plan};
use crate::config::RunCommand;
use crate::git::printable;

/// How long a compile may take.
const COMPILE_LIMIT: Duration = Duration::from_secs(60);
/// How long `je info` may take.
const INFO_LIMIT: Duration = Duration::from_secs(10);
/// The most samples counted toward a test's limit.
const MAX_SAMPLES: usize = 1000;
/// What each sample adds to a test's limit, past its own time limit.
const SAMPLE_SLACK: Duration = Duration::from_secs(1);
/// The most characters of a path or a command a line of oso's says.
const MAX_SAID: usize = 2048;

/// A run's stop: asked by the UI for a new run or at oso's exit, and said once the run and its
/// group have ended.
#[derive(Debug, Default)]
pub(super) struct Stop {
    asked: AtomicBool,
    done: Mutex<bool>,
    ended: Condvar,
}

impl Stop {
    /// Asks the run to end with its group.
    pub(super) fn ask(&self) {
        self.asked.store(true, Ordering::Relaxed);
    }

    /// Waits at most `limit` for the run to have ended.
    pub(super) fn wait(&self, limit: Duration) {
        let done = self
            .done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = self.ended.wait_timeout_while(done, limit, |done| !*done);
    }

    /// Whether the run has ended.
    #[cfg(all(test, unix))]
    pub(super) fn is_done(&self) -> bool {
        *self
            .done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The flag a stream looks at.
    pub(super) fn asked(&self) -> &AtomicBool {
        &self.asked
    }

    /// Says the run and its group have ended.
    pub(super) fn finish(&self) {
        *self
            .done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.ended.notify_all();
    }
}

/// A test, as the UI read it.
#[derive(Debug)]
pub(super) struct TestJob {
    /// The number of the run, which the UI drops the output of once a newer one began.
    pub(super) run: u64,
    /// `[jejeje] je`.
    pub(super) configured: Option<PathBuf>,
    /// The buffer's project, left out of `PATH`.
    pub(super) project: Option<PathBuf>,
    /// The solution, an absolute path.
    pub(super) file: PathBuf,
    /// Whether its buffer has changes not saved.
    pub(super) modified: bool,
    /// What builds and runs it.
    pub(super) command: RunCommand,
    /// `--tle`, in milliseconds.
    pub(super) tle_ms: u32,
    /// Where `{out}` goes: oso's own directory, made for this user alone if missing.
    pub(super) out_dir: PathBuf,
    /// The limit of a test with no samples.
    pub(super) base_limit: Duration,
    pub(super) stop: Arc<Stop>,
}

/// `je info`, as the UI read it.
#[derive(Debug)]
pub(super) struct InfoJob {
    pub(super) run: u64,
    pub(super) configured: Option<PathBuf>,
    pub(super) project: Option<PathBuf>,
    /// The buffer's directory, where `je info` looks for `.je-meta.json` and up.
    pub(super) directory: PathBuf,
    pub(super) stop: Arc<Stop>,
}

/// How long a test of `samples` samples may take, each with `tle_ms`.
pub(super) fn limit(base: Duration, samples: usize, tle_ms: u32) -> Duration {
    let each = Duration::from_millis(u64::from(tle_ms)) + SAMPLE_SLACK;
    let samples = u32::try_from(samples.min(MAX_SAMPLES)).unwrap_or(0);
    base + each * samples
}

/// Runs `job`, giving what it shows and how it ended to `send`.
pub(super) fn test(job: &TestJob, send: &mut dyn FnMut(Done)) {
    let said = run_test(job, &mut |chunk| {
        send(Done::Output {
            run: job.run,
            chunk,
        });
    });
    job.stop.finish();
    send(Done::Ended { run: job.run, said });
}

/// Runs `job`, giving what it shows and how it ended to `send`.
pub(super) fn info(job: &InfoJob, send: &mut dyn FnMut(Done)) {
    let said = run_info(job, &mut |chunk| {
        send(Done::Output {
            run: job.run,
            chunk,
        });
    });
    job.stop.finish();
    send(Done::Ended { run: job.run, said });
}

/// `je info`'s run; what the echo area says at the end, nothing once it showed.
fn run_info(job: &InfoJob, output: &mut dyn FnMut(Chunk)) -> String {
    let je = match je::find(job.configured.as_deref(), job.project.as_deref()) {
        Ok(je) => je,
        Err(e) => return e,
    };
    let started = je::start(
        &je,
        &["info".into()],
        Some(&job.directory),
        job.project.as_deref(),
        true,
    );
    let child = match started {
        Ok(child) => child,
        Err(e) => return format!("cannot run je: {e}"),
    };
    let mut lines = Lines::default();
    let ended = stream(child, INFO_LIMIT, job.stop.asked(), &mut lines, output);
    match said_of("je info", &ended, INFO_LIMIT, None) {
        Ok(_) => String::new(),
        Err(failed) => {
            output(detail(&format!("[{}]", failed.line)));
            failed.said
        }
    }
}

/// The test's runs; what the echo area says at the end.
fn run_test(job: &TestJob, output: &mut dyn FnMut(Chunk)) -> String {
    let directory = job.file.parent().unwrap_or(Path::new("/")).to_path_buf();
    let project = job.project.as_deref();
    let je = match je::find(job.configured.as_deref(), project) {
        Ok(je) => je,
        Err(e) => return e,
    };
    let out = job.out_dir.join(out_name(&job.file));
    let find = |program: &str| {
        let path = Path::new(program);
        let configured = path.is_absolute().then_some(path);
        je::find_named(program, configured, project).map(|found| found.path().to_path_buf())
    };
    let plan = match plan::plan(&job.command, &job.file, &out, &find) {
        Ok(plan) => plan,
        Err(e) => return e,
    };
    if plan.uses_out
        && let Err(e) = oso_platform::privacy::PrivateDir::open(&job.out_dir)
    {
        return format!("Cannot make the directory for the built program: {e}");
    }
    if job.modified {
        let name = job.file.file_name().unwrap_or_default().to_string_lossy();
        output(detail(&format!(
            "{} has changes not saved: the file as saved is tested",
            printable(&name, MAX_SAID)
        )));
    }
    if let Some((program, args)) = &plan.compile {
        let shown: Vec<String> = std::iter::once(program.display().to_string())
            .chain(args.iter().cloned())
            .collect();
        output(detail(&format!(
            "compile: {}",
            printable(&shown.join(" "), MAX_SAID)
        )));
        let program = match Executable::absolute(program) {
            Ok(program) => program,
            Err(e) => return e.to_string(),
        };
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let child = match je::start(&program, &args, Some(&directory), project, false) {
            Ok(child) => child,
            Err(e) => return format!("Cannot start the compile: {e}"),
        };
        let mut lines = Lines::default();
        let ended = stream(child, COMPILE_LIMIT, job.stop.asked(), &mut lines, output);
        if let Err(failed) = said_of("the compile", &ended, COMPILE_LIMIT, None) {
            output(detail(&format!("[{}]", failed.line)));
            return capitalized(&failed.said);
        }
    }
    let tle = format_seconds(job.tle_ms);
    output(detail(&format!(
        "je test --command {} --tle {tle}",
        printable(&plan.command, MAX_SAID)
    )));
    let args: Vec<OsString> = ["test", "--command", &plan.command, "--tle", &tle]
        .into_iter()
        .map(OsString::from)
        .collect();
    let child = match je::start(&je, &args, Some(&directory), project, false) {
        Ok(child) => child,
        Err(e) => return format!("cannot run je: {e}"),
    };
    let limit = limit(job.base_limit, samples(&directory), job.tle_ms);
    let mut lines = Lines::default();
    let ended = stream(child, limit, job.stop.asked(), &mut lines, output);
    match said_of("je test", &ended, limit, Some(&lines)) {
        Ok(said) => {
            output(detail(&format!("[{said}]")));
            said
        }
        Err(failed) => {
            output(detail(&format!("[{}]", failed.line)));
            failed.said
        }
    }
}

/// Why a run failed: what the echo area says, and the float's last line.
pub(super) struct Failed {
    pub(super) said: String,
    pub(super) line: String,
}

/// What a run that `ended` says: its tally's summary once it exited well, else why not.
pub(super) fn said_of(
    what: &str,
    ended: &Ended,
    limit: Duration,
    lines: Option<&Lines>,
) -> Result<String, Failed> {
    let both = |said: String| Failed {
        line: said.clone(),
        said,
    };
    match ended {
        Ended::Exited { status, .. } if status.success() => {
            Ok(lines.map_or_else(String::new, |lines| lines.tally().summary()))
        }
        Ended::Exited { status, error } => {
            let status = (status.code())
                .map_or_else(|| status.to_string(), |code| format!("exit status {code}"));
            // What it wrote is in the float above.
            let said = if error.is_empty() {
                format!("{what} failed ({status})")
            } else {
                format!("{what} failed ({status}): {error}")
            };
            Err(Failed {
                said,
                line: format!("{what} failed: {status}"),
            })
        }
        Ended::TimedOut => Err(both(format!(
            "{what} took more than {} s and was stopped",
            limit.as_secs_f64()
        ))),
        Ended::Stopped => Err(both(format!("{what} was stopped"))),
        Ended::Failed(why) => Err(both(format!("{what} failed: {why}"))),
    }
}

/// The samples `je test` will run: the `.in` files in `directory`'s `test`, counted up to
/// [`MAX_SAMPLES`].
fn samples(directory: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(directory.join("test")) else {
        return 0;
    };
    (entries.take(MAX_SAMPLES * 4).flatten())
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "in"))
        .take(MAX_SAMPLES)
        .count()
}

/// The name of `file`'s built program: its stem and its path's hash, so that two problems'
/// `main.cpp` build apart.
fn out_name(file: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    file.hash(&mut hasher);
    let stem = file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("main");
    let stem: String = (stem.chars())
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    format!("{stem}-{:016x}{suffix}", hasher.finish())
}

/// `ms` as seconds, as `--tle` takes them: `2`, `1.5`.
fn format_seconds(ms: u32) -> String {
    format!("{}", f64::from(ms) / 1000.0)
}

/// One of oso's own lines, said quietly.
pub(super) fn detail(line: &str) -> Chunk {
    let mut chunk = Chunk::default();
    chunk.line(line, Some(Paint::JejejeDetail));
    chunk
}

/// `text` with its first letter capitalized, as the echo area says it.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
#[path = "testing_tests.rs"]
mod tests;
