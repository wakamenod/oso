//! When the chosen preview is drawn (ADR 0360, steps 5 and 6): what starts a drawing, once `asks` has
//! the person's word for the project, and what it gave.
//!
//! Must not depend on: processes or the file system: `compose` and `swift` draw, each on a thread.
//!
//! - Only the person's acts start one: `preview-open`, a preview they choose, their own save and
//!   `preview-refresh`. What an agent does, or what changes on disk, only makes the picture old.
//! - One at a time; what is wanted meanwhile makes one more after it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::{Acted, Buffer, BufferId, Mode};
use oso_core::editor::NamedPreview;

use super::asks::Asks;
use super::learned::Began;
use super::names::{self, Own};
use super::picture::{As, Drawn, Ended, Folder, Key, Look, Tells};
use super::{Done, List, What, compose, real_place, swift};
use crate::app::App;
use crate::app::user_event::UserEvent;
use crate::git::TrustedRoot;

/// How long a choice rests before it is drawn, so that `n n n` starts one drawing.
const REST: Duration = Duration::from_millis(300);
/// After this many failures in a row only `g` starts a drawing.
const MAX_FAILURES: usize = 3;
/// How long what waits for the next drawing goes on once no window shows a preview (the author,
/// 2026-12-26).
pub(super) const WAITS: Duration = Duration::from_secs(5 * 60);

const NOT_TRUSTED: &str = "Not drawn: the project is not trusted (M-x trust-project, then g)";
const NO_PROJECT: &str = "Not drawn: the file is in no project";
const NOT_YET: &str = "Not drawn yet · g draws it";
const NOT_LEARNED: &str = "Its previews are known once it is drawn · g draws it";
const NOT_HERE: &str = "Not drawn: oso draws SwiftUI previews on macOS only";
const TWINS: &str = "The file has several functions of this name, and `android` cannot be asked for one of them. \
                     Give each its own name.";
const NO_FILE: &str = "The file is not on disk yet. Save it, then g.";
const NESTED: &str =
    "oso draws only previews that are functions of their own, not those in a class or an object.";
const NO_NAME: &str =
    "The file's package, its name or the function's is one oso does not give to `android`.";

/// What draws, and what is to be drawn.
#[derive(Default)]
pub(super) struct Draws {
    pub(super) asks: Asks,
    /// When the chosen preview is drawn.
    pub(super) wanted: Option<Instant>,
    /// The file the person saved last, until a drawing starts: that one may be built alone first. `g`
    /// forgets it, as its picture is the whole build's alone (the author, 2026-12-27).
    pub(super) edited: Option<PathBuf>,
    pub(super) running: Option<Running>,
    pub(super) failures: usize,
    next: u64,
    compose: Arc<compose::Place>,
    pub(super) swift: Arc<swift::Place>,
    /// The schemes that build for the iPhone and not for the Mac.
    pub(super) iphone_only: Vec<Arc<swift::Target>>,
    /// The project a Compose drawing was started for, whose tools wait for the next one.
    waits: Option<TrustedRoot>,
    /// Since when no window shows the list.
    pub(super) hidden: Option<Instant>,
}

/// How a drawing that runs is ended, from the UI thread.
pub(super) trait Ends {
    /// Has its own thread end all of it.
    fn stop(&self);
    /// Asks all of it to end at oso's exit, waiting for nothing.
    fn end(&self);
}

pub(super) struct Running {
    number: u64,
    pub(super) drawn_as: As,
    trust: TrustedRoot,
    /// What it builds, for SwiftUI.
    pub(super) target: Option<Arc<swift::Target>>,
    pub(super) handle: Arc<dyn Ends>,
    pub(super) keys: Vec<Key>,
    /// What a library's annotation has of the function.
    began: Began,
}

/// What the drawing of this number came to.
#[derive(Debug)]
pub(super) struct Drew {
    number: u64,
    ended: Ended,
    folder: Option<Arc<Folder>>,
}

/// The drawing of this number, of `key`, goes on, and tells this.
#[derive(Debug)]
pub(super) struct Told {
    number: u64,
    key: Key,
    tells: Tells,
}

impl App {
    /// The project of the list's file, if its previews can be drawn, else why not.
    pub(super) fn drawn_for(&self, list: &List) -> Result<TrustedRoot, &'static str> {
        let file = self.editor.buffer(list.of);
        let swift = file.is_some_and(|file| file.mode() == Mode::Swift);
        if swift && !cfg!(target_os = "macos") {
            return Err(NOT_HERE);
        }
        let project = file.and_then(|file| file.project()).ok_or(NO_PROJECT)?;
        TrustedRoot::of(&self.editor, project).ok_or(NOT_TRUSTED)
    }

    /// What stands below the list while nothing was drawn.
    pub(super) fn undrawn(&self, list: &List) -> &'static str {
        let chosen = list.choice.at().and_then(|at| list.rows.get(at));
        let not_yet = match chosen.is_some_and(|row| row.library) {
            true => NOT_LEARNED,
            false => NOT_YET,
        };
        self.drawn_for(list).err().unwrap_or(not_yet)
    }

    /// What a drawing of `list` is looked at with.
    pub(super) fn look(&self, list: &List) -> Look {
        Look {
            now: Instant::now(),
            disk: list.disk,
            wanted: self.previews.draws.wanted.is_some(),
        }
    }

    /// The person chose another preview: it is drawn once the choice rests, if it was not drawn
    /// since the files last changed.
    pub(super) fn preview_chosen(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let key = list.chosen();
        let drawn =
            (key.and_then(|key| list.drawings.get(&key))).is_some_and(|d| d.is_of(list.disk));
        self.previews.draws.wanted = (!drawn && self.draws_itself()).then(|| Instant::now() + REST);
    }

    /// Whether the person's acts but `g` start a drawing of the list's file.
    fn draws_itself(&self) -> bool {
        let draws = &self.previews.draws;
        draws.failures < MAX_FAILURES
            && (self.previews.list.as_ref()).is_some_and(|list| {
                (self.drawn_for(list)).is_ok_and(|trust| self.agreed(list, &trust))
            })
    }

    /// `buffer` was saved, `by` the person or an agent: a file of the list's project makes its
    /// pictures old, and the person's save draws the chosen one again.
    pub(in crate::app) fn code_saved(&mut self, buffer: BufferId, by: Acted) {
        let project = |id| self.editor.buffer(id).and_then(|shown| shown.project());
        let Some(of) = self.previews.list.as_ref().map(|list| list.of) else {
            return;
        };
        if buffer != of && (project(of).is_none() || project(of) != project(buffer)) {
            return;
        }
        if let Some(list) = &mut self.previews.list
            && let Some(file) = self.editor.buffer(buffer)
        {
            list.owns.saved(file);
        }
        // The list's own file is seen to change as it is looked at.
        if let Some(list) = (self.previews.list.as_mut()).filter(|_| buffer != of) {
            list.disk += 1;
        }
        if by == Acted::Person && self.previews.draws.hidden.is_none() && self.draws_itself() {
            let file = self.editor.buffer(buffer).and_then(|file| file.path());
            self.previews.draws.edited = file.map(Into::into);
            self.previews.draws.wanted = Some(Instant::now());
        }
    }

    /// `C-g`, or no window shows the list any more: ends the drawing, and wants none.
    pub(super) fn stop_drawing(&mut self) {
        let draws = &mut self.previews.draws;
        draws.wanted = None;
        draws.edited = None;
        draws.asks.stop();
        if let Some(running) = &draws.running {
            running.handle.stop();
        }
    }

    /// After an event: ends what no trusted project or no window needs any more. `seen` says
    /// whether a window shows the list.
    pub(super) fn sync_drawing(&mut self, seen: bool) {
        let prompts = self.editor.prompts();
        let draws = &mut self.previews.draws;
        let gone = |trust: &TrustedRoot| !trust.project_trusted(&self.editor);
        let is_open = |prompt| prompts.iter().any(|p| p.id() == prompt);
        draws.asks.sync(is_open, gone);
        if seen {
            draws.hidden = None;
        } else if draws.hidden.is_none() {
            draws.hidden = Some(Instant::now());
            self.stop_drawing();
        }
        let draws = &mut self.previews.draws;
        let gone = |trust: &TrustedRoot| !trust.project_trusted(&self.editor);
        let ends = draws.waits.take_if(|trust| gone(trust)).is_some();
        let lost = (draws.running.as_ref()).filter(|running| gone(&running.trust));
        if let Some(running) = lost {
            running.trust.revoke();
            self.stop_drawing();
        }
        if ends {
            self.end_waiting();
        }
        let running = self.previews.draws.running.is_some();
        self.editor.set_preview_drawing(running);
    }

    /// When a drawing starts, or what waits for one ends.
    pub(in crate::app) fn preview_deadline(&self) -> Option<Instant> {
        let draws = &self.previews.draws;
        let starts =
            (draws.wanted).filter(|_| draws.running.is_none() && self.chosen_row().is_some());
        let ends = (draws.hidden)
            .filter(|_| draws.waits.is_some() && draws.running.is_none())
            .map(|since| since + WAITS);
        [self.old_deadline(), starts, ends, self.simulator_ends()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Does what is due.
    pub(in crate::app) fn preview_due(&mut self) {
        self.old_due();
        let now = Instant::now();
        let draws = &mut self.previews.draws;
        if draws.running.is_some() {
            return;
        }
        if draws.waits.is_some() && draws.hidden.is_some_and(|since| now >= since + WAITS) {
            draws.waits = None;
            self.end_waiting();
        }
        self.simulator_due(now);
        if self.previews.draws.wanted.is_some_and(|at| at <= now) && self.chosen_row().is_some() {
            self.previews.draws.wanted = None;
            self.start_drawing();
            self.note_previews(false);
            self.request_redraw();
        }
    }

    fn chosen_row(&self) -> Option<&NamedPreview> {
        let list = self.previews.list.as_ref()?;
        list.rows.get(list.choice.at()?)
    }

    /// Draws the chosen preview, and those of its function.
    fn start_drawing(&mut self) {
        let edited = self.previews.draws.edited.take();
        let (Some(list), Some(row)) = (&self.previews.list, self.chosen_row()) else {
            return;
        };
        // Asked again just now, and by the thread just before the start.
        let Ok(trust) = self.drawn_for(list) else {
            return;
        };
        if !self.agreed(list, &trust) {
            return;
        }
        let (previews, libraries) = self.of_function(list, row);
        let has_twin = self.has_twin(list, row);
        if has_twin && previews.is_empty() {
            self.none_drawn((As::MAC, libraries), TWINS);
            return;
        }
        let mut keys: Vec<Key> = previews.iter().map(|(key, _)| key.clone()).collect();
        keys.extend(libraries.iter().cloned());
        let (disk, drawn_as) = (list.disk, list.shown_as());
        let began = Began {
            function: (row.function.clone(), row.nth),
            has_twin,
            keys: libraries,
            disk,
        };
        let number = self.previews.draws.next;
        let ended = self.ended_of(number);
        let target = list.target.clone();
        let started = match target.clone() {
            Some(target) => (self.swift_job(row, list.of, target, trust.clone()))
                .and_then(|job| {
                    let job = swift::Job { edited, ..job };
                    let tells = self.told_of(number, job.key.clone());
                    swift::start(job, Arc::clone(&self.previews.draws.swift), tells, ended)
                })
                .map(|handle| handle as Arc<dyn Ends>),
            None => (self.function_of(list, row).map_err(str::to_owned))
                .and_then(|(file, function)| {
                    let job = compose::Job {
                        trust: trust.clone(),
                        file,
                        function,
                        previews,
                    };
                    compose::start(job, Arc::clone(&self.previews.draws.compose), ended)
                })
                .map(|handle| handle as Arc<dyn Ends>),
        };
        self.previews.draws.next += 1;
        if let Some(list) = &mut self.previews.list {
            for key in &keys {
                list.drawings
                    .began((drawn_as, key.clone()), Instant::now(), disk);
            }
        }
        match started {
            Ok(handle) => {
                let draws = &mut self.previews.draws;
                if target.is_none() {
                    draws.waits = Some(trust.clone());
                }
                draws.running = Some(Running {
                    number,
                    drawn_as,
                    trust,
                    target,
                    handle,
                    keys,
                    began,
                });
            }
            Err(why) => self.none_drawn((drawn_as, keys), &why),
        }
        self.simulator_used(drawn_as.on);
    }

    /// What tells that the drawing `number` ended.
    fn ended_of(&self, number: u64) -> impl FnOnce(Ended, Option<Arc<Folder>>) + Send + 'static {
        let waker = self.waker.clone();
        move |ended, folder| {
            let drew = Drew {
                number,
                ended,
                folder,
            };
            let _ = waker.send(UserEvent::Preview(Done(What::Drew(drew))));
        }
    }

    /// What tells of the drawing `number`, of `key`, while it goes on.
    fn told_of(&self, number: u64, key: Key) -> impl Fn(Tells) + Send + 'static {
        let waker = self.waker.clone();
        move |tells| {
            let told = Told {
                number,
                key: key.clone(),
                tells,
            };
            let _ = waker.send(UserEvent::Preview(Done(What::Told(told))));
        }
    }

    /// What is drawn of the preview `row` of the Swift file `of`.
    fn swift_job(
        &self,
        row: &NamedPreview,
        of: BufferId,
        target: Arc<swift::Target>,
        trust: TrustedRoot,
    ) -> Result<swift::Job, String> {
        let list = self.previews.list.as_ref().ok_or(NO_FILE)?;
        let file = self.editor.buffer(of).ok_or(NO_FILE)?;
        let text = |of: &NamedPreview| {
            let end = of.definition.end.min(file.text().len());
            let start = of.definition.start.min(end);
            file.text().slice(start..end).to_string()
        };
        let own = text(row);
        let before = |other: &&NamedPreview| other.start < row.start && text(other) == own;
        let at = list.choice.at().ok_or(NO_FILE)?;
        let scale = (self.view.as_ref()).map_or(2.0, |view| view.window.scale_factor());
        Ok(swift::Job {
            trust,
            target,
            file: file.path().ok_or(NO_FILE)?.to_owned(),
            nth: list.rows.iter().filter(before).count(),
            text: own,
            edited: None,
            drawn_as: list.shown_as(),
            #[cfg(target_os = "macos")]
            picked: self.previews.simulator.models.picked(list.shown_as().model),
            #[cfg(target_os = "macos")]
            makes: self.previews.simulator.agreed(),
            key: super::choice::key_of(&list.rows, at),
            scale: match scale {
                small if small <= 1.0 => 1,
                double if double <= 2.0 => 2,
                _ => 3,
            },
        })
    }

    /// The previews of the function of `row`, by what `android` calls them by, and its rows of a
    /// library's annotations.
    fn of_function(&self, list: &List, row: &NamedPreview) -> (Vec<(Key, Own)>, Vec<Key>) {
        let Some(file) = self.editor.buffer(list.of) else {
            return Default::default();
        };
        let bare = |of: &NamedPreview| {
            let end = of.end.min(file.text().len());
            let text = file.text().slice(of.start.min(end)..end).to_string();
            // Another annotation says nothing of the `@Preview` in it.
            !text.contains('(') && text.trim_end().ends_with("Preview")
        };
        let own = |of: &NamedPreview| match &of.own {
            Some(name) => Own::Name(name.clone()),
            None if bare(of) => Own::Bare,
            None => Own::Unnamed,
        };
        let (mut previews, mut libraries) = (Vec::new(), Vec::new());
        for (at, of) in list.rows.iter().enumerate() {
            let key = || super::choice::key_of(&list.rows, at);
            match of.definition == row.definition {
                true if of.library => libraries.push(key()),
                true => previews.push((key(), own(of))),
                false => {}
            }
        }
        (previews, libraries)
    }

    /// The list's file and the function of `row`, as `android` takes it, or why it cannot.
    fn function_of(
        &self,
        list: &List,
        row: &NamedPreview,
    ) -> Result<(PathBuf, String), &'static str> {
        let file = self.editor.buffer(list.of).ok_or(NO_NAME)?;
        let path = real_place(file).ok_or(NO_NAME)?;
        let mut defuns = file.defuns().ok_or(NO_NAME)?.iter().peekable();
        // The package stands before every definition.
        let head = defuns
            .peek()
            .map_or(0, |first| first.range.start.min(file.text().len()));
        if defuns.any(|defun| is_around(&defun.range, row)) {
            return Err(NESTED);
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(NO_NAME)?;
        let head = file.text().slice(0..head).to_string();
        let function = names::function(&head, name, &row.function).ok_or(NO_NAME)?;
        Ok((path.to_owned(), function))
    }

    /// Whether the file has another function that `android` calls as it calls that of `row`: one of its
    /// name that is in no class either.
    fn has_twin(&self, list: &List, row: &NamedPreview) -> bool {
        let defuns = self.editor.buffer(list.of).and_then(Buffer::defuns);
        let nested = |of: &NamedPreview| {
            defuns.is_some_and(|all| all.iter().any(|d| is_around(&d.range, of)))
        };
        (list.rows.iter()).any(|of| {
            of.function == row.function && of.nth != row.nth && !nested(of) && !nested(row)
        })
    }

    /// A drawing goes on, and tells something.
    pub(super) fn preview_told(&mut self, told: Told) {
        let running = self.previews.draws.running.as_ref();
        let Some(running) = running.filter(|running| running.number == told.number) else {
            return;
        };
        let id = (running.drawn_as, told.key);
        match told.tells {
            Tells::Quick(picture, folder) => self.preview_checks(id, picture, folder),
            Tells::Waits(waits) => {
                let list = self.previews.list.as_mut();
                if let Some(drawing) = list.and_then(|list| list.drawings.get_mut(&id)) {
                    drawing.waits(waits);
                }
            }
        }
        self.note_previews(false);
        self.request_redraw();
    }

    /// A drawing ended.
    pub(super) fn preview_drew(&mut self, drew: Drew) {
        let draws = &mut self.previews.draws;
        let Some(running) = draws
            .running
            .take_if(|running| running.number == drew.number)
        else {
            return;
        };
        let drawn_as = running.drawn_as;
        self.simulator_used(drawn_as.on);
        match drew.ended {
            Ended::Stopped => self.stopped_drawing(&running),
            Ended::Failed(why) => self.none_drawn((drawn_as, running.keys), &why),
            Ended::OtherScheme(why) => {
                self.forget_scheme(running.target.as_ref());
                let why = format!("{why}\ng asks for another scheme.");
                self.none_drawn((drawn_as, running.keys), &why);
            }
            Ended::NotFor(_) => self.not_built_for(running),
            #[cfg(target_os = "macos")]
            Ended::Asks(model) => {
                self.stopped_drawing(&running);
                self.ask_to_make_simulator(model);
            }
            Ended::Same(key) => {
                let list = self.previews.list.as_mut();
                let drawing = list.and_then(|list| list.drawings.get_mut(&(drawn_as, key)));
                let gone = drawing.map(super::picture::Drawing::is_right);
                self.forget_pictures(gone.into_iter().flatten().flatten().collect());
                self.count_drawing(false);
            }
            Ended::Drew(drawn, rest) => {
                let all = (drawn.iter().map(|(_, drawn)| drawn)).chain(rest.iter().map(|(_, d)| d));
                let failed = !all.into_iter().any(|d| matches!(d, Drawn::Picture(_)));
                if running.began.has_twin {
                    for key in running.began.keys {
                        self.preview_drawn((drawn_as, key), Drawn::Failed(TWINS.to_owned()), None);
                    }
                } else if running.target.is_none() {
                    self.previews_learned(&running.began, rest, drew.folder.as_ref());
                }
                for (key, drawn) in drawn {
                    self.preview_drawn((drawn_as, key), drawn, drew.folder.clone());
                }
                self.count_drawing(failed);
            }
        }
        self.note_previews(false);
        self.request_redraw();
    }

    /// The drawing `running` ended with nothing to show.
    pub(super) fn stopped_drawing(&mut self, running: &Running) {
        for key in &running.keys {
            if let Some(list) = &mut self.previews.list
                && let Some(drawing) = list.drawings.get_mut(&(running.drawn_as, key.clone()))
            {
                drawing.stopped();
            }
        }
    }

    pub(super) fn none_drawn(&mut self, (drawn_as, keys): (As, Vec<Key>), why: &str) {
        for key in keys {
            self.preview_drawn((drawn_as, key), Drawn::Failed(why.to_owned()), None);
        }
        self.count_drawing(true);
    }

    fn count_drawing(&mut self, failed: bool) {
        let draws = &mut self.previews.draws;
        draws.failures = if failed { draws.failures + 1 } else { 0 };
        if draws.failures == MAX_FAILURES {
            draws.wanted = None;
            self.editor
                .echo("Three drawings in a row failed: in the list, g draws again");
        }
    }

    /// Ends Gradle and what else waits for the next drawing, on a thread.
    fn end_waiting(&mut self) {
        super::waiting::end(Arc::clone(&self.previews.draws.compose));
    }

    /// At oso's exit: ends the drawing and what waits, and waits for nothing.
    pub(in crate::app) fn leave_previews(&mut self) {
        let draws = &mut self.previews.draws;
        if let Some(running) = draws.running.take() {
            running.trust.revoke();
            running.handle.end();
        }
        super::waiting::leave(&draws.compose);
        draws.swift.remove();
    }
}

/// Whether the definition at `range` is around that of `row`.
fn is_around(range: &std::ops::Range<usize>, row: &NamedPreview) -> bool {
    range.start < row.definition.start && range.end >= row.definition.end
}
