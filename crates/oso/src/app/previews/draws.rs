//! When the chosen preview is drawn (ADR 0360, step 5): the question before a project's first
//! drawing, what starts one, and what it gave.
//!
//! Must not depend on: processes or the file system: `compose` draws, on a thread.
//!
//! - Only the person's acts start one: `preview-open`, a preview they choose, their own save and
//!   `preview-refresh`. What an agent does, or what changes on disk, only makes the picture old.
//! - The person agrees once for each project and run of oso. Nothing of it is kept on disk.
//! - One at a time; what is wanted meanwhile makes one more after it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::{Acted, BufferId, Mode};
use oso_core::editor::NamedPreview;
use oso_core::minibuffer::PromptId;

use super::compose::{self, Ended, Handle, Job, Place};
use super::names::{self, Own};
use super::picture::{Drawn, Folder, Key, Look};
use super::{Done, List, What};
use crate::app::App;
use crate::app::user_event::UserEvent;
use crate::commands::previews::DRAW_COMMAND;
use crate::git::{TrustedRoot, printable};

/// How long a choice rests before it is drawn, so that `n n n` starts one drawing.
const REST: Duration = Duration::from_millis(300);
/// After this many failures in a row only `g` starts a drawing.
const MAX_FAILURES: usize = 3;
/// How long what waits for the next drawing goes on once no window shows a preview (the author,
/// 2026-12-26).
pub(super) const WAITS: Duration = Duration::from_secs(5 * 60);
/// The most characters said of a project's name.
const MAX_NAME: usize = 60;

const NOT_TRUSTED: &str = "Not drawn: the project is not trusted (M-x project-trust, then g)";
const NO_PROJECT: &str = "Not drawn: the file is in no project";
const NOT_YET: &str = "Not drawn yet · g draws it";
const NOT_SWIFT: &str = "Swift previews are listed, not drawn yet.";
const NESTED: &str =
    "oso draws only previews that are functions of their own, not those in a class or an object.";
const NO_NAME: &str =
    "The file's package, its name or the function's is one oso does not give to `android`.";

/// What draws, and what is to be drawn.
#[derive(Default)]
pub(super) struct Draws {
    /// The projects the person agreed to, by their roots.
    agreed: HashSet<PathBuf>,
    /// The question that is open, and the project it is about.
    asked: Option<(PromptId, PathBuf)>,
    /// When the chosen preview is drawn.
    wanted: Option<Instant>,
    running: Option<Running>,
    failures: usize,
    next: u64,
    pub(super) place: Arc<Place>,
    /// The project a drawing was started for, whose tools wait for the next one.
    waits: Option<TrustedRoot>,
    /// Since when no window shows the list.
    hidden: Option<Instant>,
}

struct Running {
    number: u64,
    trust: TrustedRoot,
    handle: Arc<Handle>,
    keys: Vec<Key>,
}

/// What the drawing of this number came to.
#[derive(Debug)]
pub(super) struct Drew {
    number: u64,
    ended: Ended,
    folder: Option<Arc<Folder>>,
}

impl App {
    /// The project of the list's file, if its previews can be drawn, else why not.
    fn drawn_for(&self, list: &List) -> Result<TrustedRoot, &'static str> {
        let file = self.editor.buffer(list.of);
        if !file.is_some_and(|file| file.mode() == Mode::Kotlin) {
            return Err(NOT_SWIFT);
        }
        let project = file.and_then(|file| file.project()).ok_or(NO_PROJECT)?;
        TrustedRoot::of(&self.editor, project).ok_or(NOT_TRUSTED)
    }

    /// What stands below the list while nothing was drawn.
    pub(super) fn undrawn(&self, list: &List) -> &'static str {
        self.drawn_for(list).err().unwrap_or(NOT_YET)
    }

    /// What a drawing of `list` is looked at with.
    pub(super) fn look(&self, list: &List) -> Look {
        Look {
            now: Instant::now(),
            disk: list.disk,
            wanted: self.previews.draws.wanted.is_some(),
        }
    }

    /// `preview-open` and `g`: draws the chosen preview, after the question if the project has no
    /// answer yet.
    pub(super) fn draw_or_ask(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let trust = match self.drawn_for(list) {
            Ok(trust) => trust,
            Err(why) => return self.editor.echo(why),
        };
        let draws = &mut self.previews.draws;
        draws.failures = 0;
        if draws.agreed.contains(trust.path()) {
            draws.wanted = Some(Instant::now());
            return;
        }
        let name = trust.path().file_name().unwrap_or_default();
        let name = printable(&name.to_string_lossy(), MAX_NAME);
        let question = format!(
            "Draw {name}'s previews? oso builds the project and runs its code. The tools may fetch \
             some hundred MB from Google and the project's repositories"
        );
        match self.editor.ask(question, DRAW_COMMAND) {
            Ok(prompt) => draws.asked = Some((prompt, trust.path().to_owned())),
            Err(e) => self.editor.error(format!("Cannot ask: {e}")),
        }
    }

    /// The question's `y`.
    pub(super) fn agree_to_draw(&mut self) {
        // Only of its own question, which has closed by now.
        let prompts = self.editor.prompts();
        let draws = &mut self.previews.draws;
        let answered = |asked: &mut (PromptId, PathBuf)| !prompts.iter().any(|p| p.id() == asked.0);
        if let Some((_, root)) = draws.asked.take_if(answered) {
            draws.agreed.insert(root);
            draws.wanted = Some(Instant::now());
        }
    }

    /// The person chose another preview: it is drawn once the choice rests, if it was not drawn
    /// since the files last changed.
    pub(super) fn preview_chosen(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let key = list.choice.key();
        let drawn =
            (key.and_then(|key| list.drawings.get(&key))).is_some_and(|d| d.is_of(list.disk));
        self.previews.draws.wanted = (!drawn && self.draws_itself()).then(|| Instant::now() + REST);
    }

    /// Whether the person's acts but `g` start a drawing of the list's file.
    fn draws_itself(&self) -> bool {
        let draws = &self.previews.draws;
        draws.failures < MAX_FAILURES
            && (self.previews.list.as_ref())
                .and_then(|list| self.drawn_for(list).ok())
                .is_some_and(|trust| draws.agreed.contains(trust.path()))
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
        // The list's own file is seen to change as it is looked at.
        if let Some(list) = (self.previews.list.as_mut()).filter(|_| buffer != of) {
            list.disk += 1;
        }
        if by == Acted::Person && self.previews.draws.hidden.is_none() && self.draws_itself() {
            self.previews.draws.wanted = Some(Instant::now());
        }
    }

    /// `C-g`, or no window shows the list any more: ends the drawing, and wants none.
    pub(super) fn stop_drawing(&mut self) {
        let draws = &mut self.previews.draws;
        draws.wanted = None;
        if let Some(running) = &draws.running {
            running.handle.stop();
        }
    }

    /// After an event: ends what no trusted project or no window needs any more. `seen` says
    /// whether a window shows the list.
    pub(super) fn sync_drawing(&mut self, seen: bool) {
        let prompts = self.editor.prompts();
        let draws = &mut self.previews.draws;
        draws
            .asked
            .take_if(|asked| !prompts.iter().any(|p| p.id() == asked.0));
        if seen {
            draws.hidden = None;
        } else if draws.hidden.is_none() {
            draws.hidden = Some(Instant::now());
            self.stop_drawing();
        }
        let draws = &mut self.previews.draws;
        let gone = |trust: &mut TrustedRoot| !trust.project_trusted(&self.editor);
        if let Some(trust) = draws.waits.take_if(gone) {
            trust.revoke();
            draws.agreed.remove(trust.path());
            self.stop_drawing();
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
        [self.old_deadline(), starts, ends]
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
        let (Some(list), Some(row)) = (&self.previews.list, self.chosen_row()) else {
            return;
        };
        // Asked again just now, and by the thread just before the start.
        let Ok(trust) = self.drawn_for(list) else {
            return;
        };
        if !self.previews.draws.agreed.contains(trust.path()) {
            return;
        }
        let previews = self.of_function(list, row);
        let keys: Vec<Key> = previews.iter().map(|(key, _)| key.clone()).collect();
        let disk = list.disk;
        let job = self.function_of(list, row).map(|(file, function)| Job {
            trust: trust.clone(),
            file,
            function,
            previews,
        });
        let number = self.previews.draws.next;
        self.previews.draws.next += 1;
        let waker = self.waker.clone();
        let started = job.map_err(str::to_owned).and_then(|job| {
            compose::start(
                job,
                Arc::clone(&self.previews.draws.place),
                move |ended, folder| {
                    let drew = Drew {
                        number,
                        ended,
                        folder,
                    };
                    let _ = waker.send(UserEvent::Preview(Done(What::Drew(drew))));
                },
            )
        });
        if let Some(list) = &mut self.previews.list {
            for key in &keys {
                list.drawings.began(key.clone(), Instant::now(), disk);
            }
        }
        match started {
            Ok(handle) => {
                let draws = &mut self.previews.draws;
                draws.waits = Some(trust.clone());
                draws.running = Some(Running {
                    number,
                    trust,
                    handle,
                    keys,
                });
            }
            Err(why) => self.none_drawn(keys, &why),
        }
    }

    /// The previews of the function of `row`, by what `android` calls them by.
    fn of_function(&self, list: &List, row: &NamedPreview) -> Vec<(Key, Own)> {
        let Some(file) = self.editor.buffer(list.of) else {
            return Vec::new();
        };
        let bare = |of: &NamedPreview| {
            let end = of.end.min(file.text().len());
            let text = file.text().slice(of.start.min(end)..end);
            !text.to_string().contains('(')
        };
        let own = |of: &NamedPreview| match of.named {
            true => Own::Name(of.name.clone()),
            false if bare(of) => Own::Bare,
            false => Own::Unnamed,
        };
        (list.rows.iter().enumerate())
            .filter(|(_, of)| of.definition == row.definition)
            .map(|(at, of)| (super::choice::key_of(&list.rows, at), own(of)))
            .collect()
    }

    /// The list's file and the function of `row`, as `android` takes it, or why it cannot.
    fn function_of(
        &self,
        list: &List,
        row: &NamedPreview,
    ) -> Result<(PathBuf, String), &'static str> {
        let file = self.editor.buffer(list.of).ok_or(NO_NAME)?;
        let path = file.path().ok_or(NO_NAME)?;
        let mut defuns = file.defuns().ok_or(NO_NAME)?.iter().peekable();
        // The package stands before every definition.
        let head = defuns
            .peek()
            .map_or(0, |first| first.range.start.min(file.text().len()));
        let around = |of: &std::ops::Range<usize>| {
            of.start < row.definition.start && of.end >= row.definition.end
        };
        if defuns.any(|defun| around(&defun.range)) {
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

    /// A drawing ended.
    pub(super) fn preview_drew(&mut self, drew: Drew) {
        let draws = &mut self.previews.draws;
        let Some(running) = draws
            .running
            .take_if(|running| running.number == drew.number)
        else {
            return;
        };
        match drew.ended {
            Ended::Stopped => {
                for key in &running.keys {
                    if let Some(list) = &mut self.previews.list
                        && let Some(drawing) = list.drawings.get_mut(key)
                    {
                        drawing.stopped();
                    }
                }
            }
            Ended::Failed(why) => self.none_drawn(running.keys, &why),
            Ended::Drew(drawn) => {
                let any = |(_, drawn): &(Key, Drawn)| matches!(drawn, Drawn::Picture(_));
                let failed = !drawn.iter().any(any);
                for (key, drawn) in drawn {
                    self.preview_drawn(key, drawn, drew.folder.clone());
                }
                self.count_drawing(failed);
            }
        }
        self.note_previews(false);
        self.request_redraw();
    }

    fn none_drawn(&mut self, keys: Vec<Key>, why: &str) {
        for key in keys {
            self.preview_drawn(key, Drawn::Failed(why.to_owned()), None);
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
        super::waiting::end(Arc::clone(&self.previews.draws.place));
    }

    /// At oso's exit: ends the drawing and what waits, and waits for nothing.
    pub(in crate::app) fn leave_previews(&mut self) {
        let draws = &mut self.previews.draws;
        if let Some(running) = draws.running.take() {
            running.trust.revoke();
            running.handle.end();
        }
        super::waiting::leave(&draws.place);
    }
}
