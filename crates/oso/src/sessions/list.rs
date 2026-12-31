//! `*Spaces*` (ADR 0121, Q6, step 3): sessions by space, or grouped by state, in the taxonomy's
//! order; pinned first in a group; nested under the session that started them; archived last,
//! folded. Rendered to the window's width, with a map from each line to what it shows. A session
//! takes one line at any width (ADR 0131): its mark, its name cut in the middle, what else it says
//! where there is room, its age at the right edge; and a second only where it waits for the
//! person or did not resume (ADR 0140, "A calm pane, as amended").
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, so
//! that the board ADR 0126 plans is a second renderer of the same model.
//!
//! Names, spaces, branches and recaps are untrusted text: each is cut to the room it has, and
//! counted in cells as oso draws it, so that no line runs past the width.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::syntax::Highlight;

use super::spaces::SpaceId;
use super::state::State;
use super::worker::SessionKey;

/// The frames of a working session's spinning mark, in turn (ADR 0131, Q12): each one cell
/// wide, in the place of `▶`.
pub const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// The marks a row of the list begins with, after its indent: `n` and `p` move between them.
pub use crate::commands::agent_sessions::ROW_MARKS as MARKS;

/// The first cell of every row, where the bar at point goes while the pane is selected
/// (ADR 0140).
pub const LEAD: &str = " ";

/// A row of the list: a session oso hosts, or one it read from Claude Code's registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Hosted(SessionKey),
    /// Another program's session, by its process id: listed, never shown.
    External(u32),
}

/// What the list shows of one session. The app fills it from the hosted table and the worker.
#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    pub name: String,
    /// Its space's name, as rows and completions show it.
    pub space: String,
    /// Its space, which places it in the tree (ADR 0136).
    pub space_id: Option<SpaceId>,
    /// It is in no space, as the person chose (ADR 0194).
    pub no_space: bool,
    /// Its branch, in a trusted project only.
    pub branch: Option<String>,
    pub state: State,
    /// Since when it is in its state.
    pub since: Instant,
    pub recap: String,
    /// Its terminal's title, without a spinner: its label in the tree when its name is its
    /// worktree's (ADR 0140, Q2). Empty for another program's session.
    pub title: String,
    pub pinned: bool,
    pub archived: bool,
    /// It may be connected to claude.ai (ADR 0181).
    pub remote: bool,
    /// Why its last resume was refused (ADR 0165), under it while it is stopped.
    pub not_resumed: Option<String>,
    /// Its state may be old: scrolled back, its live screen unread (ADR 0121, Q6 as amended).
    pub stale_screen: bool,
    /// What it does now, in oso's words (`native::doing::word`), empty between two of them; `None`
    /// for a session that is not native (ADR 0306).
    pub doing: Option<String>,
    /// The session that started it.
    pub parent: Option<Key>,
    /// The number of a report it filed that neither its orchestrator nor the person has read (ADR 0352).
    pub report: Option<u64>,
    /// The directory it runs in, as the tree places it (ADR 0131): a hosted session's own, an
    /// external one's as the worker resolved it.
    pub dir: Option<PathBuf>,
    /// The repository root nearest above an external session's directory, for `Other
    /// projects`.
    pub repo: Option<PathBuf>,
}

impl Entry {
    /// What it says of itself: why it did not resume, while it is stopped, else its recap.
    pub fn said(&self) -> &str {
        match (&self.not_resumed, self.state) {
            (Some(why), State::Stopped) => why,
            _ => &self.recap,
        }
    }
}

/// How the list groups sessions; `s` switches (ADR 0131).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// Projects, their worktrees, and the sessions in each.
    #[default]
    Tree,
    State,
}

/// The list, rendered: its text and, for each line, what it shows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub lines: Vec<Line>,
    /// What each range of the text is drawn as, by its bytes, in order (ADR 0131).
    pub highlights: Vec<(Range<usize>, Highlight)>,
    /// The lines whose mark spins.
    pub spinning: Vec<usize>,
    /// The lines with room below them, which parts two groups (ADR 0354, step 6).
    pub rooms: Vec<usize>,
    /// The lines that blink: a waiting session's, and a roll-up of one (ADR 0140, as amended).
    pub blinking: Vec<usize>,
    /// The lines drawn on a band (ADR 0140).
    pub bands: SpaceBands,
    /// The rows that are a worktree's and its only session's at once, in order: the line, the
    /// space and the worktree, for the keys that act on a worktree.
    pub merged: Vec<(usize, SpaceId, PathBuf)>,
}

/// What of the list is drawn on a fill (ADR 0140), by line from 0, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpaceBands {
    /// The rows of the session the tree's window shows: its row and the line under it.
    pub shown: Vec<usize>,
    /// On the lit beat of the blink, the cells of each blinking line drawn inverse: its line
    /// and its columns, by line in order (ADR 0140, as amended).
    pub lit: Vec<(usize, Range<usize>)>,
    /// The bytes of the text where a mark the list placed starts, in order: drawn as images
    /// (ADR 0231). A mark's character in a name or a reason is not one.
    pub marks: Vec<usize>,
}

/// The pane's clock as a render reads it: the spinner's frame, whether the blink's beat is
/// lit, the session in front of the person, whose row does not blink, and the session shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Beat {
    /// The spinner's frame, while working marks spin.
    pub(super) spin: Option<usize>,
    /// Whether the beat is lit, while waiting rows blink.
    pub(super) lit: Option<bool>,
    /// The session shown in the selected window of a focused oso window.
    pub(super) watched: Option<Key>,
    /// The session the tree's window shows, whose row has its own band (ADR 0140).
    pub(super) shown: Option<Key>,
}

impl Beat {
    /// The beat `entry`'s row blinks on, lit or not: a session of oso's that needs input, not
    /// archived and not the one in front of the person (ADR 0140, as amended). `None`: it
    /// stands still.
    pub(super) fn blinks(self, entry: &Entry) -> Option<bool> {
        let lit = self.lit?;
        let waits = matches!(entry.key, Key::Hosted(_))
            && matches!(entry.state, State::NeedsInput(_))
            && !entry.archived
            && self.watched != Some(entry.key);
        waits.then_some(lit)
    }
}

/// The list's own state: its grouping and what the person folded.
#[derive(Debug, Default)]
pub struct List {
    grouping: Grouping,
    /// What shows and what is folded, by itself or by hand.
    folds: Folds,
    /// The spinner's frame and the blink's beat.
    beat: Beat,
    /// What the tree shows besides sessions.
    tree: tree::Tree,
}

impl List {
    /// The list grouped by state, as `s` shows it.
    #[cfg(test)]
    pub fn by_state() -> Self {
        Self {
            grouping: Grouping::State,
            ..Self::default()
        }
    }

    /// What the pane's modeline says of it (ADR 0140): its name and grouping, then how to
    /// enter it, by the keys `enter` that select it, as bound (ADR 0143; ADR 0140, as amended
    /// on 2026-12-21), or, while it is
    /// `selected`, how to leave it, fold and find its keys.
    pub fn modeline_note(&self, selected: bool, enter: &str) -> String {
        match (self.grouping, selected) {
            (Grouping::Tree, false) => format!("Spaces · {enter} to enter"),
            (Grouping::Tree, true) => "Spaces · q back · TAB fold · ? keys".to_owned(),
            (Grouping::State, false) => format!("Spaces by state · {enter} to enter"),
            (Grouping::State, true) => "Spaces by state · q back · ? keys".to_owned(),
        }
    }

    /// The projects and worktrees it shows, as last set.
    pub fn tree(&self) -> &tree::Tree {
        &self.tree
    }

    /// Working marks spin, showing frame `frame` of [`SPINNER`], or stand still with `None`.
    pub fn set_spin(&mut self, frame: Option<usize>) {
        self.beat.spin = frame.map(|frame| frame % SPINNER.len());
    }

    /// Waiting rows blink, lit or not as `lit` says, but `watched`'s, or stand still with
    /// `None` (ADR 0140, as amended).
    pub fn set_blink(&mut self, lit: Option<bool>, watched: Option<Key>) {
        self.beat.lit = lit;
        self.beat.watched = watched;
    }

    /// `s`: the tree, or by state.
    pub fn regroup(&mut self) {
        self.grouping = match self.grouping {
            Grouping::Tree => Grouping::State,
            Grouping::State => Grouping::Tree,
        };
    }

    /// Whether the pane has the person's keys: nothing in it opens or folds by itself then.
    /// Called before each drawing.
    pub fn hold(&mut self, held: bool) {
        self.folds.hold(held);
    }

    /// `TAB` on `line`: folds or opens its group, space, repository or worktree, or the
    /// session's nested sessions. A closed space's row folds nothing.
    pub fn fold(&mut self, line: &Line) {
        let fold = match line {
            Line::Header(group) => Fold::Group(group.clone()),
            Line::Session(key) => Fold::Nested(*key),
            Line::Space(id) => return self.folds.turn_space(&Part::Space(id.clone())),
            Line::NoSpace => return self.folds.turn_space(&Part::NoSpace),
            Line::Folder(path) => Fold::Folder(path.clone()),
            Line::Repository(id, root) => Fold::Repository(id.clone(), root.clone()),
            Line::Worktree(id, path) => Fold::Worktree(id.clone(), path.clone()),
            Line::ClosedSpace(_) | Line::Blank => return,
        };
        self.folds.turn(fold);
    }

    /// `S-TAB` (ADR 0140, "A calm pane, as amended"): every space folded, then everything in
    /// them open, then as the list has it by itself, in turn. False, and nothing folds, while
    /// the list is by state.
    pub fn cycle_folds(&mut self) -> bool {
        let tree = self.grouping == Grouping::Tree;
        if tree {
            self.folds.turn_all();
        }
        tree
    }

    /// The list of `entries` for a window `width` cells wide, ages as of `now`: the tree, or
    /// grouped by state.
    pub fn render(&self, entries: &[Entry], width: usize, now: Instant) -> Rendered {
        if self.grouping == Grouping::Tree {
            return self.render_tree(entries, width, now);
        }
        let mut page = Page::new(self, width, now);
        for (group, members) in self.groups(entries) {
            let folded = self.folds.folded(&Fold::Group(group.clone()));
            let count: usize = members.iter().map(|(_, nested)| 1 + nested.len()).sum();
            page.heading(Heading {
                line: Line::Header(group.clone()),
                depth: 0,
                folded,
                name: group_name(&group),
                tags: &[],
                edge: Edge::Says(count.to_string()),
                quiet: folded,
            });
            if !folded {
                for (top, nested) in &members {
                    page.family(top, nested, page::under(0), |entry| (None, placed(entry)));
                }
            }
        }
        page.out
    }

    /// The groups in their order, each with its top-level sessions in order, and under each
    /// the sessions nested under it, in order.
    fn groups<'e>(&self, entries: &'e [Entry]) -> Vec<(Group, Vec<Family<'e>>)> {
        let group_of = |entry: &Entry| match entry.archived {
            true => Group::Archived,
            false => Group::State(rank(entry.state)),
        };
        let by_key: HashMap<Key, &Entry> = entries.iter().map(|entry| (entry.key, entry)).collect();
        // A session nests under its oldest ancestor in the list and in its group, so that a
        // chain of starts reads as one family. One whose chain of parents runs in a circle,
        // which only made-up parents do, stays at the top level.
        let top = |entry: &'e Entry| -> &'e Entry {
            let mut at = entry;
            let mut seen = HashSet::from([entry.key]);
            let group = group_of(entry);
            while let Some(parent) = at.parent.and_then(|key| by_key.get(&key)) {
                if !seen.insert(parent.key) {
                    return entry;
                }
                if group_of(parent) != group {
                    break;
                }
                at = parent;
            }
            at
        };
        // Each entry's top, worked out once.
        let tops: HashMap<Key, Key> = entries
            .iter()
            .map(|entry| (entry.key, top(entry).key))
            .collect();
        let mut groups: Vec<(Group, Vec<&Entry>)> = Vec::new();
        let mut group_at: HashMap<Group, usize> = HashMap::new();
        for entry in entries {
            let group = group_of(entry);
            match group_at.get(&group) {
                Some(&at) => groups[at].1.push(entry),
                None => {
                    group_at.insert(group.clone(), groups.len());
                    groups.push((group, vec![entry]));
                }
            }
        }
        groups.sort_by_key(|(group, _)| group_order(group));
        groups
            .into_iter()
            .map(|(group, mut members)| {
                members.sort_by(|a, b| order(a).cmp(&order(b)));
                let mut families: Vec<Family<'_>> = Vec::new();
                let mut family_of: HashMap<Key, usize> = HashMap::new();
                for &entry in &members {
                    if tops.get(&entry.key) == Some(&entry.key) {
                        family_of.insert(entry.key, families.len());
                        families.push((entry, Vec::new()));
                    }
                }
                for &entry in &members {
                    let Some(&top) = tops.get(&entry.key) else {
                        continue;
                    };
                    if top != entry.key
                        && let Some(&at) = family_of.get(&top)
                    {
                        families[at].1.push(entry);
                    }
                }
                (group, families)
            })
            .collect()
    }
}

/// A top-level session, and the sessions nested under it.
type Family<'e> = (&'e Entry, Vec<&'e Entry>);

/// A session's order in its group: pinned first, then the most urgent, then the one in its
/// state longest, then by name.
fn order(entry: &Entry) -> (bool, u8, Instant, &str) {
    (!entry.pinned, rank(entry.state), entry.since, &entry.name)
}

/// The order of groups by state: the taxonomy's, archived last.
fn group_order(group: &Group) -> u8 {
    match group {
        Group::State(rank) => *rank,
        _ => u8::MAX,
    }
}

/// A state's rank in the taxonomy, most urgent first (ADR 0121).
pub fn rank(state: State) -> u8 {
    match state {
        State::NeedsInput(_) => 0,
        State::Failed | State::TurnFailed => 1,
        State::Working => 2,
        State::ReadyForReview => 3,
        State::Done => 4,
        State::Idle => 5,
        State::Stopped => 6,
    }
}

fn group_name(group: &Group) -> &str {
    match group {
        Group::State(0) => "Needs input",
        Group::State(1) => "Failed",
        Group::State(2) => "Working",
        Group::State(3) => "Ready for review",
        Group::State(4) => "Done",
        Group::State(5) => "Idle",
        Group::State(_) => "Stopped",
        Group::Other => "Other projects",
        Group::Quiet(..) => "",
        Group::Archived => "Archived",
        Group::ArchivedSpaces => "Archived spaces",
    }
}

/// An age as the list shows it: `now` under a minute, then `5m`, `3h`, `2d` (ADR 0131), so
/// that a row's text changes at most once a minute.
pub fn age(since: Instant, now: Instant) -> String {
    let ago = now.saturating_duration_since(since);
    if ago < Duration::from_secs(60) {
        return "now".to_owned();
    }
    age_of(ago)
}

/// A time gone by as the list shows it, as [`age`].
pub fn age_of(ago: Duration) -> String {
    let seconds = ago.as_secs();
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

mod cells;
mod folds;
mod lines;
mod marks;
mod page;
mod push;
mod tree;

use cells::cells;
pub use cells::{cut, unmarked};
use folds::{Extent, Fold, Folds, Part};
pub use lines::{Group, Line, point_line, same_line};
pub use marks::{NEW_MARK, mark, mark_face};
pub use page::need;
use page::{Edge, Heading, Page, placed};
pub use tree::{ClosedSpace, NO_SPACE, Project, SpaceInput, SpaceRows, Tree, Worktree, space_rows};

#[cfg(test)]
mod folds_tests;
#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod sprite_tests;
#[cfg(test)]
mod tests;
