//! Drawing a SwiftUI preview on the Mac (ADR 0360, step 6), on a thread of its own: the changed
//! copies, the build, and the picture from the built app.
//!
//! Must not depend on: the editor or the UI thread, which only stops a drawing or leaves it.
//!
//! - One drawing at a time, so that the next waits until all of the last has ended.
//! - The picture is written in a folder of this oso's, as the build's own is for whoever builds next.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

use super::again::Last;
use super::build::{self, Failed, Handle, Tool};
use super::build_dir::{BUILDS, BuildDir};
use super::copies::{self, Not, Wanted};
use super::drawing::{self, Picture, Run, Tools};
use super::picture::{Drawn, Ended, Folder, Key, fallen_too};
use super::pictures::Pictures;
use crate::git::TrustedRoot;

pub(super) use super::build::Target;
pub(super) use super::scheme::{Offers, offers};

/// Where every oso's pictures are, in the state directory.
const PICTURES: &str = "previews/pictures";
/// How long after its start oso looks for old build folders, so that it has started by then.
const START: Duration = Duration::from_secs(30);

const OUTSIDE: &str = "The file is not in the project's folder.";

/// What is drawn: one preview, as the file on disk has it.
pub(super) struct Job {
    pub(super) trust: TrustedRoot,
    pub(super) target: Arc<Target>,
    pub(super) file: PathBuf,
    /// The preview's text, and how many of the same text stand before it.
    pub(super) text: String,
    pub(super) nth: usize,
    pub(super) key: Key,
    /// How many pixels a point has.
    pub(super) scale: u8,
}

/// This oso's folder for pictures, and whose turn it is.
pub(super) struct Place {
    pictures: Pictures,
    /// What is known of the builds, for the one whose turn it is: by the build folder, the last used last.
    turn: Mutex<Vec<(PathBuf, Last)>>,
}

/// Of how many build folders the builds are remembered, some MB each.
const MAX_LASTS: usize = 2;

fn last_of<'a>(lasts: &'a mut Vec<(PathBuf, Last)>, folder: &Path) -> &'a mut Last {
    let at = lasts.iter().position(|(of, _)| of == folder);
    let own = at.map_or_else(
        || (folder.to_owned(), Last::default()),
        |at| lasts.remove(at),
    );
    if lasts.len() >= MAX_LASTS {
        lasts.remove(0);
    }
    lasts.push(own);
    let at = lasts.len() - 1;
    &mut lasts[at].1
}

impl Default for Place {
    fn default() -> Self {
        Self {
            pictures: Pictures::new(PICTURES),
            turn: Mutex::default(),
        }
    }
}

impl Place {
    /// Removes the pictures at oso's exit.
    pub(super) fn remove(&self) {
        self.pictures.remove();
    }
}

/// Draws `job` on a thread of its own, and gives `ended` what it came to, with the folder its
/// picture is in.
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
            let tools = Tool::find().and_then(|xcrun| {
                let state = oso_platform::privacy::state_dir();
                let state = state.ok_or("oso has no state directory")?;
                Ok(Tools { xcrun, state })
            });
            let tools = match tools {
                Ok(tools) => tools,
                Err(why) => return ended(Ended::Failed(why), None),
            };
            let draws =
                |folder: &mut _| told(&job.key, draw(&job, &tools, &place, &theirs, folder));
            let (drew, folder) = fallen_too(draws);
            ended(drew, folder);
            BUILDS.sweep(&tools.state, SystemTime::now());
        })
        .map_err(|e| format!("The drawing could not start: {e}"))?;
    Ok(handle)
}

/// Removes the build folders that were not used for long, on a thread, some time after oso's start.
pub(in crate::app) fn sweep_after_start() {
    let sweep = || {
        thread::sleep(START);
        if let Some(state) = oso_platform::privacy::state_dir() {
            BUILDS.sweep(&state, SystemTime::now());
        }
    };
    if let Err(e) = (thread::Builder::new().name("oso-preview-sweep".into())).spawn(sweep) {
        log::warn!("old build folders of the previews stay: {e}");
    }
}

fn told(key: &Key, drew: Result<PathBuf, Failed>) -> Ended {
    match drew {
        Ok(picture) => Ended::Drew(vec![(key.clone(), Drawn::Picture(picture))]),
        Err(Failed::Stopped) => Ended::Stopped,
        Err(Failed::Because(why)) => Ended::Failed(why),
        Err(Failed::Scheme(why)) => Ended::OtherScheme(why),
    }
}

/// Draws `job` to a file in a new `folder`.
fn draw(
    job: &Job,
    tools: &Tools,
    place: &Place,
    handle: &Handle,
    folder: &mut Option<Arc<Folder>>,
) -> Result<PathBuf, Failed> {
    let mut lasts = place.turn.lock().unwrap_or_else(PoisonError::into_inner);
    let stopped = || handle.stopped() || job.trust.revoked();
    if stopped() {
        return Err(Failed::Stopped);
    }
    let root = job.trust.path();
    let wanted = Wanted {
        file: within(&job.file, root).ok_or(Failed::Because(OUTSIDE.into()))?,
        text: job.text.clone(),
        nth: job.nth,
    };
    let out = (place.pictures.next(Some(&tools.state))).map_err(Failed::Because)?;
    let to = out.0.join("picture.png");
    *folder = Some(out);
    let target = &job.target;
    let own = BuildDir::take(
        &tools.state,
        &target.dir.join(&target.project),
        &target.scheme,
    )
    .map_err(Failed::Because)?;
    let made = copies::make(root, &wanted, &own.copies, &stopped).map_err(|not| match not {
        Not::Stopped => Failed::Stopped,
        Not::Because(why) => Failed::Because(why),
    })?;
    let overlay = (&own, made.overlay.as_path());
    own.begins().map_err(Failed::Because)?;
    // One that did not end by itself leaves its number, whatever the files say.
    let last = last_of(&mut lasts, own.path());
    let begun = SystemTime::now();
    let built = build::build(
        &tools.xcrun,
        target,
        &job.trust,
        overlay,
        last.begins(),
        handle,
    )?;
    if copies::unchanged(root, &made.texts) {
        own.same();
        if built.is_ok() {
            last.went(&own.data(), begun);
        }
    }
    built?;
    let picture = Picture {
        function: &made.function,
        scale: job.scale,
        to: &to,
    };
    let by = Run {
        trust: &job.trust,
        handle,
    };
    drawing::draw(tools, &own, &picture, by)?;
    Ok(to)
}

/// `file` from the project's `root`, as the project's walk names it.
fn within(file: &Path, root: &Path) -> Option<String> {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let inside = match file.strip_prefix(root) {
        Ok(inside) => inside.to_owned(),
        Err(_) => (real(file)?.strip_prefix(real(root)?).ok()?).to_owned(),
    };
    inside.to_str().map(str::to_owned)
}

#[cfg(test)]
mod tests;
