//! The thread that looks for the files of a run's places (ADR 0361): what it is given, and one
//! job of it at a time that counts.
//!
//! Must not depend on: what is done with what it found; that comes back as an event.
//!
//! - A newer look stops the one before (`Runs::newest`), and at most [`MAX_LOOKS`] go on.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use oso_core::buffer::BufferId;

use super::moved::{Settler, Told};
use super::places::{self, Base, Named, Want};
use super::{App, Looked, UserEvent};

/// The most looks that run at once: one that a hung disk holds is not waited for.
const MAX_LOOKS: usize = 4;

impl App {
    /// Looks for the files of `places` of the run in `run`, in order, each the places that one
    /// error may be gone to at, on a thread.
    pub(super) fn look_for_place(&mut self, run: BufferId, places: Vec<Vec<usize>>, want: Want) {
        if places.is_empty() {
            return self.editor.echo(want.none());
        }
        let Some((named, mut base, mut settler)) = self.look_from(run, places) else {
            return;
        };
        if want == Want::Again {
            base.picked.clear();
        }
        let window = self.editor.window();
        let (window, shown) = (window.id(), window.buffer());
        let received = self.dispatcher.received();
        let number = self.editor.run_number(run);
        self.look_on_thread(move |look, stopped| {
            let found = places::find(&named, &base, want, stopped);
            let lines = (found.iter())
                .flat_map(|of| of.paths.iter().map(|path| (of.place, path)))
                .map(|(place, path)| settler.settle(place, path))
                .collect();
            UserEvent::RunPlace(Looked {
                window,
                shown,
                run,
                number,
                want,
                look,
                received,
                found,
                lines,
            })
        });
    }

    /// `places` of the run in `run`, each group what one error may be gone to at, as a look wants
    /// them, where it looks, and what tells where their lines are now.
    pub(super) fn look_from(
        &mut self,
        run: BufferId,
        places: Vec<Vec<usize>>,
    ) -> Option<(Vec<Vec<Named>>, Base, Settler)> {
        let open = self.editor.run_open_files(run);
        let root = self.editor.run_root(run);
        let directory = self.editor.run_command(&root)?.0.to_path_buf();
        let kept = self.editor.run_places(run);
        let mut told = HashMap::new();
        let mut named = |place: usize| {
            let of = kept.get(place)?;
            let at = self.editor.run_told_at(run, place);
            told.insert(place, Told { line: of.line, at });
            Some(Named {
                place,
                path: of.path.clone(),
                directory: of.directory.clone(),
            })
        };
        let named = (places.into_iter())
            .map(|calls| calls.into_iter().filter_map(&mut named).collect())
            .collect();
        let base = Base {
            picked: self.runs.picked.get(&root).cloned().unwrap_or_default(),
            home: self.editor.home().map(Path::to_path_buf),
            root,
            directory,
        };
        Some((named, base, Settler::new(open, told)))
    }

    /// Runs `job` on a thread, with its number and what says that a newer look came, and sends
    /// what it gives. Its number, unless it could not start, which the echo area says.
    pub(super) fn look_on_thread(
        &mut self,
        job: impl FnOnce(u64, &dyn Fn() -> bool) -> UserEvent + Send + 'static,
    ) -> Option<u64> {
        let running = Arc::clone(&self.runs.looks);
        if running.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            running.fetch_sub(1, Ordering::AcqRel);
            (self.editor).echo("Still looking for the files asked before; not looked for");
            return None;
        }
        let waker = self.waker.clone();
        let held = Arc::clone(&running);
        let newest = Arc::clone(&self.runs.newest);
        let look = newest.fetch_add(1, Ordering::AcqRel) + 1;
        let spawned = std::thread::Builder::new()
            .name("oso-run-place".into())
            .spawn(move || {
                let event = job(look, &|| newest.load(Ordering::Acquire) != look);
                held.fetch_sub(1, Ordering::AcqRel);
                let _ = waker.send(event);
            });
        if let Err(e) = spawned {
            running.fetch_sub(1, Ordering::AcqRel);
            self.editor
                .error(format!("The place could not be looked for: {e}"));
            return None;
        }
        Some(look)
    }
}
