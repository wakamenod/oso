//! Drawing a SwiftUI preview on the Mac or in oso's own simulator (ADR 0360, steps 6 and 7), on a thread of its own: the changed
//! copies, the build, and the picture from the built app.
//!
//! Must not depend on: the editor or the UI thread, which only stops a drawing or leaves it.
//!
//! - **After the person's save of one file,** its picture may come from that file built alone (step 6c). The
//!   whole build always runs after it, and its picture counts.
//! - One drawing at a time, so that the next waits until all of the last has ended.
//! - The picture is written in a folder of this oso's, as the build's own is for whoever builds next.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

use oso_platform::file_meta::open_regular_here;

use super::again::Last;
use super::build::{self, Failed, Handle, Tool};
use super::build_dir::{BUILDS, BuildDir};
use super::copies::{self, Not, Wanted};
use super::drawing::{self, Picture, Run, Tools};
use super::phone::{Phone, Phones, Turn};
use super::picture::{As, Drawn, Ended, Folder, Key, Kind, On, Tells, fallen_too};
use super::pictures::Pictures;
use crate::app::device::simctl::own_set::Model;
use crate::git::TrustedRoot;

pub(super) use super::build::Target;
pub(super) use super::scheme::{Offers, offers};

/// Where every oso's pictures are, in the state directory.
const PICTURES: &str = "previews/pictures";
/// How long after its start oso looks for old build folders, so that it has started by then.
const START: Duration = Duration::from_secs(30);

/// The largest pictures that are compared.
const MAX_COMPARED: u64 = 64 * 1024 * 1024;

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
    /// The one file the person saved, if that is why it is drawn: then the picture of that file built
    /// alone may come first.
    pub(super) edited: Option<PathBuf>,
    pub(super) drawn_as: As,
    /// The iPhone or iPad that the person picked, if they did.
    pub(super) picked: Option<Model>,
    /// The simulator that the person agreed to, if there is none yet.
    pub(super) makes: Option<Model>,
}

/// Gets what is known before the drawing has ended.
type Telling<'a> = &'a dyn Fn(Tells);

/// This oso's folder for pictures, and whose turn it is.
pub(super) struct Place {
    pictures: Pictures,
    pub(super) phones: Phones,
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
            phones: Phones::default(),
            turn: Mutex::default(),
        }
    }
}

impl Place {
    /// Removes the pictures at oso's exit, and begins to shut the simulator down.
    pub(super) fn remove(&self) {
        self.phones.leave();
        self.pictures.remove();
    }
}

/// Draws `job` on a thread of its own, and gives `ended` what it came to, with the folder its
/// picture is in. Before that, `tells` may get a picture that is still to be checked.
pub(super) fn start(
    job: Job,
    place: Arc<Place>,
    tells: impl Fn(Tells) + Send + 'static,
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
            let draws = |folder: &mut _| {
                let drew = draw(&job, &tools, (&place, folder), &theirs, &tells);
                told(&job.key, drew)
            };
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
        super::simulator::shut_down_left();
    };
    if let Err(e) = (thread::Builder::new().name("oso-preview-sweep".into())).spawn(sweep) {
        log::warn!("old build folders of the previews stay: {e}");
    }
}

pub(super) fn told(key: &Key, drew: Result<Option<PathBuf>, Failed>) -> Ended {
    match drew {
        Ok(None) => Ended::Same(key.clone()),
        Ok(Some(picture)) => Ended::Drew(vec![(key.clone(), Drawn::Picture(picture))], Vec::new()),
        Err(Failed::Stopped) => Ended::Stopped,
        Err(Failed::Because(why)) => Ended::Failed(why),
        Err(Failed::Scheme(why)) => Ended::OtherScheme(why),
        Err(Failed::NotFor(on)) => Ended::NotFor(on),
        Err(Failed::Asks(model)) => Ended::Asks(model),
    }
}

/// Draws `job` to a file in a new `folder`. `None` if that is the picture that `tells` got.
pub(super) fn draw(
    job: &Job,
    tools: &Tools,
    (place, folder): (&Place, &mut Option<Arc<Folder>>),
    handle: &Handle,
    tells: Telling<'_>,
) -> Result<Option<PathBuf>, Failed> {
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
    *folder = Some(Arc::clone(&out));
    let target = &job.target;
    let own = BuildDir::take(
        &tools.state,
        &target.dir.join(&target.project),
        &target.scheme,
        job.drawn_as.on,
    )
    .map_err(Failed::Because)?;
    // Before the build, as it turns on meanwhile, and the person may have to be asked.
    let models = (job.picked.as_ref(), job.makes.as_ref());
    let turn = (job.drawn_as.on == On::IPhone)
        .then(|| (place.phones).take(&tools.state, models, &handle.simctl))
        .transpose()?;
    let phone = turn.as_ref().and_then(Turn::phone);
    let waits = |waits| tells(Tells::Waits(waits));
    let ready = || {
        phone.map_or(Ok(()), |phone| {
            phone.wait(job.drawn_as.large, &handle.simctl, &waits)
        })
    };
    let begun = SystemTime::now();
    let made = copies::make(root, &wanted, &own.copies, &stopped).map_err(|not| match not {
        Not::Stopped => Failed::Stopped,
        Not::Because(why) => Failed::Because(why),
    })?;
    let by = Run {
        trust: &job.trust,
        handle,
    };
    let last = last_of(&mut lasts, own.path());
    let first = alone(
        job,
        tools,
        (&own, last),
        (&made.function, &out),
        (phone, &ready),
        by,
    )?;
    if let Some(first) = &first {
        tells(Tells::Quick(first.clone(), Arc::clone(&out)));
    }
    own.begins().map_err(Failed::Because)?;
    // One that did not end by itself leaves its number, whatever the files say.
    let built = build::build(
        &tools.xcrun,
        target,
        &job.trust,
        (&own, made.overlay.as_path()),
        last.begins(),
        handle,
    )?;
    if copies::unchanged(root, &made.texts) {
        own.same();
    }
    built?;
    last.went(&own.data(), begun);
    let picture = Picture {
        function: &made.function,
        scale: job.scale,
        to: &to,
        again: None,
        phone,
        wide: job.drawn_as.wide,
    };
    ready()?;
    drawing::draw(tools, &own, &picture, by).map(|()| out.note_changing(&to))?;
    let same = first.is_some_and(|first| all_same(&first, &to));
    Ok((!same).then_some(to))
}

/// Whether the drawing to `to` gave what the one to `first` did.
fn all_same(first: &Path, to: &Path) -> bool {
    let as_first = |kind: Kind| {
        let other = kind.file(to);
        !other.exists() || same_bytes(&kind.file(first), &other)
    };
    same_bytes(first, to) && Kind::OTHERS.into_iter().all(as_first)
}

/// Draws `function` in `folder` once only the edited file is built again. `None` if only the whole build
/// can say what it looks like: an error or a crash here is not told, as the edit may need other files.
fn alone(
    job: &Job,
    tools: &Tools,
    (own, last): (&BuildDir, &Last),
    (function, folder): (&str, &Folder),
    (phone, ready): (Option<&Phone>, &dyn Fn() -> Result<(), Failed>),
    by: Run<'_>,
) -> Result<Option<PathBuf>, Failed> {
    let root = job.trust.path();
    let edited = job.edited.as_ref().and_then(|file| within(file, root));
    let Some(edited) = edited.map(|file| root.join(file)) else {
        return Ok(None);
    };
    let Some(again) = last.build(&tools.xcrun, own, &edited, by)? else {
        return Ok(None);
    };
    let to = folder.0.join("quick.png");
    let picture = Picture {
        function,
        scale: job.scale,
        to: &to,
        again: Some(&again),
        phone,
        wide: job.drawn_as.wide,
    };
    ready()?;
    match drawing::draw(tools, own, &picture, by) {
        Ok(()) => {
            folder.note_changing(&to);
            Ok(Some(to))
        }
        Err(Failed::Stopped) => Err(Failed::Stopped),
        Err(_) => Ok(None),
    }
}

/// Whether two of oso's pictures have the same bytes. Any doubt says no: the project's code runs as they are
/// drawn, and may have put a pipe in the place of one.
fn same_bytes(one: &Path, other: &Path) -> bool {
    let read = |path| {
        let (file, found) = open_regular_here(path).ok()??;
        let mut bytes = Vec::new();
        (found.len() <= MAX_COMPARED).then_some(())?;
        file.take(MAX_COMPARED).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    read(one).is_some_and(|bytes| read(other) == Some(bytes))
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
pub(super) mod tests;
