//! Annotations in the app (ADR 0209): a file's lines, each with the commit that last changed
//! it, coloured by its age, as Emacs's `vc-annotate` shows them, one annotation per file, each
//! with a thread of its own, and what the keys on its lines ask.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here runs git or lays out a
//! text: each annotation's thread, `oso-vcs-blame`, does, and its text goes in at O(1), with
//! what it replaces freed off the UI thread.
//!
//! - An annotation runs git, so only for a trusted project, and never for a file that may hold
//!   secrets, by its buffer's verdict or its name (ADR 0028, ADR 0044).
//! - `C-x v g` gives git the buffer's text as it is now: its unsaved and uncommitted lines say
//!   `uncommitted`. `C-u C-x v g` annotates the file as a revision read in a prompt holds it.
//! - The text is what it was when read. Once the file's buffer changes, the modeline says the
//!   annotation is stale; the person's save of that buffer reads it again while a window shows
//!   it, and so does `g`. An agent's save only leaves it stale (ADR 0118).
//! - `RET` goes to the same line of the file's buffer, and says when the lines may differ.
//! - What the keys on a line ask of its commit, another revision, the graph or a review, is
//!   `acts`' (step 2).
//! - A text waits while the editor's text must not change; one that comes for an older
//!   request, or for an annotation gone, is freed off the UI thread.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::{Acted, BufferId};
use oso_core::editor::{BlameAct, BlameTarget, GitRequest, GitShown};
use oso_core::project::ProjectId;

use super::super::{App, UserEvent};
use super::let_go::Annotated;
use crate::commands::vcs::blame::RESTRICTED;
use crate::git::TrustedRoot;
use crate::vcs::blame::MAX_LINES;
use crate::vcs::blame::work::{BlameReport, BlameRequest, BlameWorker, Input};
use crate::vcs::blame::write::{Built, Laid};

mod acts;

/// What an annotation's thread sent the UI thread, as its `serial`th start.
pub(crate) struct BlameEvent {
    buffer: BufferId,
    serial: u64,
    report: BlameReport,
}

impl std::fmt::Debug for BlameEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlameEvent")
            .field("serial", &self.serial)
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

/// An annotation as the app knows it.
struct Annotation {
    buffer: BufferId,
    project: ProjectId,
    root: TrustedRoot,
    /// The file, as its buffer visits it, and as git names it now.
    path: PathBuf,
    head: Vec<u8>,
    /// The file's name in the revision shown, or to read.
    name: Vec<u8>,
    /// The file's buffer, whose text `C-x v g` gives git.
    source: BufferId,
    /// What it annotates: the buffer's text, or the revision as typed.
    target: BlameTarget,
    columns: bool,
    serial: u64,
    worker: Option<BlameWorker>,
    /// The newest request's generation; a report of an older one is dropped.
    asked: u64,
    /// The line the next text puts point on, as after `C-x v g`.
    fresh: Option<usize>,
    /// A read is under way: the text shown is not yet the one asked for.
    loading: bool,
    /// The file's buffer's revision when its text was given, for a read of it.
    read_revision: Option<u64>,
    /// The commit the text shown annotates, for a revision's.
    commit: Option<String>,
    /// The buffer changed since its text was read.
    stale: bool,
    /// What each line of the text shown is.
    built: Arc<Built>,
    /// The buffers of files at a revision `f` showed (step 3).
    files: Vec<BufferId>,
    /// The newest text, held while the editor's text must not change.
    waiting: Option<Box<Shown>>,
}

impl Annotation {
    /// A new annotation of the file at `path`, of the buffer `source`, in `buffer`, with
    /// nothing read yet.
    fn new(
        buffer: BufferId,
        project: ProjectId,
        root: TrustedRoot,
        path: PathBuf,
        source: BufferId,
    ) -> Annotation {
        Annotation {
            buffer,
            project,
            root,
            path,
            head: Vec::new(),
            name: Vec::new(),
            source,
            target: BlameTarget::Buffer,
            columns: true,
            serial: 0,
            worker: None,
            asked: 0,
            fresh: None,
            loading: false,
            read_revision: None,
            commit: None,
            stale: false,
            built: Arc::default(),
            files: Vec::new(),
            waiting: None,
        }
    }
}

/// A text the thread laid out, of the commit annotated (`None` for a buffer's text), under the
/// file's name there.
struct Shown {
    laid: Laid,
    commit: Option<String>,
    name: Vec<u8>,
}

/// The annotations the app keeps.
#[derive(Default)]
pub(super) struct Blames {
    open: Vec<Annotation>,
    serial: u64,
    generation: u64,
}

impl App {
    /// Carries out what an annotation's commands asked.
    pub(super) fn git_blame_request(&mut self, request: GitRequest) {
        match request {
            GitRequest::Blame { buffer, target } => self.annotate(buffer, target),
            GitRequest::BlameAct { buffer, act, line } => {
                let Some(index) = self.blame_index(buffer) else {
                    if act == BlameAct::Refresh {
                        self.blame_again(buffer);
                    }
                    return;
                };
                match act {
                    BlameAct::Refresh => self.read_blame(index),
                    BlameAct::Visit => self.visit_blamed(index, line),
                    BlameAct::ToggleColumns => self.toggle_blame_columns(index),
                    act => self.blame_act(index, act, line),
                }
            }
            // The others are not an annotation's (`requests::concern`).
            _ => {}
        }
    }

    /// Annotates the file the buffer `source` visits, as `target` says, in its annotation,
    /// shown in the selected window at the line point is on.
    fn annotate(&mut self, source: BufferId, target: BlameTarget) {
        let Some(file) = self.editor.buffer(source) else {
            return;
        };
        let Some(path) = file.path().map(PathBuf::from) else {
            return self.editor.message("This buffer visits no file");
        };
        if let Some(why) = file.why_withheld() {
            return self
                .editor
                .message(why.says("A file that may hold secrets is not annotated"));
        }
        let Some(project) = file.project() else {
            return self.editor.message("This file is of no project");
        };
        if file.text().max_point().row >= MAX_LINES {
            return self.editor.message(format!(
                "The file is longer than an annotation reads ({MAX_LINES} lines)"
            ));
        }
        let Some(root) = TrustedRoot::of(&self.editor, project) else {
            return self.editor.message(RESTRICTED);
        };
        let name = (path.strip_prefix(root.path()).ok()).and_then(crate::git::name_of);
        let Some(name) = name else {
            return self
                .editor
                .message("The file is not one under the project's root");
        };
        if crate::git::may_hold_secrets(root.path(), &name) {
            return self
                .editor
                .message("A file that may hold secrets is not annotated");
        }
        let window = self.editor.window().id();
        let line = (self.editor.git_points(source).iter())
            .find(|(shown, _)| *shown == window)
            .map_or(0, |(_, line)| *line);
        let kept = (self.gits.blames.open.iter()).position(|open| open.path == path);
        let index = kept.unwrap_or_else(|| {
            let shown = self.editor.buffer(source).map_or("", |file| file.name());
            let buffer = match self.gits.let_go.blame_of(&path) {
                Some(buffer) => buffer,
                None => (self.editor).add_git_blame(project, format!("*annotate: {shown}*")),
            };
            self.gits.let_go.take_blame(buffer);
            let annotation = Annotation::new(buffer, project, root.clone(), path.clone(), source);
            self.gits.blames.open.push(annotation);
            self.gits.blames.open.len() - 1
        });
        let open = &mut self.gits.blames.open[index];
        if open.root.revoked() {
            open.root = root;
            open.worker = None;
        }
        open.head.clone_from(&name);
        open.name = name;
        open.source = source;
        open.target = target;
        open.fresh = Some(line);
        let buffer = open.buffer;
        self.editor.show(buffer);
        self.read_blame(index);
        self.request_redraw();
    }

    /// Asks the annotation at `index` to read its file again, if its project is still trusted.
    fn read_blame(&mut self, index: usize) {
        let open = &self.gits.blames.open[index];
        let path = open.name.clone();
        let (input, revision) = match &open.target {
            BlameTarget::Buffer => {
                let Some(file) = (self.editor.buffer(open.source))
                    .filter(|file| file.path() == Some(open.path.as_path()))
                else {
                    return self
                        .editor
                        .message("The file's buffer is gone: C-x v g in it annotates it again");
                };
                if let Some(why) = file.why_withheld() {
                    return self
                        .editor
                        .message(why.says("A file that may hold secrets is not annotated"));
                }
                let input = Input::Text {
                    text: file.text().clone(),
                    bom: file.file_info().bom,
                };
                (input, Some(file.revision()))
            }
            BlameTarget::Revision(revision) => (Input::Revision(revision.clone()), None),
        };
        self.ask_blame(index, path, input, revision);
    }

    /// Asks the thread of the annotation at `index` to annotate the file git names `path` from
    /// `input`, the file's buffer at `revision` for a buffer's text.
    fn ask_blame(&mut self, index: usize, path: Vec<u8>, input: Input, revision: Option<u64>) {
        let columns = self.gits.blames.open[index].columns;
        let request = |generation| BlameRequest::Read {
            generation,
            path,
            input,
            columns,
        };
        if self.ask_blame_thread(index, request) {
            let open = &mut self.gits.blames.open[index];
            open.read_revision = revision;
            open.loading = true;
            self.editor.message("Annotating...");
        }
    }

    /// Asks the thread of the annotation at `index` for what `request` makes of a new
    /// generation, if its project is still trusted, starting the thread if it has none; whether
    /// it was asked.
    fn ask_blame_thread(
        &mut self,
        index: usize,
        request: impl FnOnce(u64) -> BlameRequest,
    ) -> bool {
        if !self
            .editor
            .project_trusted(self.gits.blames.open[index].project)
        {
            self.gits.blames.open[index].root.revoke();
            self.editor.message(RESTRICTED);
            return false;
        }
        if self.gits.blames.open[index].worker.is_none() {
            self.start_blame_worker(index);
        }
        self.gits.blames.generation += 1;
        let generation = self.gits.blames.generation;
        let open = &mut self.gits.blames.open[index];
        open.asked = generation;
        let asked = (open.worker.as_ref()).is_some_and(|worker| worker.ask(request(generation)));
        if !asked {
            // The next read starts a thread again.
            open.worker = None;
            self.editor
                .message("The annotation's thread had ended: g reads it again");
        }
        asked
    }

    fn start_blame_worker(&mut self, index: usize) {
        self.gits.blames.serial += 1;
        let serial = self.gits.blames.serial;
        let open = &mut self.gits.blames.open[index];
        open.serial = serial;
        let buffer = open.buffer;
        let waker = self.waker.clone();
        let started = BlameWorker::start(
            open.root.clone(),
            super::super::reviews::state(),
            move |report| {
                waker.send(UserEvent::Blame(BlameEvent {
                    buffer,
                    serial,
                    report,
                }))
            },
        );
        match started {
            Ok(worker) => self.gits.blames.open[index].worker = Some(worker),
            Err(e) => self
                .editor
                .error(format!("Cannot start the annotation's thread: {e}")),
        }
    }

    /// An annotation's thread reported.
    pub(in crate::app) fn blame_reported(&mut self, event: BlameEvent) {
        let BlameEvent {
            buffer,
            serial,
            report,
        } = event;
        let Some(index) = self.blame_index(buffer) else {
            return self.freer.free(report);
        };
        let open = &mut self.gits.blames.open[index];
        if open.serial != serial {
            return self.freer.free(report);
        }
        match report {
            BlameReport::Laid {
                generation,
                laid,
                commit,
                name,
                cut,
            } if generation == open.asked => {
                if cut {
                    self.editor
                        .message(format!("Only the first {MAX_LINES} lines are annotated"));
                } else {
                    self.editor.message("Annotating... done");
                }
                let shown = Shown {
                    laid: *laid,
                    commit,
                    name,
                };
                if self.editor.reload_waits() {
                    let old = self.gits.blames.open[index]
                        .waiting
                        .replace(Box::new(shown));
                    self.freer.free(old);
                } else {
                    self.put_in_blame(index, shown);
                }
            }
            BlameReport::Said { generation, said } if generation == open.asked => {
                open.fresh = None;
                open.loading = false;
                self.editor.message(said);
            }
            BlameReport::File {
                generation,
                id,
                name,
                line,
                text,
            } if generation == open.asked => {
                self.show_blamed_revision(index, (id, name, line), *text);
            }
            BlameReport::Failed { generation, why } if generation == open.asked => {
                open.loading = false;
                let why = crate::commands::review::one_line(&why, super::MAX_MESSAGE);
                self.editor.error(format!("git: {why}"));
            }
            // An older request's: a newer one is under way.
            report => self.freer.free(report),
        }
        self.request_redraw();
    }

    fn put_in_blame(&mut self, index: usize, shown: Shown) {
        let Shown { laid, commit, name } = shown;
        let Laid {
            text,
            highlights,
            built,
        } = laid;
        let open = &mut self.gits.blames.open[index];
        let buffer = open.buffer;
        // A revision reached by a step or a line's commit is the one `g` reads again.
        if let Some(id) = &commit {
            open.target = BlameTarget::Revision(id.clone());
        }
        open.commit = commit;
        open.name = name;
        open.loading = false;
        let old_built = std::mem::replace(&mut open.built, built);
        open.stale = false;
        let (line, lines) = match open.fresh.take() {
            Some(line) => (line, Vec::new()),
            None => {
                let lines = self.editor.git_points(buffer);
                (lines.first().map_or(0, |(_, line)| *line), lines)
            }
        };
        let old_text =
            (self.editor.buffer(buffer)).map(|shown| (shown.text().clone(), shown.display()));
        let shown = GitShown {
            highlights,
            outline: Vec::new(),
            line,
            lines,
        };
        let refused = self.editor.set_git_text(buffer, text, shown);
        self.freer.free((old_text, refused, old_built));
        self.set_blame_note(index);
        self.buffers_changed();
    }

    /// Says in the annotation's modeline what it annotates, and whether it is stale.
    fn set_blame_note(&mut self, index: usize) {
        let open = &self.gits.blames.open[index];
        let mut note = match &open.commit {
            Some(id) => format!("at {}", id.get(..8).unwrap_or(id)),
            None => String::new(),
        };
        if open.stale {
            if !note.is_empty() {
                note.push_str(", ");
            }
            note.push_str("stale: g reads it again");
        }
        self.editor.set_mode_note(open.buffer, note);
    }

    /// Goes to the file's line `line` from the annotation at `index`, saying when the lines
    /// may differ from the annotation's.
    fn visit_blamed(&mut self, index: usize, line: usize) {
        let open = &self.gits.blames.open[index];
        let note = if let Some(id) = &open.commit {
            Some(format!(
                "Annotated as {} has it: the lines may differ",
                id.get(..8).unwrap_or(id)
            ))
        } else if open.stale {
            Some("The buffer changed since it was annotated: the lines may differ".to_owned())
        } else {
            None
        };
        let path = open.path.clone();
        self.editor
            .request_visit_at(path, oso_core::load::UNASKED, line + 1, 0);
        self.serve_files();
        if let Some(note) = note {
            self.editor.message(note);
        }
    }

    /// Shows or hides the columns of the annotation at `index`, without git.
    fn toggle_blame_columns(&mut self, index: usize) {
        self.gits.blames.generation += 1;
        let generation = self.gits.blames.generation;
        let open = &mut self.gits.blames.open[index];
        open.columns = !open.columns;
        open.asked = generation;
        let columns = open.columns;
        let asked = (open.worker.as_ref()).is_some_and(|worker| {
            worker.ask(BlameRequest::Lay {
                generation,
                columns,
            })
        });
        if !asked {
            self.read_blame(index);
        }
    }

    /// After each event: forgets killed annotations and those no longer trusted, revoking
    /// their roots, marks stale those whose file's buffer changed, and puts in a text that
    /// waited.
    pub(super) fn sync_blames(&mut self) {
        let editor = &self.editor;
        let gone: Vec<usize> = (self.gits.blames.open.iter().enumerate())
            .filter(|(_, open)| {
                editor.git_blame_of(open.buffer).is_none() || !editor.project_trusted(open.project)
            })
            .map(|(index, _)| index)
            .collect();
        for index in gone.into_iter().rev() {
            let open = self.gits.blames.open.remove(index);
            // What is queued on its thread finds the root revoked, and runs no git.
            open.root.revoke();
            self.editor.set_mode_note(open.buffer, String::new());
            self.freer.free((open.waiting, open.built));
            let shown = Annotated {
                path: open.path,
                head: open.head,
                name: open.name,
                source: open.source,
                target: open.target,
                columns: open.columns,
            };
            (self.gits.let_go).blame(open.buffer, open.project, shown);
            // Its files at a revision go with it.
            for file in open.files {
                if let Some(gone) = self.editor.remove_internal_buffer(file) {
                    self.freer.free(gone);
                }
            }
        }
        // A file at a revision no window shows now is let go.
        for index in 0..self.gits.blames.open.len() {
            if !self.gits.blames.open[index].files.is_empty() {
                self.drop_unshown_revisions(index);
            }
        }
        for index in 0..self.gits.blames.open.len() {
            let open = &self.gits.blames.open[index];
            let Some(read) = open.read_revision.filter(|_| !open.stale) else {
                continue;
            };
            let now = self.editor.buffer(open.source).map(|file| file.revision());
            if now != Some(read) {
                self.gits.blames.open[index].stale = true;
                self.set_blame_note(index);
            }
        }
        if !self.editor.reload_waits() {
            for index in 0..self.gits.blames.open.len() {
                if let Some(shown) = self.gits.blames.open[index].waiting.take() {
                    self.put_in_blame(index, *shown);
                    self.request_redraw();
                }
            }
        }
    }

    /// The buffer `buffer` was saved, `by` the person or an agent: an annotation of its text
    /// that is stale is read again if the person saved and a window shows it.
    pub(super) fn blame_saved(&mut self, buffer: BufferId, by: Acted) {
        if by == Acted::Agent {
            return;
        }
        for index in 0..self.gits.blames.open.len() {
            let open = &self.gits.blames.open[index];
            let of_text = open.source == buffer && open.target == BlameTarget::Buffer;
            let shown = (self.editor.windows()).any(|window| window.buffer() == open.buffer);
            let changed = open.stale
                || (open.read_revision) != self.editor.buffer(buffer).map(|file| file.revision());
            if of_text && shown && changed {
                self.read_blame(index);
            }
        }
    }

    fn blame_index(&self, buffer: BufferId) -> Option<usize> {
        (self.gits.blames.open.iter()).position(|open| open.buffer == buffer)
    }
}
