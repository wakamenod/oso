//! Drawing Compose previews with Google's `android` program (ADR 0360, step 5): the one place that
//! starts it, with the variables it gets, on a thread of its own.
//!
//! Must not depend on: the editor or the UI thread, which only stops a drawing or ends its group.
//!
//! - It builds the project and runs its code, so the project's trust is checked just before.
//! - It writes the pictures in a new folder of oso's for each drawing. Gradle, which goes on
//!   waiting for the next one, gets a register of oso's own, by which `waiting` knows it again.
//! - One drawing at a time, and none while what waits is ended ([`Place::turn`]).

use std::ffi::OsString;
use std::fs::DirBuilder;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};

use super::answer;
use super::draws::Ends;
use super::names::{self, Own};
use super::picture::{Drawn, Ended, Folder, Key, NO_PICTURE, Rest, fallen_too};
use super::pictures::Pictures;
use super::waiting::{Group, began};
use crate::git::{Ender, Long, Next, TrustedRoot};

/// The program, on `PATH`.
const PROGRAM: &str = "android";
/// The variables it gets on top of the base set: which Java, SDK and Gradle home are used.
const VARIABLES: [&str; 5] = [
    "JAVA_HOME",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "ANDROID_USER_HOME",
    "GRADLE_USER_HOME",
];
/// How long a drawing has: the first builds the whole project.
const LIMIT: Duration = Duration::from_secs(600);
/// How often one that says nothing is looked at.
const POLL: Duration = Duration::from_millis(20);
/// The most bytes read of what it says.
const MAX_SAID: usize = 4 * 1024 * 1024;
/// The most drawings remembered: a renderer that waits 10 minutes is of one of them, or is left.
const MAX_GROUPS: usize = 1000;
/// Where every oso's folder is, in the state directory, and Gradle's register in one of them.
const DIRECTORY: &str = "previews/compose";
const REGISTER: &str = "gradle";
/// What names a build, and a module of one.
const SETTINGS: [&str; 2] = ["settings.gradle.kts", "settings.gradle"];
const BUILD: [&str; 2] = ["build.gradle.kts", "build.gradle"];

const NO_PROGRAM: &str = "Google's `android` program is not on PATH. It draws Compose previews: \
                          developer.android.com/tools/agents/android-cli";
const NO_BUILD: &str =
    "No Gradle build holds this file: there is no settings.gradle above it in the project.";
const NO_MODULE: &str =
    "No build.gradle is above this file, or its folder has a name oso does not give to `android`.";
/// What is said of a preview that `android` drew, but not which picture is its.
const WHICH: &str = "`android` does not say which picture is this one. Give each @Preview of the \
                     function its own name.";

/// The most previews taken of a function's annotations that oso cannot read.
const MAX_REST: usize = 50;

/// What is said of one whose name none of the function's pictures has.
const NOT_GIVEN: &str = "`android` gave no picture of this name. If an annotation such as \
                         @PreviewLightDark stands for it, the project's version of that \
                         annotation may have other names.";

/// What is drawn: a function's `@Preview`s, in the code's order.
pub(super) struct Job {
    pub(super) trust: TrustedRoot,
    pub(super) file: PathBuf,
    /// The function, as `android` takes it.
    pub(super) function: String,
    pub(super) previews: Vec<(Key, Own)>,
}

/// How the UI thread ends the drawing that runs.
#[derive(Default)]
pub(super) struct Handle {
    stopped: AtomicBool,
    ender: Mutex<Option<Ender>>,
}

impl Ends for Handle {
    /// `SIGTERM` to its group, then `SIGKILL`.
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    fn end(&self) {
        self.stop();
        if let Some(ender) = &*locked(&self.ender) {
            ender.end();
        }
    }
}

impl Handle {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn runs(&self, ender: Option<Ender>) {
        *locked(&self.ender) = ender;
    }
}

/// This oso's folder for drawings, and whose turn it is.
pub(super) struct Place {
    pub(super) pictures: Pictures,
    turn: Mutex<()>,
    /// The drawings that ended, by which the renderer is known again.
    ended: Mutex<Vec<Group>>,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            pictures: Pictures::new(DIRECTORY),
            turn: Mutex::default(),
            ended: Mutex::default(),
        }
    }
}

impl Place {
    /// Waits until nothing is drawn or ended, and holds the others back.
    pub(super) fn turn(&self) -> MutexGuard<'_, ()> {
        locked(&self.turn)
    }

    /// Gradle's register, once there was a drawing.
    pub(super) fn register(&self) -> Option<PathBuf> {
        self.pictures.path().map(|own| own.join(REGISTER))
    }

    /// The groups its drawings were in, the last ones.
    pub(super) fn groups(&self) -> Vec<Group> {
        locked(&self.ended).clone()
    }

    fn ended(&self, group: Group) {
        let mut ended = locked(&self.ended);
        ended.push(group);
        let over = ended.len().saturating_sub(MAX_GROUPS);
        ended.drain(..over);
    }

    /// Removes the folder at oso's exit, whoever still holds it.
    pub(super) fn remove(&self) {
        self.pictures.remove();
    }
}

/// What a drawing is started from.
pub(super) struct Tool {
    program: Result<Executable, String>,
    /// Its first arguments, of a test's: a script.
    first: Vec<OsString>,
    state: Option<PathBuf>,
    limit: Duration,
}

impl Tool {
    /// The person's, for a project at `root`, from which no program is taken. It looks at the disk.
    fn find(root: &Path) -> Self {
        Self {
            program: android(dev_android(), root).map_err(|_| NO_PROGRAM.to_owned()),
            first: Vec::new(),
            state: oso_platform::privacy::state_dir(),
            limit: LIMIT,
        }
    }

    /// A test's: `/bin/sh` runs `script`.
    #[cfg(test)]
    pub(super) fn fake(script: &Path, state: &Path, limit: Duration) -> Self {
        Self {
            program: Executable::absolute("/bin/sh").map_err(|e| e.to_string()),
            first: vec![script.into()],
            state: Some(state.to_owned()),
            limit,
        }
    }
}

/// `stand_in` if there is one, and then never the person's `android`, also if the stand-in cannot be
/// run.
fn android(stand_in: Option<OsString>, root: &Path) -> std::io::Result<Executable> {
    match stand_in {
        Some(path) => Executable::absolute(path),
        None => Executable::from_path(PROGRAM, Some(root)),
    }
}

/// A dev build's end-to-end flow's stand-in, at the absolute path `OSO_DEV_ANDROID` names, as
/// `PATH` is the platform's own and cannot be given to an instance.
#[cfg(feature = "dev")]
fn dev_android() -> Option<OsString> {
    std::env::var_os("OSO_DEV_ANDROID")
}

#[cfg(not(feature = "dev"))]
fn dev_android() -> Option<OsString> {
    None
}

/// Draws `job` on a thread of its own, and gives `ended` what it came to, with the folder its
/// pictures are in.
pub(super) fn start(
    job: Job,
    place: Arc<Place>,
    ended: impl FnOnce(Ended, Option<Arc<Folder>>) + Send + 'static,
) -> Result<Arc<Handle>, String> {
    let handle = Arc::new(Handle::default());
    let theirs = Arc::clone(&handle);
    thread::Builder::new()
        .name("oso-preview-draw".into())
        .spawn(move || {
            let tool = Tool::find(job.trust.path());
            let draws = |folder: &mut _| {
                draw(&job, &tool, &place, &theirs, folder).unwrap_or_else(|failed| failed)
            };
            let (drew, folder) = fallen_too(draws);
            ended(drew, folder);
        })
        .map_err(|e| format!("The drawing could not start: {e}"))?;
    Ok(handle)
}

/// Draws `job`, its pictures in a new `folder`.
pub(super) fn draw(
    job: &Job,
    tool: &Tool,
    place: &Place,
    handle: &Handle,
    folder: &mut Option<Arc<Folder>>,
) -> Result<Ended, Ended> {
    let failed = |why: String| Ended::Failed(why);
    let _turn = place.turn();
    if handle.stopped() {
        return Err(Ended::Stopped);
    }
    let program = tool.program.as_ref().map_err(|why| failed(why.clone()))?;
    let (root, module) = module_of(&job.file, job.trust.path()).map_err(|e| failed(e.into()))?;
    let state = tool.state.as_deref();
    let register = (place.pictures.directory(state).map_err(failed)?.path()).join(REGISTER);
    (DirBuilder::new().recursive(true).mode(0o700))
        .create(&register)
        .map_err(|e| failed(format!("oso's folder for Gradle could not be made: {e}")))?;
    let made = place.pictures.next(state).map_err(failed)?;
    let out = made.0.clone();
    *folder = Some(made);
    let mut args = tool.first.clone();
    args.extend(arguments(&job.function, &module, &out, &register));
    let text = run(program, &args, &root, job, (tool.limit, handle), place)?;
    let drawn = answer::read(&text, &out).map_err(Ended::Failed)?;
    let (own, rest) = told_apart(job, drawn);
    // A function whose previews only the drawing tells has none to say that of.
    if own.is_empty() && rest.is_empty() {
        return Err(Ended::Failed(NO_PICTURE.into()));
    }
    Ok(Ended::Drew(own, rest))
}

/// Everything `android` is given: no shell reads it, and what comes from the project is plain.
fn arguments(function: &str, module: &str, out: &Path, register: &Path) -> Vec<OsString> {
    let mut registry = OsString::from("-Dorg.gradle.daemon.registry.base=");
    registry.push(register);
    let words = ["--no-metrics", "preview", "render", "--daemon"];
    (words.into_iter())
        .chain(["--format", "json", "--fqn", function, "--output"])
        .map(OsString::from)
        .chain([out.into(), module.into(), "--".into(), registry])
        .chain([
            // Should oso not end it, it ends by itself after 10 minutes.
            "-Dorg.gradle.daemon.idletimeout=600000".into(),
            // The Android plugin says which part of the SDK is missing, and fetches none.
            "-Pandroid.builder.sdkDownload=false".into(),
        ])
        .collect()
}

/// Runs `program` in `root` to its end, and gives what it wrote.
fn run(
    program: &Executable,
    args: &[OsString],
    root: &Path,
    job: &Job,
    (limit, handle): (Duration, &Handle),
    place: &Place,
) -> Result<String, Ended> {
    let not_started = |why: String| Ended::Failed(format!("`android` did not start: {why}"));
    let now = SystemTime::now();
    let child = spawn(program, args, root, &job.trust).map_err(not_started)?;
    let leader = child.id();
    let from = began(leader, now, process::start_time);
    let mut long = Long::adopt(child, None).map_err(|e| not_started(e.to_string()))?;
    handle.runs(Some(long.ender()));
    let begun = Instant::now();
    let (mut said, mut late, mut over) = (Vec::new(), false, false);
    let ended = loop {
        if handle.stopped() || job.trust.revoked() {
            long.stop();
        } else if begun.elapsed() >= limit {
            late = true;
            long.stop();
        }
        match long.next(POLL) {
            Ok(Next::Out(piece)) => {
                let room = MAX_SAID.saturating_sub(said.len());
                if piece.len() > room {
                    over = true;
                    long.stop();
                }
                said.extend_from_slice(&piece[..room.min(piece.len())]);
            }
            Ok(Next::Quiet) => {}
            Ok(Next::Ended(_)) => break Ok(()),
            Err(e) => break Err(e.to_string()),
        }
    };
    // Reaped: its number may be another's by now.
    handle.runs(None);
    place.ended(Group {
        leader,
        from,
        until: SystemTime::now(),
    });
    if late {
        let minutes = limit.as_secs() / 60;
        return Err(Ended::Failed(format!(
            "The drawing took over {minutes} minutes and was ended."
        )));
    }
    if over {
        let why = "`android` wrote more than oso reads, and was ended.";
        return Err(Ended::Failed(why.into()));
    }
    if long.stopped() {
        return Err(Ended::Stopped);
    }
    ended.map_err(Ended::Failed)?;
    Ok(String::from_utf8_lossy(&said).into_owned())
}

/// Starts `program` with `args` in `root`, for the project `trust` stands for, whose trust is
/// checked just before: with no shell, in a process group of its own, its input closed.
fn spawn(
    program: &Executable,
    args: &[OsString],
    root: &Path,
    trust: &TrustedRoot,
) -> Result<Child, String> {
    // The last thing before the start.
    trust.check()?;
    process::spawn(&Spawn {
        executable: program,
        args,
        cwd: Some(root),
        project: Some(trust.path()),
        inherit: &VARIABLES,
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: true,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        // They name the project's code.
        args_logged: false,
    })
    .map_err(|e| e.to_string())
}

/// The folder of the Gradle build that holds `file`, and the module it is in: the nearest of each
/// above it, none outside the project at `project`.
fn module_of(file: &Path, project: &Path) -> Result<(PathBuf, String), &'static str> {
    let above = || (file.ancestors().skip(1)).take_while(|folder| folder.starts_with(project));
    let nearest = |names: [&str; 2]| {
        above().find(|folder| names.iter().any(|name| folder.join(name).is_file()))
    };
    let root = nearest(SETTINGS).ok_or(NO_BUILD)?;
    let module = nearest(BUILD).ok_or(NO_MODULE)?;
    let module = names::module(root, module).ok_or(NO_MODULE)?;
    Ok((root.to_owned(), module))
}

/// Which of what was `drawn` is each preview's of `job`.
fn told_apart(job: &Job, mut drawn: Vec<answer::Preview>) -> (Vec<(Key, Drawn)>, Vec<Rest>) {
    drawn.retain(|preview| preview.function == job.function);
    let ids: Vec<&str> = drawn.iter().map(|preview| preview.id.as_str()).collect();
    let own: Vec<Own> = job.previews.iter().map(|(_, own)| own.clone()).collect();
    let places = names::matched(&job.function, &own, &ids);
    let rest = (names::rest(&job.function, &own, &places, &ids).into_iter())
        .take(MAX_REST)
        .map(|(name, at)| (name, drawn[at].drawn.clone()))
        .collect();
    let own = (job.previews.iter().zip(places))
        .map(|((key, own), place)| {
            let why = match own {
                Own::Name(name) if !names::is_given(&job.function, name, &ids) => NOT_GIVEN,
                _ => WHICH,
            };
            let its = place.map(|place| drawn[place].drawn.clone());
            (
                key.clone(),
                its.unwrap_or_else(|| Drawn::Failed(why.into())),
            )
        })
        .collect();
    (own, rest)
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
