//! What an annotation's keys ask of a line's commit or of the revision shown (ADR 0209, step
//! 2), as Emacs's `vc-annotate` keys: `a` the revision before the line's commit, `n` and `p`
//! the next and the previous revision of the file, `j` the line's commit, `w` the buffer's
//! text again; `L` the line's commit in the graph, `d` and `=` its review of the file alone,
//! `D` of all its files; from step 3 `f`, the file as the line's commit holds it; and from
//! step 4 `l`, the file's log from the line's commit, following its renames.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A line's commit is the table's (`Built`, laid out with the text), never the text's; every
//!   revision goes to git as the whole id git gave, and a step is found on the annotation's
//!   thread.
//! - A revision is annotated in the same buffer, with point on the same line, as Emacs keeps
//!   it; `g` then reads that revision again.
//! - An annotation let go with its project's trust starts anew on `g`, as it was.
//! - A line no commit has offers no commit to `j`, `l`, `L`, `d`, `D` and `f`; one whose commit has
//!   no earlier revision that held it offers none to `a`.
//! - While a read is under way, the keys of a line's commit wait for it: the line's commit is
//!   the text shown's, which the next text may change.
//! - `f` shows no file whose name there may hold secrets (ADR 0044): its text is read on the
//!   annotation's thread and goes into a read-only buffer highlighted as its name says, which
//!   the annotation lets go once no window shows it.

use std::path::Path;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{BlameAct, BlameTarget, GitRequest, GraphScope};
use oso_core::load::Reloaded;
use oso_core::project::ProjectId;
use oso_core::selection::SelectionSet;

use super::super::super::App;
use super::super::graph::Shows;
use super::super::let_go::Annotated;
use super::Annotation;
use crate::commands::vcs::blame::RESTRICTED;
use crate::git::TrustedRoot;
use crate::vcs::blame::work::{BlameRequest, Input};

/// What an annotation says of a line no commit has.
const UNCOMMITTED: &str = "This line is not committed yet";

/// What a line of an annotation is, as its table says.
struct Line {
    id: String,
    uncommitted: bool,
    previous: Option<(String, Vec<u8>)>,
    /// The file's name in the line's commit.
    name: Vec<u8>,
    /// The line's line in that commit's file, from 1.
    orig: u32,
}

impl App {
    /// Reads the annotation let go in `buffer` again, as `shown` was, with point on the line it is
    /// on, if its project is trusted.
    pub(in crate::app::vcs) fn annotated_again(
        &mut self,
        buffer: BufferId,
        project: ProjectId,
        shown: Annotated,
    ) {
        let Some(root) = TrustedRoot::of(&self.editor, project) else {
            return self.editor.message(RESTRICTED);
        };
        let mut open = Annotation::new(buffer, project, root, shown.path, shown.source);
        (open.head, open.name) = (shown.head, shown.name);
        (open.target, open.columns) = (shown.target, shown.columns);
        let window = self.editor.window().id();
        open.fresh = (self.editor.git_points(buffer).iter())
            .find(|(shown, _)| *shown == window)
            .map(|(_, line)| *line);
        self.gits.blames.open.push(open);
        self.read_blame(self.gits.blames.open.len() - 1);
        self.request_redraw();
    }

    /// What `act` asks of the line `line` of the annotation at `index`.
    pub(super) fn blame_act(&mut self, index: usize, act: BlameAct, line: usize) {
        let open = &self.gits.blames.open[index];
        // A line's commit is the text shown's: while another is read, it may not be the one
        // the next text gives that line.
        let of_line = !matches!(act, BlameAct::Step { .. } | BlameAct::Working);
        if of_line && open.loading {
            return self.editor.message("Annotating... wait for it");
        }
        match act {
            BlameAct::Step { by } => {
                let input = Input::Step {
                    from: open.commit.clone(),
                    shown: open.name.clone(),
                    by,
                };
                let head = open.head.clone();
                self.gits.blames.open[index].fresh = Some(line);
                self.ask_blame(index, head, input, None);
            }
            BlameAct::Working => {
                if open.target == BlameTarget::Buffer {
                    return self.editor.message("This is the buffer's text already");
                }
                let open = &mut self.gits.blames.open[index];
                open.target = BlameTarget::Buffer;
                open.name.clone_from(&open.head);
                open.fresh = Some(line);
                self.read_blame(index);
            }
            // The annotation's own, which `git_blame_request` carries out.
            BlameAct::Refresh | BlameAct::Visit | BlameAct::ToggleColumns => {}
            act => self.line_act(index, act, line),
        }
    }

    /// What `act` asks of the commit of the line `line` of the annotation at `index`.
    fn line_act(&mut self, index: usize, act: BlameAct, line: usize) {
        let open = &self.gits.blames.open[index];
        let Some(at) = open.built.line(line).map(|at| Line {
            id: at.commit.id.clone(),
            uncommitted: at.commit.uncommitted,
            previous: at.commit.previous.clone(),
            name: at.name.to_vec(),
            orig: at.orig,
        }) else {
            return self.editor.message("No commit on this line");
        };
        if act == BlameAct::PreviousToLine {
            let Some((id, name)) = at.previous else {
                return self.editor.message("No earlier revision held this line");
            };
            return self.blame_revision(index, id, name, line);
        }
        if at.uncommitted {
            return self.editor.message(UNCOMMITTED);
        }
        let project = open.project;
        match act {
            BlameAct::RevisionAtLine => {
                if open.commit.as_deref() == Some(at.id.as_str()) && open.name == at.name {
                    let short = at.id.get(..8).unwrap_or(&at.id).to_owned();
                    return self.editor.message(format!("This is {short} already"));
                }
                self.blame_revision(index, at.id, at.name, line);
            }
            BlameAct::Log => self.git_graph_request(GitRequest::Graph {
                project,
                scope: GraphScope::Named(at.id),
            }),
            BlameAct::FileLog => self.show_graph(
                project,
                Shows::File {
                    from: at.id,
                    name: at.name,
                },
            ),
            BlameAct::Diff => {
                let name = String::from_utf8_lossy(&at.name).into_owned();
                self.open_commit_review(project, at.id, Some(&name));
            }
            BlameAct::ChangesetDiff => self.open_commit_review(project, at.id, None),
            BlameAct::FindRevision => self.find_blamed_revision(index, at),
            _ => {}
        }
    }

    /// Annotates the commit `id`'s file, git's name for it there `name`, in the annotation at
    /// `index`, with point on `line`.
    fn blame_revision(&mut self, index: usize, id: String, name: Vec<u8>, line: usize) {
        let open = &mut self.gits.blames.open[index];
        open.target = BlameTarget::Revision(id.clone());
        open.name.clone_from(&name);
        open.fresh = Some(line);
        self.ask_blame(index, name, Input::Revision(id), None);
    }

    /// Asks the thread of the annotation at `index` for the file as the line's commit `at`
    /// holds it (`f`), unless its name there may hold secrets.
    fn find_blamed_revision(&mut self, index: usize, at: Line) {
        let open = &self.gits.blames.open[index];
        if crate::git::may_hold_secrets(open.root.path(), &at.name) {
            return self
                .editor
                .message("A file that may hold secrets is not shown");
        }
        let request = |generation| BlameRequest::Show {
            generation,
            id: at.id,
            name: at.name,
            line: at.orig,
        };
        self.ask_blame_thread(index, request);
    }

    /// Shows `text`, the file git names `name` as the commit `id` holds it, read for the
    /// annotation at `index`, in a read-only buffer of its own in the selected window, at its
    /// line `line`. The annotation's other such buffers that no window shows go.
    pub(super) fn show_blamed_revision(
        &mut self,
        index: usize,
        (id, name, line): (String, Vec<u8>, u32),
        text: Reloaded,
    ) {
        self.drop_unshown_revisions(index);
        let shown = String::from_utf8_lossy(&name).into_owned();
        let base = shown.rsplit('/').next().unwrap_or(&shown);
        let short = id.get(..8).unwrap_or(&id);
        let mode = Mode::for_path(Path::new(&shown));
        let buffer = self
            .editor
            .add_side_buffer(format!("*{base} at {short}*"), mode);
        self.gits.blames.open[index].files.push(buffer);
        let left = self.editor.set_internal_reloaded(buffer, text);
        self.freer.free(left);
        let window = self.editor.window().id();
        self.editor.show_in(window, buffer);
        let (window, file) = self.editor.current_mut();
        let text = file.text();
        let row = (line.max(1) as usize - 1).min(text.max_point().row);
        window.selections = SelectionSet::new(text.line_start(row));
        self.editor.follow_cursor();
        self.editor
            .message(format!("{shown} as {short} holds it, read-only"));
        self.buffers_changed();
    }

    /// Lets go of the buffers of files at a revision the annotation at `index` showed that no
    /// window shows now, freed off the UI thread.
    pub(super) fn drop_unshown_revisions(&mut self, index: usize) {
        let mut shown = Vec::new();
        self.editor.shown_ranges(&mut shown);
        let files = std::mem::take(&mut self.gits.blames.open[index].files);
        let mut kept = Vec::with_capacity(files.len());
        for file in files {
            if shown.iter().any(|(id, _)| *id == file) {
                kept.push(file);
            } else if let Some(gone) = self.editor.remove_internal_buffer(file) {
                self.freer.free(gone);
            }
        }
        self.gits.blames.open[index].files = kept;
    }
}
