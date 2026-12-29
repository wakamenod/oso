//! Building an app with the changed copies of its files (ADR 0360, step 6), and the one place that
//! starts what a SwiftUI drawing needs, on the drawing's thread.
//!
//! Must not depend on: the editor or the UI thread, which only stops a build or leaves it.
//!
//! - It builds the project and runs its build steps, so the project's trust is checked just before.
//! - What it starts ends with it, as `family` says: after a stop, and what a build that ended left.
//! - It builds into oso's own directory, for Debug and this Mac or the iPhone's simulator, and signs nothing.
//! - **Xcode may fetch the packages the project names,** in the versions of its `Package.resolved`
//!   alone, which a build for a drawing does not change.
//! - An error is the first one the compiler gave, with the person's own file and line.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{self, Carried, Child, Executable, Sink, Source, Spawn};

use super::build_dir::BuildDir;
use super::draws::Ends;
use super::family::Family;
use super::picture::On;
use super::steps::Steps;
use crate::app::device::simctl::{self, own_set::Model};
use crate::git::{Long, Next, TrustedRoot, printable};

/// How long a build has.
const LIMIT: Duration = Duration::from_secs(600);
/// How often one that says nothing is looked at.
const POLL: Duration = Duration::from_millis(20);
/// The most bytes read of a line, and the most characters said of an error.
const MAX_LINE: usize = 8 * 1024;
const MAX_SAID: usize = 400;
/// The person's choice of an Xcode, on top of the base variables.
const VARIABLES: [&str; 1] = ["DEVELOPER_DIR"];

const NOT_RESOLVED: &str = "The project's Package.resolved is missing or does not fit its packages. \
     Build the project in Xcode once, which writes it.";

/// What is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    /// The folder of the project or the workspace.
    pub(super) dir: PathBuf,
    /// Its name there, with the extension.
    pub(super) project: String,
    pub(super) workspace: bool,
    pub(super) scheme: String,
}

/// Why there is no app.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failed {
    Stopped,
    Because(String),
    /// Another scheme may do.
    Scheme(String),
    /// The scheme does not build for it.
    NotFor(On),
    /// The person's word is needed first, to make this simulator.
    Asks(Model),
}

/// How the UI thread ends what a drawing runs.
#[derive(Default)]
pub(super) struct Handle {
    stopped: AtomicBool,
    family: Mutex<Option<Family>>,
    /// The same for its calls of `simctl`.
    pub(super) simctl: simctl::Handle,
}

impl Ends for Handle {
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.simctl.stop();
    }

    fn end(&self) {
        self.stop();
        self.simctl.end();
        if let Some(family) = &mut *locked(&self.family) {
            family.leave();
        }
    }
}

impl Handle {
    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Does `act` with what runs, if anything does.
    fn with<T>(&self, act: impl FnOnce(&mut Family) -> T) -> Option<T> {
        locked(&self.family).as_mut().map(act)
    }
}

/// Ends what runs if the thread that runs it falls. What the build started is found below the build
/// alone, so it is looked for and asked to end at once, while the build still runs. Then it is ended as
/// after a stop, with `SIGKILL` for what goes on, on a thread of its own, as no later drawing or exit does.
struct Fallen<'a>(&'a Handle);

impl Drop for Fallen<'_> {
    fn drop(&mut self) {
        // There is none after a run that came to its end.
        let Some(mut family) = locked(&self.0.family).take() else {
            return;
        };
        family.leave();
        let ends = move || {
            family.end_rest(Instant::now());
            while !family.ended(Instant::now()) {
                thread::sleep(POLL);
            }
        };
        if let Err(e) = (thread::Builder::new().name("oso-preview-end".into())).spawn(ends) {
            log::error!("what a fallen drawing left was only asked to end: {e}");
        }
    }
}

/// What starts Apple's tools.
pub(super) struct Tool {
    program: Executable,
    /// Its first arguments, of a test's: a script.
    first: Vec<OsString>,
    limit: Duration,
    /// Set over its environment.
    set: Vec<(&'static str, OsString)>,
}

impl Tool {
    /// `xcrun`, which finds the tools of the person's Xcode.
    pub(super) fn find() -> Result<Self, String> {
        let program = xcrun(dev_xcrun())
            .map_err(|e| format!("Apple's developer tools are not there: {e}"))?;
        Ok(Self {
            program,
            first: Vec::new(),
            limit: LIMIT,
            set: Vec::new(),
        })
    }

    /// The program at `path`, which has `limit` and its home in `home`.
    pub(super) fn at(path: &Path, home: &Path, limit: Duration) -> Result<Self, String> {
        Ok(Self {
            program: Executable::absolute(path).map_err(|e| e.to_string())?,
            first: Vec::new(),
            limit,
            set: vec![("HOME", home.into()), ("CFFIXED_USER_HOME", home.into())],
        })
    }

    /// The same with `limit`, if its own is not shorter.
    pub(super) fn within(&self, limit: Duration) -> Self {
        Self {
            program: self.program.clone(),
            first: self.first.clone(),
            limit: self.limit.min(limit),
            set: self.set.clone(),
        }
    }

    /// A test's: `/bin/sh` runs `script`.
    #[cfg(test)]
    pub(super) fn fake(script: &Path, limit: Duration) -> Self {
        Self {
            program: Executable::absolute("/bin/sh").unwrap(),
            first: vec![script.into()],
            limit,
            set: Vec::new(),
        }
    }
}

/// What starts Apple's tools: `stand_in` if there is one, and then never the real one, also if the
/// stand-in cannot be run.
fn xcrun(stand_in: Option<OsString>) -> std::io::Result<Executable> {
    Executable::absolute(stand_in.unwrap_or_else(|| "/usr/bin/xcrun".into()))
}

/// A dev build's end-to-end flow's stand-in, at the absolute path `OSO_DEV_XCRUN` names.
#[cfg(feature = "dev")]
fn dev_xcrun() -> Option<OsString> {
    std::env::var_os("OSO_DEV_XCRUN")
}

#[cfg(not(feature = "dev"))]
fn dev_xcrun() -> Option<OsString> {
    None
}

/// Builds `target` of the project `trust` stands for in `place`, with the files of `overlay`, and gives
/// `steps` its log. It says how that went if `xcodebuild` ended by itself.
///
/// # Errors
///
/// Why it did not: it never started, or it was ended by a stop, lost trust, its time limit or a signal.
pub(super) fn build(
    tool: &Tool,
    target: &Target,
    trust: &TrustedRoot,
    (place, overlay): (&BuildDir, &Path),
    steps: &mut Steps,
    handle: &Handle,
) -> Result<Result<(), Failed>, Failed> {
    let args = arguments(target, place, overlay).map_err(Failed::Because)?;
    let mut errors = Errors::new(trust.path(), place.on);
    let done = run(tool, &args, (&target.dir, trust), handle, &mut |piece| {
        errors.take(piece);
        steps.take(piece);
    })?;
    match done {
        Some(0) => Ok(Ok(())),
        Some(_) => Ok(Err(errors.failed())),
        None => Err(errors.failed()),
    }
}

/// Everything `xcodebuild` is given: no shell reads it.
fn arguments(target: &Target, place: &BuildDir, overlay: &Path) -> Result<Vec<OsString>, String> {
    for name in [&target.project, &target.scheme] {
        if name.is_empty() || name.starts_with('-') || name.contains(char::is_control) {
            let name = printable(name, 60);
            return Err(format!("oso does not give the name {name} to xcodebuild."));
        }
    }
    // Xcode reads a setting as words, in which these say something.
    let overlay = (overlay.to_str())
        .filter(|path| !path.contains(['"', '\'', '\\', '$']) && !path.contains(char::is_control))
        .ok_or("oso's state directory has a name that Xcode would read as something else.")?;
    let kind = match target.workspace {
        true => "-workspace",
        false => "-project",
    };
    let (arch, flag) = (arch(), place.flag());
    let places: Vec<OsString> = match place.on {
        On::Mac => vec![format!("platform=macOS,arch={arch}").into()],
        // Names none, so that no simulator is started or asked for.
        On::IPhone => vec![
            "generic/platform=iOS Simulator".into(),
            format!("ARCHS={arch}").into(),
        ],
    };
    let mut args: Vec<OsString> = [
        "xcodebuild",
        kind,
        &target.project,
        "-scheme",
        &target.scheme,
    ]
    .map(OsString::from)
    .into();
    args.extend(["-configuration", "Debug", "-derivedDataPath"].map(OsString::from));
    args.extend([place.data().into(), "-destination".into()]);
    args.extend(places);
    args.extend([
        // Puts the app's code in a library, which the drawing program loads.
        "ENABLE_DEBUG_DYLIB=YES".into(),
        "CODE_SIGNING_ALLOWED=NO".into(),
        format!("OTHER_SWIFT_FLAGS=$(inherited) -vfsoverlay \"{overlay}\" {flag}").into(),
        "-disableAutomaticPackageResolution".into(),
        "build".into(),
    ]);
    Ok(args)
}

/// This Mac's, as Apple's tools call it.
pub(super) fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    }
}

/// Runs `tool` to its end, giving `each` what it writes, and says its exit code, `None` if a signal
/// ended it. All it started has ended by then, or was asked to in vain.
pub(super) fn run(
    tool: &Tool,
    args: &[OsString],
    (dir, trust): (&Path, &TrustedRoot),
    handle: &Handle,
    each: &mut dyn FnMut(&[u8]),
) -> Result<Option<i32>, Failed> {
    let name = args.first().map(|name| name.to_string_lossy().into_owned());
    let name = name.unwrap_or_default();
    let not_started = |why: String| Failed::Because(format!("{name} did not start: {why}"));
    if handle.stopped() {
        return Err(Failed::Stopped);
    }
    let mut child = spawn(tool, args, dir, trust).map_err(not_started)?;
    let family = match process::start_time(child.id()) {
        Ok(at) => at.map(|at| Family::of(Carried::new(child.id(), at))),
        // Nothing it starts could be told from another's.
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(not_started(e.to_string()));
        }
    };
    let mut long = Long::adopt(child, None).map_err(|e| not_started(e.to_string()))?;
    // None of one that has ended already.
    *locked(&handle.family) = family;
    // Dropped before `long`, which ends the build itself.
    let _fallen = Fallen(handle);
    let begun = Instant::now();
    let mut late = false;
    let ended = loop {
        let now = Instant::now();
        late |= now.duration_since(begun) >= tool.limit;
        let over = late || handle.stopped() || trust.revoked();
        handle.with(|family| {
            if over {
                family.end(now);
                family.ended(now);
            } else {
                family.look(now);
            }
        });
        match long.next(POLL) {
            Ok(Next::Out(piece)) => each(&piece),
            Ok(Next::Quiet) => {}
            Ok(Next::Ended(status)) => break Ok(status),
            Err(e) => break Err(e.to_string()),
        }
    };
    // What it left, in groups of their own.
    handle.with(|family| family.end_rest(Instant::now()));
    while !handle
        .with(|family| family.ended(Instant::now()))
        .unwrap_or(true)
    {
        thread::sleep(POLL);
    }
    *locked(&handle.family) = None;
    if handle.stopped() || trust.revoked() {
        return Err(Failed::Stopped);
    }
    if late {
        let took = tool.limit.as_secs();
        let why = format!("{name} took over {took} seconds and was ended.");
        return Err(Failed::Because(why));
    }
    ended.map(|status| status.code()).map_err(Failed::Because)
}

/// Starts it with `args` in `dir`, for the project `trust` stands for, whose trust is checked just
/// before: with no shell, in a process group of its own, its input closed.
fn spawn(tool: &Tool, args: &[OsString], dir: &Path, trust: &TrustedRoot) -> Result<Child, String> {
    let args: Vec<OsString> = tool.first.iter().chain(args).cloned().collect();
    let set: Vec<(&str, &OsStr)> = (tool.set.iter())
        .map(|(name, value)| (*name, value.as_os_str()))
        .collect();
    // The last thing before the start.
    trust.check()?;
    process::spawn(&Spawn {
        executable: &tool.program,
        args: &args,
        cwd: Some(dir),
        project: Some(trust.path()),
        inherit: &VARIABLES,
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: true,
        own_session: false,
        set: &set,
        terminal: None,
        pass_fd: None,
        // They name the project's own.
        args_logged: false,
    })
    .map_err(|e| e.to_string())
}

/// The first error in what a build writes, read as it comes.
struct Errors {
    /// What a path in the project begins with, as Xcode may write it.
    roots: Vec<String>,
    line: Vec<u8>,
    /// The first of the compiler's, with its place, and the first of any other.
    placed: Option<String>,
    other: Option<String>,
    /// The next line says more of `other`.
    goes_on: bool,
    on: On,
    not_for_it: bool,
    no_scheme: bool,
    not_resolved: bool,
}

impl Errors {
    fn new(root: &Path, on: On) -> Self {
        let root = format!("{}/", root.display());
        let short = root.strip_prefix("/private").map(str::to_owned);
        Self {
            roots: std::iter::once(root.clone()).chain(short).collect(),
            line: Vec::new(),
            placed: None,
            other: None,
            goes_on: false,
            on,
            not_for_it: false,
            no_scheme: false,
            not_resolved: false,
        }
    }

    fn take(&mut self, piece: &[u8]) {
        for part in piece.split_inclusive(|byte| *byte == b'\n') {
            let room = MAX_LINE.saturating_sub(self.line.len());
            self.line.extend_from_slice(&part[..part.len().min(room)]);
            if part.ends_with(b"\n") {
                self.read_line();
            }
        }
    }

    fn read_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        self.not_for_it |= line.contains("Unable to find a destination matching");
        self.no_scheme |= line.contains("does not contain a scheme named");
        self.not_resolved |= line.contains("when automatic dependency resolution is disabled");
        if self.goes_on && !line.is_empty() {
            self.goes_on = false;
            let other = self.other.take().unwrap_or_default();
            let whole = printable(&format!("{other} {}", line.trim_start()), MAX_SAID);
            self.other = Some(whole);
        }
        let Some((place, why)) = line.split_once("error: ") else {
            return;
        };
        let place = place.trim_end().trim_end_matches(':');
        let numbers = |place: &str| {
            let mut parts = place.rsplit(':');
            let number = |part: Option<&str>| part.is_some_and(|part| part.parse::<u32>().is_ok());
            number(parts.next()) && number(parts.next()) && parts.next().is_some()
        };
        if place.starts_with('/') && numbers(place) {
            let of_root = self
                .roots
                .iter()
                .find_map(|root| place.strip_prefix(root.as_str()));
            let place = of_root.unwrap_or(place);
            (self.placed).get_or_insert_with(|| printable(&format!("{place}: {why}"), MAX_SAID));
        } else if self.other.is_none() {
            self.other = Some(printable(why, MAX_SAID));
            self.goes_on = why.ends_with(':');
        }
    }

    /// How the build failed.
    fn failed(mut self) -> Failed {
        self.read_line();
        match self.no_scheme {
            _ if self.not_for_it => Failed::NotFor(self.on),
            true => Failed::Scheme(self.said()),
            false => Failed::Because(self.said()),
        }
    }

    /// Why the build failed.
    fn said(mut self) -> String {
        self.read_line();
        if self.not_resolved {
            return NOT_RESOLVED.into();
        }
        (self.placed.or(self.other))
            .unwrap_or_else(|| "The build failed and named no error.".into())
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
