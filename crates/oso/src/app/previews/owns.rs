//! The annotations of the listed file's functions that stand for previews (ADR 0360): when the
//! project is looked through for its own, and what the rows are made with.
//!
//! Must not depend on: processes or the file system: the files are read on a thread.
//!
//! - The file itself comes first, as it stands in its buffer. The project is looked through only for
//!   a name that can be its own, and once: a save of a Kotlin file has that file read again, and `g`
//!   all of them.
//! - One thread at a time. It ends once no window shows the list.
//! - A name counts as a library's only once the project was looked through, if it can be its own.
//! - What was found is kept for the list's project, in memory alone.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::{KnownPreviews, PreviewNames};
use oso_core::syntax::Defuns;

use super::own::{Classes, Known};
use super::search::{self, Found};
use super::{Done, What, real_place};
use crate::app::App;
use crate::app::user_event::UserEvent;

/// What is known of the own annotations.
#[derive(Default)]
pub(super) struct Owns {
    /// The file as it was read last.
    seen: Option<(BufferId, u64, Defuns)>,
    here: Classes,
    /// The annotations of its functions, and what is known of them.
    written: BTreeSet<String>,
    /// One of them can be the project's own.
    is_wanted: bool,
    pub(super) previews: KnownPreviews,
    version: u64,
    /// What was found in the project at this root.
    found: Option<(PathBuf, Found)>,
    /// All is to be looked through again, or these files.
    again: bool,
    changed: BTreeSet<PathBuf>,
    running: Option<Running>,
    next: u64,
}

struct Running {
    number: u64,
    stop: Arc<AtomicBool>,
    /// What it reads: all, or these files.
    all: bool,
    changed: BTreeSet<PathBuf>,
}

/// What a thread found.
#[derive(Debug)]
pub(super) struct Searched {
    number: u64,
    root: PathBuf,
    found: Out,
}

#[derive(Debug)]
enum Out {
    All(Option<Found>),
    These(Vec<(PathBuf, Option<Classes>)>),
}

impl Owns {
    /// Whether a thread looks through the project.
    pub(super) fn searches(&self) -> bool {
        self.running.is_some()
    }

    /// How often `previews` was worked out.
    pub(super) fn version(&self) -> u64 {
        self.version
    }

    /// Whether the last look was cut short by a limit, and the file has a name it was for.
    pub(super) fn cut(&self) -> bool {
        let cut = self.found.as_ref().is_some_and(|(_, found)| found.cut);
        self.is_wanted && (cut || self.here.is_cut())
    }

    /// `g`: the project is looked through again.
    pub(super) fn look_again(&mut self) {
        self.again = true;
    }

    /// `file` was saved: it is read again if it is a Kotlin file.
    pub(super) fn saved(&mut self, file: &Buffer) {
        if let Some(path) = real_place(file)
            && path.extension().is_some_and(|extension| extension == "kt")
        {
            self.changed.insert(path.to_owned());
        }
    }

    /// Ends the thread; what it was for is looked for again when a window needs it.
    pub(super) fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop.store(true, Ordering::Relaxed);
            self.again |= running.all;
            self.changed.extend(running.changed);
        }
    }

    /// Reads `file` if it changed since. Returns whether what the annotations stand for can be
    /// another: not after an edit elsewhere in the file.
    fn read(
        &mut self,
        id: BufferId,
        file: &Buffer,
        written: impl FnOnce() -> BTreeSet<String>,
    ) -> bool {
        let Some(defuns) = file.defuns() else {
            return false;
        };
        let now = (id, file.revision(), defuns.clone());
        if self.seen.as_ref() == Some(&now) {
            return false;
        }
        self.seen = Some(now);
        let (here, written) = (Classes::of(file.text(), defuns), written());
        if here == self.here && written == self.written {
            return false;
        }
        self.here = here;
        self.written = written;
        let head = self.here.head();
        self.is_wanted = self.written.iter().any(|name| head.may_be_own(name));
        true
    }

    /// Works out what the annotations of `file` stand for. What was found of it on disk does not
    /// count, as it is read from its buffer.
    fn resolve(&mut self, file: Option<&Buffer>) {
        let path = file.and_then(real_place);
        let there = (self.found.iter().flat_map(|(_, found)| &found.files))
            .filter(|(other, _)| Some(other.as_path()) != path)
            .map(|(_, classes)| classes);
        let known = Known::of(there.chain([&self.here]));
        self.version += 1;
        let (own, libraries) = known.all(self.here.head(), &self.written);
        self.previews.own = own;
        self.previews.libraries = match self.is_wanted && self.found.is_none() {
            true => BTreeSet::new(),
            false => libraries,
        };
    }

    /// A drawing of `function`, its name and place among those of that name, gave previews of these
    /// `names` that no text of the project has.
    pub(super) fn learn(&mut self, function: (String, usize), names: PreviewNames) {
        self.version += 1;
        self.previews.drawn.insert(function, names);
    }

    fn take(&mut self, searched: Searched) -> bool {
        let ours = |running: &mut Running| running.number == searched.number;
        if self.running.take_if(ours).is_none() {
            return false;
        }
        match searched.found {
            // One that did not end well is not tried again and again.
            Out::All(found) => {
                let mut found = found.unwrap_or_default();
                found.files.retain(|_, classes| !classes.is_empty());
                self.found = Some((searched.root, found));
            }
            Out::These(files) => {
                let there = self
                    .found
                    .as_mut()
                    .filter(|(root, _)| *root == searched.root);
                if let Some((_, found)) = there {
                    for (path, classes) in files {
                        match classes {
                            Some(classes) => found.put(path, classes),
                            None => drop(found.files.remove(&path)),
                        }
                    }
                }
            }
        }
        true
    }
}

impl App {
    /// Brings what is known of the own annotations up to date with the list's file, and looks
    /// through its project if one of its names needs that.
    pub(super) fn sync_owns(&mut self) {
        let editor = &self.editor;
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let Some(file) = editor
            .buffer(list.of)
            .filter(|file| file.mode() == Mode::Kotlin)
        else {
            return;
        };
        let written = || editor.function_annotations(list.of);
        if list.owns.read(list.of, file, written) {
            list.owns.resolve(Some(file));
        }
        let project = file.project().and_then(|project| editor.project(project));
        if let Some(root) = project.map(|project| project.root().to_owned()) {
            self.search_owns(root);
        }
    }

    /// Starts a thread if the project at `root` is to be looked through, or some of its files.
    fn search_owns(&mut self, root: PathBuf) {
        let waker = self.waker.clone();
        let Some(owns) = self.previews.list.as_mut().map(|list| &mut list.owns) else {
            return;
        };
        if owns.running.is_some() || !owns.is_wanted {
            return;
        }
        let all = owns.again || owns.found.as_ref().is_none_or(|(of, _)| *of != root);
        if !all && owns.changed.is_empty() {
            return;
        }
        let changed = std::mem::take(&mut owns.changed);
        owns.again = false;
        let number = owns.next;
        owns.next += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let (paths, stops) = (
            changed.iter().cloned().collect::<Vec<_>>(),
            Arc::clone(&stop),
        );
        let of = root.clone();
        let look = move || {
            let stop = || stops.load(Ordering::Relaxed);
            let found = match all {
                true => Out::All(search::all(&root, &stop)),
                false => Out::These(search::these(&paths, &stop)),
            };
            let searched = Searched {
                number,
                root,
                found,
            };
            let _ = waker.send(UserEvent::Preview(Done(What::Searched(searched))));
        };
        let started = (std::thread::Builder::new().name("oso-preview-search".into())).spawn(look);
        match started {
            Ok(_) => {
                owns.running = Some(Running {
                    number,
                    stop,
                    all,
                    changed,
                });
            }
            Err(e) => {
                log::warn!("the previews' search could not start: {e}");
                // Not tried again at each event: `g` does.
                owns.found.get_or_insert((of, Found::default()));
                owns.seen = None;
                owns.written.clear();
            }
        }
    }

    /// A thread ended: the rows it gives join the others.
    pub(super) fn owns_searched(&mut self, searched: Searched) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        if list.owns.take(searched) {
            list.owns.resolve(self.editor.buffer(list.of));
            self.note_previews(false);
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests;
