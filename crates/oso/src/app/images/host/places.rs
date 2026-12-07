//! What PDFs' views keep beyond a window (ADR 0231, step 5c-2): each buffer's registers, kept in
//! memory, as pdf-tools keeps them in a register list of the buffer's own
//! (`pdf-view-use-dedicated-register`); and each file's saved place, the page, fit and turn it
//! showed last, remembered in `oso/pdf-places` in the per-user state directory, beside
//! `recent-files`, as saveplace-pdf-view remembers it; and each buffer's recolour, midnight or
//! themed, kept in memory as long as the buffer, as pdf-tools' minor modes are the buffer's
//! (step 5e-2), and never saved.
//!
//! Must not depend on: the viewer, or anything that blocks the UI thread; a view's mark and
//! place are `pages`'.
//!
//! - A view takes its file's saved place before it counts its pages, if the file was read by
//!   then; it never waits for it. A revert keeps its own page instead.
//! - What a key changed of a view's place is remembered for its file; the file is written as
//!   `recent-files` is (`file`): off the UI thread, after a quiet second, and at an exit or a
//!   restart's start, keeping what another instance wrote, the newest of each file, at most
//!   [`file::MAX_PLACES`] files.
//! - A file whose name may hold secrets is never remembered, nor one whose path the editor
//!   would not keep in its recent files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

use oso_core::buffer::BufferId;
use oso_core::editor::Recolour;
use oso_core::window::WindowId;

use super::super::pages::{Mark, Place};
use super::Images;

mod file;

use file::{Entry, Job};

/// The most registers kept across all PDF buffers; past it the oldest go.
const MAX_REGISTERS: usize = 256;

/// What PDFs' views keep beyond a window.
#[derive(Default)]
pub(super) struct Kept {
    /// Each buffer's registers, the oldest first.
    registers: Vec<(BufferId, char, Mark)>,
    /// Each buffer's recolour, of those that have one.
    recolours: Vec<(BufferId, Recolour)>,
    /// The saved places, by file, once read.
    places: HashMap<PathBuf, Entry>,
    /// What the read at start found, until it is taken.
    read: Option<Receiver<Vec<Entry>>>,
    /// The places were read, or will never be.
    loaded: bool,
    /// The writer's queue.
    jobs: Option<Sender<Job>>,
    /// The newest stamp given, so that two changes in one millisecond keep their order.
    last: u64,
    /// What the helper read of each PDF beside its pages, and the outline buffers (step 5d).
    pub(super) lists: super::pdfs::Lists,
    /// The search under way in a PDF, and its pages' texts read (step 6b).
    pub(super) searches: super::pdfs::Searches,
}

impl Kept {
    /// Starts reading the saved places in `directory`, and the thread that writes them. With no
    /// directory, none is read or written.
    fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self {
                loaded: true,
                ..Self::default()
            };
        };
        let (read, jobs) = file::start(directory);
        Self {
            loaded: read.is_none(),
            read,
            jobs,
            ..Self::default()
        }
    }

    /// Takes what the read at start found, once it is done, after what this instance noted
    /// since. It never waits.
    fn take_read(&mut self) {
        let Some(receiver) = &self.read else {
            return;
        };
        let read = match receiver.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        self.read = None;
        self.loaded = true;
        for entry in read {
            self.places.entry(entry.path.clone()).or_insert(entry);
        }
    }

    /// `path`'s saved place, if the places were read: `Err` until then.
    pub(super) fn place_of(&mut self, path: &Path) -> Result<Option<Place>, ()> {
        self.take_read();
        if !self.loaded {
            return Err(());
        }
        Ok(self.places.get(path).map(|entry| entry.place))
    }

    /// A stamp for now, after every one given before.
    fn now(&mut self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX));
        self.last = now.max(self.last.saturating_add(1));
        self.last
    }

    /// Remembers `place` for `path`, if it changed and the path may be kept, and hands the
    /// places to the writer.
    fn note(&mut self, path: &Path, place: Place) {
        if !file::keeps(path)
            || self
                .places
                .get(path)
                .is_some_and(|entry| entry.place == place)
        {
            return;
        }
        let at = self.now();
        let entry = Entry {
            path: path.to_path_buf(),
            place,
            at,
        };
        self.places.insert(path.to_path_buf(), entry);
        file::keep_newest(&mut self.places);
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Job::Write(self.places.values().cloned().collect()));
        }
    }

    /// Keeps `mark` in `buffer`'s register `name`, in place of what it held.
    fn set_register(&mut self, buffer: BufferId, name: char, mark: Mark) {
        self.registers
            .retain(|(each, held, _)| (*each, *held) != (buffer, name));
        if self.registers.len() >= MAX_REGISTERS {
            self.registers.remove(0);
        }
        self.registers.push((buffer, name, mark));
    }

    /// What `buffer`'s register `name` holds.
    fn register(&self, buffer: BufferId, name: char) -> Option<Mark> {
        self.registers
            .iter()
            .find(|(each, held, _)| (*each, *held) == (buffer, name))
            .map(|(_, _, mark)| *mark)
    }

    /// Lets go of the registers and the recolours of buffers `alive` says are gone.
    pub(super) fn forget_registers(&mut self, alive: impl Fn(BufferId) -> bool) {
        self.registers.retain(|(buffer, _, _)| alive(*buffer));
        self.recolours.retain(|(buffer, _)| alive(*buffer));
    }

    /// Turns `recolour` on for `buffer`, in place of another, or off if it is on.
    pub(super) fn toggle_recolour(&mut self, buffer: BufferId, recolour: Recolour) {
        let was = self.recolour(buffer);
        self.recolours.retain(|(each, _)| *each != buffer);
        if was != Some(recolour) {
            self.recolours.push((buffer, recolour));
        }
    }

    /// `buffer`'s recolour, if it has one.
    pub(super) fn recolour(&self, buffer: BufferId) -> Option<Recolour> {
        (self.recolours.iter())
            .find(|(each, _)| *each == buffer)
            .map(|(_, recolour)| *recolour)
    }
}

impl Images {
    /// The images host, its PDFs' saved places read from `directory`, the per-user state
    /// directory, and written there.
    pub(in crate::app) fn new(directory: Option<PathBuf>) -> Self {
        Self {
            kept: Kept::start(directory),
            ..Self::default()
        }
    }

    /// Keeps `window`'s view of `buffer` in its register `name`, or shows what it holds.
    pub(super) fn register_pdf(
        &mut self,
        (window, buffer): (WindowId, BufferId),
        name: char,
        jump: bool,
    ) -> Result<(), String> {
        let Self { pdfs, kept, .. } = self;
        let Some(view) = pdfs
            .iter_mut()
            .find(|view| view.window == window && view.buffer == buffer)
        else {
            return Ok(());
        };
        if !jump {
            kept.set_register(buffer, name, view.mark());
            return Ok(());
        }
        let mark = kept
            .register(buffer, name)
            .ok_or_else(|| format!("Register {name} holds no place in this PDF"))?;
        view.jump(mark)
    }

    /// Remembers how `window`'s view of `buffer`, the file at `path`, shows it.
    pub(super) fn note_place(&mut self, (window, buffer): (WindowId, BufferId), path: &Path) {
        let place = self
            .pdfs
            .iter()
            .find(|view| view.window == window && view.buffer == buffer)
            .and_then(super::super::pages::PdfView::place);
        if let Some(place) = place {
            self.kept.note(path, place);
        }
    }

    /// Hands the saved places to the writer to write at once, for an exit or a restart's
    /// start: the receiver answers once they are written.
    pub(in crate::app) fn flush_places(&mut self) -> Option<Receiver<()>> {
        let jobs = self.kept.jobs.as_ref()?;
        let (done, answer) = std::sync::mpsc::sync_channel(1);
        jobs.send(Job::Flush(done)).ok()?;
        Some(answer)
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{Editor, Recolour};

    use super::Kept;

    #[test]
    fn a_buffer_s_recolour_toggles_replaces_the_other_and_goes_with_the_buffer() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.pdf", ""));
        let (a, b) = (
            editor.window().buffer(),
            editor.add_buffer(Buffer::from_text("b.pdf", "")),
        );
        let mut kept = Kept::default();
        assert_eq!(kept.recolour(a), None);
        kept.toggle_recolour(a, Recolour::Midnight);
        assert_eq!(
            (kept.recolour(a), kept.recolour(b)),
            (Some(Recolour::Midnight), None)
        );
        // The other mode takes its place; its own key turns it off.
        kept.toggle_recolour(a, Recolour::Themed);
        assert_eq!(kept.recolour(a), Some(Recolour::Themed));
        kept.toggle_recolour(a, Recolour::Themed);
        assert_eq!(kept.recolour(a), None);
        // A buffer killed takes its recolour with it.
        kept.toggle_recolour(b, Recolour::Midnight);
        editor.kill_buffer(b);
        kept.forget_registers(|buffer| editor.buffer(buffer).is_some());
        assert_eq!(kept.recolour(b), None);
    }
}
