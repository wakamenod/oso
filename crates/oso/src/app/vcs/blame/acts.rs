//! What an annotation's keys ask of a line's commit or of the revision shown (ADR 0209, step
//! 2), as Emacs's `vc-annotate` keys: `a` the revision before the line's commit, `n` and `p`
//! the next and the previous revision of the file, `j` the line's commit, `w` the buffer's
//! text again; `l` the line's commit in the graph, `d` and `=` its review of the file alone,
//! `D` of all its files.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A line's commit is the table's (`Built`, laid out with the text), never the text's; every
//!   revision goes to git as the whole id git gave, and a step is found on the annotation's
//!   thread.
//! - A revision is annotated in the same buffer, with point on the same line, as Emacs keeps
//!   it; `g` then reads that revision again.
//! - A line no commit has offers no commit to `j`, `l`, `d` and `D`; one whose commit has no
//!   earlier revision that held it offers none to `a`.
//! - While a read is under way, the keys of a line's commit wait for it: the line's commit is
//!   the text shown's, which the next text may change.

use oso_core::editor::{BlameAct, BlameTarget, GitRequest, GraphScope};

use super::super::super::App;
use crate::vcs::blame::work::Input;

/// What an annotation says of a line no commit has.
const UNCOMMITTED: &str = "This line is not committed yet";

impl App {
    /// What `act` asks of the line `line` of the annotation at `index`.
    pub(super) fn blame_act(&mut self, index: usize, act: BlameAct, line: usize) {
        let open = &self.gits.blames.open[index];
        // A line's commit is the text shown's: while another is read, it may not be the one
        // the next text gives that line.
        let of_line = !matches!(act, BlameAct::Step { .. } | BlameAct::Working);
        if of_line && open.loading {
            return self.editor.message("Annotating... wait for it");
        }
        let at = open.built.line(line).map(|(commit, name)| {
            (
                commit.id.clone(),
                commit.uncommitted,
                commit.previous.clone(),
                name.to_vec(),
            )
        });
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
            BlameAct::PreviousToLine => {
                let Some((_, _, previous, _)) = at else {
                    return self.editor.message("No commit on this line");
                };
                let Some((id, name)) = previous else {
                    return self.editor.message("No earlier revision held this line");
                };
                self.blame_revision(index, id, name, line);
            }
            BlameAct::RevisionAtLine => {
                let Some((id, uncommitted, _, name)) = at else {
                    return self.editor.message("No commit on this line");
                };
                if uncommitted {
                    return self.editor.message(UNCOMMITTED);
                }
                if open.commit.as_deref() == Some(id.as_str()) && open.name == name {
                    let short = id.get(..8).unwrap_or(&id).to_owned();
                    return self.editor.message(format!("This is {short} already"));
                }
                self.blame_revision(index, id, name, line);
            }
            BlameAct::Log | BlameAct::Diff | BlameAct::ChangesetDiff => {
                let Some((id, uncommitted, _, name)) = at else {
                    return self.editor.message("No commit on this line");
                };
                if uncommitted {
                    return self.editor.message(UNCOMMITTED);
                }
                let project = open.project;
                match act {
                    BlameAct::Log => self.git_graph_request(GitRequest::Graph {
                        project,
                        scope: GraphScope::Named(id),
                    }),
                    BlameAct::Diff => {
                        let name = String::from_utf8_lossy(&name).into_owned();
                        self.open_commit_review(project, id, Some(&name));
                    }
                    _ => self.open_commit_review(project, id, None),
                }
            }
            // The annotation's own, which `git_blame_request` carries out.
            BlameAct::Refresh | BlameAct::Visit | BlameAct::ToggleColumns => {}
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
}
