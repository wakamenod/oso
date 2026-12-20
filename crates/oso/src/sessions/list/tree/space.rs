//! The space level of `*Spaces*`' tree (ADR 0136, step 2; ADR 0140, "A calm pane, as amended"):
//! a space's row, its orchestrator's, its repositories' rows when it has several, and the
//! worktrees of each. A space behind the one in front shows its sessions that wait for the
//! person or failed, and says what else it has.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

use super::super::page::{Edge, Heading, Page, Tag, asks, busy, says_more, under};
use super::super::{Entry, Extent, Fold, Group, Line};
use super::{Project, SpaceRows, Worktree};
use crate::sessions::recap::clean;
use crate::sessions::spaces::issue::Issue;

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

/// What a space's row says after its name.
fn space_tags(space: &SpaceRows) -> Vec<Tag<'static>> {
    let mut tags = Vec::new();
    // Workers' ends wait for its orchestrator, which does not run (ADR 0302, section 4).
    if space.wake_waits {
        tags.push(Tag::warning("wake waits"));
    }
    // A space an agent made says so, as its description is that agent's (ADR 0265).
    if let Some(by) = &space.made_by {
        tags.push(Tag::warning(format!("made by {}", clean(by))));
    }
    // A permanent space is listed first, and says so (ADR 0275).
    if space.permanent {
        tags.push(Tag::new("permanent"));
    }
    // Its issue, where its name does not end with its `#N` (ADR 0275, section 8).
    let issue = &space.noted.issue;
    let number = Issue::parse(issue).number();
    let ends = number.is_some_and(|n| space.name.ends_with(&format!("#{n}")));
    if !issue.is_empty() && !ends {
        tags.push(Tag::new(clean(issue)));
    }
    if let Some(other) = &space.noted.also_in {
        tags.push(Tag::new(format!("\u{29c9} {}", clean(other))));
    }
    tags
}

impl Page<'_> {
    /// A space's row, then what it shows: all it holds while it is in front, or no space is;
    /// else its sessions that ask for them, if any; and whatever the person chose before either. A space of
    /// one repository shows that repository's worktrees right under its row (Q1).
    pub(super) fn space(
        &mut self,
        space: &SpaceRows,
        orchestrators: &[&Entry],
        placed: &[Vec<Vec<&Entry>>],
    ) {
        let list = self.list;
        let mut all: Vec<&Entry> = placed.iter().flatten().flatten().copied().collect();
        all.extend(orchestrators);
        let front = list.tree.front_space.as_ref();
        let auto = if front.is_none_or(|id| *id == space.id) || list.folds.reveals(&space.id) {
            Extent::Whole
        } else if all.iter().any(|e| asks(e)) {
            Extent::Asking
        } else {
            Extent::Folded
        };
        let extent = list.folds.space(&space.id, auto);
        let shows = |e: &&Entry| extent == Extent::Whole || list.folds.shows(e.key, asks(e));
        let edge = match extent {
            Extent::Folded => self.roll(&all),
            Extent::Whole => Edge::Nothing,
            Extent::Asking => {
                let hidden: Vec<&Entry> = all.iter().copied().filter(|e| !shows(e)).collect();
                match hidden.len() {
                    n if n > 0 && !hidden.iter().any(|e| busy(e)) => {
                        Edge::Says(format!("{n} more"))
                    }
                    _ => self.roll(&hidden),
                }
            }
        };
        let folded = extent == Extent::Folded;
        self.heading(Heading {
            line: Line::Space(space.id.clone()),
            depth: 0,
            folded,
            name: &clean(&space.name),
            tags: &space_tags(space),
            quiet: folded && !matches!(edge, Edge::Rolls(..)),
            edge,
        });
        if folded {
            return;
        }
        self.orchestrators(space, orchestrators.iter().copied().filter(|e| shows(e)));
        for (project, placed) in space.projects.iter().zip(placed) {
            let shown: Vec<Vec<&Entry>> = (placed.iter())
                .map(|sessions| sessions.iter().copied().filter(|e| shows(e)).collect())
                .collect();
            let rows = Rows {
                space,
                project,
                placed,
                shown: &shown,
                whole: extent == Extent::Whole,
            };
            if space.projects.len() == 1 {
                self.body(&rows, 0);
            } else if rows.whole || !shown.iter().all(Vec::is_empty) {
                self.repository(&rows);
            }
        }
    }

    /// Its orchestrator first, as the session the person talks to (ADR 0136, step 3), then the
    /// earlier ones that are still there, renamed (step 5).
    fn orchestrators<'e>(&mut self, space: &SpaceRows, shown: impl Iterator<Item = &'e Entry>) {
        let current = |e: &&Entry| Some(e.key) == space.orchestrator;
        let (now, earlier): (Vec<&Entry>, Vec<&Entry>) = shown.partition(current);
        for entry in now {
            let names = [space.name.as_str(), &space.noted.slug, "orchestrator"];
            let own = says_more(&entry.name, &names, "").map(Tag::new);
            let tags = own.into_iter().collect();
            self.session(entry, under(0), Some("orchestrator"), tags);
        }
        for entry in earlier {
            self.session(entry, under(0), None, vec![Tag::telling("earlier")]);
        }
    }

    /// A repository's row in a space of several, then its worktrees unless it is folded: by
    /// itself, while no session runs in it.
    fn repository(&mut self, rows: &Rows<'_, '_>) {
        let (space, project) = (rows.space, rows.project);
        let all: Vec<&Entry> = rows.placed.iter().flatten().copied().collect();
        let fold = Fold::Repository(space.id.clone(), project.root.clone());
        // One with nothing to show is folded, so that no open fold has nothing under it.
        let nothing = all.is_empty() && !project.worktrees.iter().any(without_a_session);
        let folded = self.list.folds.folded_as(fold, all.is_empty()) || nothing;
        self.heading(Heading {
            line: Line::Repository(space.id.clone(), project.root.clone()),
            depth: 1,
            folded,
            name: &format!("{}/", clean(&project.name)),
            tags: &[],
            edge: if folded {
                self.roll(&all)
            } else {
                Edge::Nothing
            },
            quiet: all.is_empty(),
        });
        if !folded {
            self.body(rows, 1);
        }
    }

    /// A repository's worktrees under a heading at `depth`, the main checkout first and then
    /// the newest made; those with no session, no pull request and no other space they may be of in a
    /// folded row of their own.
    fn body(&mut self, rows: &Rows<'_, '_>, depth: usize) {
        let mut without: Vec<&Worktree> = Vec::new();
        let tree = &self.list.tree;
        let elsewhere = |worktree| tree.branch_space(&rows.space.id, worktree).is_some();
        for w in worktree_order(rows.project) {
            let worktree = &rows.project.worktrees[w];
            if !rows.placed[w].is_empty() {
                self.worktree(rows, w, depth);
            } else if !rows.whole || !without_a_session(worktree) {
                // Only one that asks shows; and the main checkout's is its repository's row.
            } else if worktree.pull.is_some() || elsewhere(worktree) {
                self.bare(rows.space, worktree, depth);
            } else {
                without.push(worktree);
            }
        }
        if without.is_empty() {
            return;
        }
        let group = Group::Quiet(rows.space.id.clone(), rows.project.root.clone());
        let folded = (self.list.folds).folded(&Fold::Group(group.clone()));
        let name = match without.len() {
            1 => "1 other worktree".to_owned(),
            n => format!("{n} other worktrees"),
        };
        self.heading(Heading {
            line: Line::Header(group),
            depth: depth + 1,
            folded,
            name: &name,
            tags: &[],
            edge: Edge::Nothing,
            quiet: true,
        });
        if !folded {
            for worktree in without {
                self.bare(rows.space, worktree, depth + 1);
            }
        }
    }
}

/// A repository of a space, as its section draws it.
pub(super) struct Rows<'r, 'e> {
    pub(super) space: &'r SpaceRows,
    pub(super) project: &'r Project,
    /// Its sessions by worktree, and those of them that show.
    pub(super) placed: &'r [Vec<&'e Entry>],
    pub(super) shown: &'r [Vec<&'e Entry>],
    /// All it holds shows, not its sessions that ask alone.
    whole: bool,
}

/// Whether `worktree` has a row when no session runs in it. A main checkout has one only for its
/// pull request: the repository's row, or its space's, stands for it.
fn without_a_session(worktree: &Worktree) -> bool {
    !worktree.primary || worktree.pull.is_some()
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
