//! Building one edited file again after a whole build (ADR 0360, step 6c): whether that may be done,
//! and the runs of the compiler and the linker that `quick` plans.
//!
//! Must not depend on: the editor or the UI thread. It runs on the drawing's thread.
//!
//! - **What it runs comes from the log of the project's own build.** oso finds the programs by name through
//!   `xcrun`, never by the log's path, and there are three: `swiftc`, `swift-frontend` and `clang`. The options
//!   are as the project's build gave them, but for the places of the outputs.
//! - **There is no sandbox round it, as there is none round `xcodebuild`.** The same holds it: the project's
//!   trust, looked at just before each start, no shell, a closed input, the end of all it started, and a time
//!   limit, a short one for all of it together.
//! - It writes in a folder of oso's own because `quick` changes the outputs' places, and for no other reason.
//! - **Any doubt leaves it to `xcodebuild`:** another file that changed, a build that did not go well, a
//!   command it does not know, an error. Nobody is told why.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::file_meta::open_regular_here;

use super::build::{Failed, Tool, run};
use super::build_dir::BuildDir;
use super::drawing::{Run, libraries};
use super::quick::{self, Folders, Plan, plain, unescaped};
use super::steps::{Step, Steps};

/// How long all of it has together. Longer in oso's own tests, as a program that was just
/// written takes long to start under load.
const LIMIT: Duration = Duration::from_secs(if cfg!(test) { 120 } else { 20 });
/// Its folder in the build's.
const OWN: &str = "quick";
/// The most bytes read of a list of files, and kept of what the compiler says of its commands.
const MAX_LIST: u64 = 4 * 1024 * 1024;
const MAX_SAID: usize = 16 * 1024 * 1024;
/// The most files looked at for a change.
const MAX_FILES: usize = 20_000;

/// A file's size and the time it was written.
type Stamp = (u64, SystemTime);

/// What takes the place of the build's.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Rebuilt {
    /// The build's library with the code of the app it is for. Another app may still hold the old code.
    pub(super) app: PathBuf,
    /// Each library of the build that has the file, with the new one.
    pub(super) libraries: Vec<(PathBuf, PathBuf)>,
}

/// What is known of the builds in one folder, in this run of oso.
#[derive(Default)]
pub(super) struct Last {
    steps: Steps,
    /// The files of the last build, if it went well. One written since it began, but by the build itself,
    /// has no stamp: what the build had of it is not known.
    files: Option<HashMap<PathBuf, Option<Stamp>>>,
}

impl Last {
    /// A whole build begins: gives what reads its log.
    pub(super) fn begins(&mut self) -> &mut Steps {
        self.files = None;
        &mut self.steps
    }

    /// The whole build in `data` went well. Before `begun` nothing of the project was read for it.
    pub(super) fn went(&mut self, data: &Path, begun: SystemTime) {
        self.files = self.compiled(data).map(|modules| {
            let files = modules.into_values().flatten();
            let stamps = files.map(|file| {
                let its_own = plain(&file).starts_with(plain(data));
                let stamp = stamp(&file).filter(|(_, written)| its_own || *written < begun);
                (file, stamp)
            });
            stamps.collect()
        });
    }

    /// The files of each module, as the build's lists have them.
    fn compiled(&self, data: &Path) -> Option<HashMap<String, Vec<PathBuf>>> {
        let mut left = MAX_FILES;
        let modules = self.steps.all()?.0.iter().map(|(module, step)| {
            let list = quick::files_of(step, data)?;
            let files: Vec<_> = read(list)?.lines().map(|f| unescaped(f).into()).collect();
            left = left.checked_sub(files.len())?;
            Some((module.clone(), files))
        });
        modules.collect()
    }

    /// Whether none of the files but `edited` changed since the last build, which had it. That one is
    /// compiled again, so what the build had of it does not matter.
    fn is_alone(&self, edited: &Path) -> bool {
        self.files.as_ref().is_some_and(|files| {
            files.keys().any(|file| plain(file) == plain(edited))
                && (files.iter())
                    .all(|(file, was)| plain(file) == plain(edited) || is_as(file, *was))
        })
    }

    /// Builds the `edited` file again in the folder of `place`. `Ok(None)` if only `xcodebuild` can say.
    ///
    /// # Errors
    ///
    /// Only [`Failed::Stopped`].
    pub(super) fn build(
        &self,
        xcrun: &Tool,
        place: &BuildDir,
        edited: &Path,
        by: Run<'_>,
    ) -> Result<Option<Rebuilt>, Failed> {
        let until = Instant::now() + LIMIT;
        let built = self.built(xcrun, place, edited, by, until);
        match by.handle.stopped() || by.trust.revoked() {
            true => Err(Failed::Stopped),
            false => Ok(built),
        }
    }

    fn built(
        &self,
        xcrun: &Tool,
        place: &BuildDir,
        edited: &Path,
        by: Run<'_>,
        until: Instant,
    ) -> Option<Rebuilt> {
        if !self.is_alone(edited) {
            return None;
        }
        let (data, own) = (place.data(), place.path().join(OWN));
        match fs::remove_dir_all(&own) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return None,
            _ => fs::create_dir(&own).ok()?,
        }
        let products = place.products();
        let folders = Folders {
            data: &data,
            products: &products,
            own: &own,
        };
        let start = |step: &Step, said: &mut dyn FnMut(&[u8])| {
            make_places(&step.args, &own).ok()?;
            let left = until.checked_duration_since(Instant::now())?;
            let args: Vec<_> = (std::iter::once(&step.program).chain(&step.args))
                .map(Into::into)
                .collect();
            let tool = xcrun.within(left);
            let code = run(&tool, &args, (&step.dir, by.trust), by.handle, said);
            matches!(code, Ok(Some(0))).then_some(())
        };
        // One in an app and its widget is in two modules, and the widget's gives no plan.
        let mut modules: Vec<_> = (self.compiled(&data)?.into_iter())
            .filter(|(_, files)| files.iter().any(|file| plain(file) == plain(edited)))
            .map(|(module, _)| module)
            .collect();
        modules.sort_unstable();
        for module in modules {
            let asks = quick::asks(&self.steps, &module, folders)?;
            let mut said = Vec::new();
            start(&asks, &mut |piece| {
                if said.len() <= MAX_SAID {
                    said.extend_from_slice(piece);
                }
            })?;
            if said.len() > MAX_SAID {
                return None;
            }
            let said = String::from_utf8(said).ok()?;
            let (compile, object) = quick::compile(&said, &asks.dir, edited, folders)?;
            // A strange log may name many lists.
            let in_time = |list: &Path| {
                (Instant::now() < until && !by.handle.stopped()).then(|| read(list))?
            };
            let plan = libraries(place).into_iter().find_map(|app| {
                let plan = quick::links(&self.steps, &object, &app, folders, &in_time)?;
                Some((app, plan))
            });
            let Some((app, Plan { links, libraries })) = plan else {
                continue;
            };
            start(&compile, &mut |_| {})?;
            for link in links {
                if let Some((list, files)) = &link.list {
                    make_places(&[list.to_str()?.to_owned()], &own).ok()?;
                    // The folder is new, so what is there is not oso's.
                    let mut list = fs::File::create_new(list).ok()?;
                    list.write_all(files.as_bytes()).ok()?;
                }
                start(&link.step, &mut |_| {})?;
            }
            let there = |(_, new): &(_, PathBuf)| {
                fs::symlink_metadata(new).is_ok_and(|found| found.is_file())
            };
            // One that another file changed under is half of each.
            return (libraries.iter().all(there) && self.is_alone(edited))
                .then_some(Rebuilt { app, libraries });
        }
        None
    }
}

/// Makes the folders that the outputs among `args` go to, all below `own`.
fn make_places(args: &[String], own: &Path) -> io::Result<()> {
    for folder in (args.iter()).filter_map(|arg| Path::new(arg).parent()) {
        if folder.starts_with(own) {
            fs::create_dir_all(folder)?;
        }
    }
    Ok(())
}

/// Whether `file` is as it `was`, which is known.
fn is_as(file: &Path, was: Option<Stamp>) -> bool {
    was.is_some() && stamp(file) == was
}

fn stamp(file: &Path) -> Option<Stamp> {
    let found = fs::metadata(file).ok()?;
    Some((found.len(), found.modified().ok()?))
}

/// The text of a list of files that a build wrote.
fn read(list: &Path) -> Option<String> {
    let (file, _) = open_regular_here(list).ok()??;
    let mut text = String::new();
    let read = file.take(MAX_LIST + 1).read_to_string(&mut text).ok()?;
    (read as u64 <= MAX_LIST).then_some(text)
}

#[cfg(test)]
mod tests;
