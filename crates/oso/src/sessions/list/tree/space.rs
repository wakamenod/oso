//! The space level of `*Spaces*`' tree (ADR 0136, step 2): a space's row with its roll-up,
//! its repositories' rows when it has several, the worktrees of each, and `Archived spaces`.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

use std::time::Instant;

use oso_core::syntax::Highlight;

use super::super::{Entry, Fold, Group, Key, LEAD, Line, List, Rendered, Row, face, mark, rank};
use super::{
    INDENT, Project, QUIET_AFTER, SpaceRows, Worktree, cells, cut, cut_middle, heading,
    named_heading, pad, section, worst,
};
use crate::sessions::recap::clean;
use crate::sessions::state::State;

/// What a space's rows note besides its name (ADR 0275, section 8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Noted {
    /// Its slug: a worktree of another space whose branch starts with it and `/` is marked.
    pub slug: String,
    /// Its issue, as the space keeps it.
    pub issue: String,
    /// What another space with the same issue is called.
    pub also_in: Option<String>,
}

impl List {
    /// A space's row, then what it holds unless it is folded: by default, while another space
    /// is in front, even while its sessions work or need input (ADR 0140, amending ADR 0136,
    /// step 2, Q4). A
    /// space of one repository shows that repository's worktrees right under its row (Q1).
    pub(super) fn space(
        &self,
        out: &mut Rendered,
        (space, orchestrator): (&SpaceRows, &[&Entry]),
        placed: &[Vec<Vec<&Entry>>],
        width: usize,
        now: Instant,
    ) {
        let mut all: Vec<&Entry> = placed.iter().flatten().flatten().copied().collect();
        all.extend(orchestrator.iter().copied());
        let front = self.tree.front_space.as_ref() == Some(&space.id);
        // With no space in front, none is folded. A busy one's roll-up shows its state.
        let behind = self.tree.front_space.is_some() && !front;
        let folded = self.space_folded(&space.id, behind);
        let head = format!("{LEAD}{} ", if folded { '▸' } else { '▾' });
        // A space an agent made says so, as its description is that agent's (ADR 0265).
        let mut name = match &space.made_by {
            Some(by) => format!("{} (made by {})", clean(&space.name), clean(by)),
            None => clean(&space.name),
        };
        // A permanent space is listed first, and says so (ADR 0275).
        if space.permanent {
            name.push_str(" (permanent)");
        }
        // Workers' ends wait for its orchestrator, which does not run (ADR 0302, section 4).
        if space.wake_waits {
            name.push_str(" (wake waits)");
        }
        // Its issue, where its name does not end with its `#N` (ADR 0275, section 8).
        let issue = crate::sessions::spaces::issue::Issue::parse(&space.noted.issue);
        let ends = issue
            .number()
            .is_some_and(|n| space.name.ends_with(&format!("#{n}")));
        if !space.noted.issue.is_empty() && !ends {
            name.push_str(&format!("  {}", clean(&space.noted.issue)));
        }
        // Another space with the same issue: a tag of its own, which a cut name never takes
        // the mark from (ADR 0275, section 8).
        let also_in =
            (space.noted.also_in.as_ref()).map(|other| format!("\u{29c9} {}", clean(other)));
        let line = Line::Space(space.id.clone());
        let face = if front {
            Highlight::SessionFront
        } else {
            Highlight::SessionSpace
        };
        // Its roll-up blinks while a session of oso's in it waits (ADR 0140, as amended).
        let blink = self.beat.roll_blinks(&all);
        let at = out.lines.len();
        let right_cells = section(
            out,
            (&head, &name, Some(face), also_in.as_deref()),
            roll(&all),
            (width, blink == Some(true)),
            line,
        );
        // Its roll-up is drawn while one blinks, as a session in it waits.
        if blink.is_some() {
            out.blinking.push(at);
        }
        if let Some(cells) = right_cells {
            out.bands.lit.push((at, cells));
        }
        if folded {
            return;
        }
        out.open_to = out.open_to.max(1);
        // Its orchestrator first, as the session the person talks to (ADR 0136, step 3), then
        // the earlier ones that are still there, renamed (step 5).
        let current = |entry: &&Entry| Some(entry.key) == space.orchestrator;
        let (now_row, earlier): (Vec<&Entry>, Vec<&Entry>) =
            orchestrator.iter().copied().partition(current);
        for (entry, tag) in (now_row.into_iter().map(|e| (e, "orchestrator")))
            .chain(earlier.into_iter().map(|e| (e, "earlier")))
        {
            let row = Row {
                tag: Some(tag),
                ..Row::new(entry, INDENT[1], self.beat, 0)
            };
            row.render(out, width, now);
        }
        if let [only] = space.projects.as_slice() {
            return self.body(out, (space, only), &placed[0], 1, width, now);
        }
        for (project, placed) in space.projects.iter().zip(placed) {
            self.repository(out, space, project, placed, width, now);
        }
    }

    /// A repository's row in a space of several, then its worktrees unless it is folded.
    fn repository(
        &self,
        out: &mut Rendered,
        space: &SpaceRows,
        project: &Project,
        placed: &[Vec<&Entry>],
        width: usize,
        now: Instant,
    ) {
        let all: Vec<&Entry> = placed.iter().flatten().copied().collect();
        let fold = Fold::Repository(space.id.clone(), project.root.clone());
        // One with nothing to show is folded, so that no open fold has nothing under it.
        let empty = project.worktrees.is_empty();
        let folded = empty || self.folded_as(&fold, false);
        let head = format!("{}{} ", INDENT[1], if folded { '▸' } else { '▾' });
        let line = Line::Repository(space.id.clone(), project.root.clone());
        let name = format!("{}/", clean(&project.name));
        let face = Some(Highlight::SessionRepository);
        named_heading(out, (&head, &name, face), roll(&all), width, line);
        if !folded {
            self.body(out, (space, project), placed, 2, width, now);
        }
    }

    /// A repository's worktrees at `depth`, the main checkout first and then the newest made,
    /// with those quiet for a week in a folded row of their own.
    fn body(
        &self,
        out: &mut Rendered,
        (space, project): (&SpaceRows, &Project),
        placed: &[Vec<&Entry>],
        depth: usize,
        width: usize,
        now: Instant,
    ) {
        let shown = worktree_order(project);
        let quiet_since = self
            .tree
            .wall
            .and_then(|wall| wall.checked_sub(QUIET_AFTER));
        let (quiet, shown): (Vec<usize>, Vec<usize>) = shown.into_iter().partition(|&w| {
            let worktree: &Worktree = &project.worktrees[w];
            placed[w].is_empty()
                && !worktree.primary
                && worktree
                    .active
                    .zip(quiet_since)
                    .is_some_and(|(active, since)| active < since)
        });
        for w in shown {
            self.worktree(
                out,
                (space, &project.worktrees[w], depth),
                &placed[w],
                width,
                now,
            );
        }
        if quiet.is_empty() {
            return;
        }
        let group = Group::Quiet(space.id.clone(), project.root.clone());
        let folded = self.folded(&Fold::Group(group.clone()));
        let head = format!("{}{} ", INDENT[depth], if folded { '▸' } else { '▾' });
        let name = format!("{} quiet", quiet.len());
        heading(out, (&head, &name), None, width, Line::Header(group));
        if !folded {
            for w in quiet {
                self.worktree(out, (space, &project.worktrees[w], depth), &[], width, now);
            }
        }
    }

    /// `Archived spaces`, last and folded: each closed space's name, with how many worktrees
    /// it kept and its title, dim (ADR 0275). `RET` on one opens it again.
    pub(super) fn closed(&self, out: &mut Rendered, width: usize) {
        let closed = &self.tree.closed;
        if closed.is_empty() {
            return;
        }
        let folded = self.folded(&Fold::Group(Group::ArchivedSpaces));
        let head = format!("{LEAD}{} ", if folded { '▸' } else { '▾' });
        let count = Some((closed.len().to_string(), Highlight::SessionQuiet));
        section(
            out,
            (&head, "Archived spaces", None, None),
            count,
            (width, false),
            Line::Header(Group::ArchivedSpaces),
        );
        if folded {
            return;
        }
        for space in closed {
            let head = format!("{}{} ", INDENT[1], mark(State::Stopped));
            let name = clean(&space.name);
            let room = width.saturating_sub(cells(&head) + 1);
            let mut text = format!("{head}{}", cut_middle(&name, room));
            let title = clean(&space.title);
            let mut left = room.saturating_sub(cells(&name) + 2);
            let at = text.len();
            if space.kept > 0 && left > 0 {
                let kept = match space.kept {
                    1 => "1 worktree kept".to_owned(),
                    n => format!("{n} worktrees kept"),
                };
                text.push_str("  ");
                text.push_str(&cut(&kept, left));
                left = left.saturating_sub(cells(&kept) + 2);
            }
            if !title.is_empty() && left > 0 {
                text.push_str("  ");
                text.push_str(&cut_middle(super::super::unmarked(&title), left));
            }
            let spans = [
                (INDENT[1].len()..head.len() - 1, Highlight::SessionQuiet),
                (at..text.len(), Highlight::SessionQuiet),
            ];
            let line = Line::ClosedSpace(space.id.clone());
            out.push_head_marked(&cut(&pad(&text, width), width), line, &spans, head.len());
        }
    }
}

/// The most urgent state of `sessions`, with how many are in it, for a heading's right edge.
fn roll(sessions: &[&Entry]) -> Option<(String, Highlight)> {
    worst(sessions).map(|top| {
        let n = sessions
            .iter()
            .filter(|e| rank(e.state) == rank(top.state))
            .count();
        // Another program's session is listed quiet, as its worktree's row has it.
        let shown = if matches!(top.key, Key::Hosted(_)) {
            face(top.state)
        } else {
            Highlight::SessionQuiet
        };
        (format!("{} {n}", mark(top.state)), shown)
    })
}

/// The order of `project`'s worktrees, by index: the main checkout first, then the newest made.
pub(super) fn worktree_order(project: &Project) -> Vec<usize> {
    let mut order: Vec<usize> = (0..project.worktrees.len()).collect();
    order.sort_by_key(|&w| {
        let worktree = &project.worktrees[w];
        (!worktree.primary, std::cmp::Reverse(worktree.made))
    });
    order
}
