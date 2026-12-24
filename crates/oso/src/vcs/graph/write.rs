//! Writing a graph's text (ADR 0127, step 4): each commit's row of lane cells, short id, ref
//! labels, subject, author and date, their highlights, and the table of which commit each line
//! is.
//!
//! Must not depend on: `app`, `dispatch`, `commands`, git or the file system; [`Text::push`] and
//! [`Text::laid`] are pure functions of what was read.
//!
//! - The rows are written once, as they are read: each page adds its own to what is kept, so
//!   that a page costs its rows and the copy of the text, not the layout of all those before.
//! - Each lane's cells take the face of its index, `GitLane0` to `GitLane7` in turn (Q2).
//! - A label is drawn in its kind's face: `HEAD` quiet, a local branch's and a remote's
//!   as the status draws them, a tag's in its own; past [`MAX_LABELS`] a row says how many more.
//! - A subject's last `(#123)` is quiet, as in the status (ADR 0354).
//! - Names, subjects and authors are escaped on one line, so that no commit can draw a row of
//!   its own or reorder what is around it.
//! - A filtered graph's heading names each filter after its title, its value in `GitMatch`, as
//!   is what the message's and the author's patterns match in a row; with no commit, a line
//!   says none matches (step 4c).

use std::ops::Range;
use std::sync::Arc;

use oso_core::load::{Builder, LoadSnapshot};
use oso_core::syntax::{Highlight, Highlights};

use super::filter::Matcher;
use super::lanes::Cell;
use super::{Commit, Kind, Label, MAX_COMMITS};
use crate::dired::rows::{decoded_len, push_name};
use crate::vcs::layout::lines::number_at;

/// The faces of the lanes, in turn.
const LANES: [Highlight; 8] = [
    Highlight::GitLane0,
    Highlight::GitLane1,
    Highlight::GitLane2,
    Highlight::GitLane3,
    Highlight::GitLane4,
    Highlight::GitLane5,
    Highlight::GitLane6,
    Highlight::GitLane7,
];

/// The most labels a row shows.
pub(crate) const MAX_LABELS: usize = 32;

/// The note a graph cut at [`MAX_COMMITS`] ends with (Q4).
pub(crate) const MORE_NOTE: &str = "more: a narrower scope (l o) shows them";

/// The line a filtered graph with no commit shows (step 4c).
pub(crate) const NONE_MATCHES: &str =
    "No commit matches the filters: f changes them, f x clears them";

/// A commit as a line of the graph's table keeps it, for what keys ask of it (step 4b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineCommit {
    pub(crate) id: String,
    pub(crate) short: String,
    /// Its refs, at most [`MAX_LABELS`].
    pub(crate) labels: Vec<Label>,
    /// Whether it has more than one parent.
    pub(crate) merge: bool,
}

impl LineCommit {
    /// The branches on its line `c` may check out, each with whether it is a remote's: local
    /// and remote labels whose names the push's filter takes, not tags or `HEAD`.
    pub(crate) fn branches(&self) -> Vec<(String, bool)> {
        (self.labels.iter())
            .filter(|label| matches!(label.kind, Kind::Local | Kind::Remote))
            .filter(|label| crate::vcs::remote::check_branch(&label.name).is_ok())
            .map(|label| (label.name.clone(), label.kind == Kind::Remote))
            .collect()
    }
}

/// What a graph's text shows, kept with it so that a line can be told back into its commit.
#[derive(Debug, Default)]
pub(crate) struct Built {
    /// Each line's commit; `None` for a line of no commit.
    pub(crate) lines: Vec<Option<LineCommit>>,
    /// Whether a page can still be read: git has more, and the graph is short of its most.
    pub(crate) more: bool,
}

impl Built {
    /// The full id of the commit on `line`, if it is one's.
    #[cfg(test)]
    pub(crate) fn commit_at(&self, line: usize) -> Option<&str> {
        self.line(line).map(|line| line.id.as_str())
    }

    /// The commit on `line`, if it is one's.
    pub(crate) fn line(&self, line: usize) -> Option<&LineCommit> {
        self.lines.get(line)?.as_ref()
    }

    /// The line of the commit `id`, if the graph shows it.
    pub(crate) fn line_of(&self, id: &str) -> Option<usize> {
        (self.lines.iter()).position(|line| line.as_ref().is_some_and(|line| line.id == id))
    }

    /// The commits `marks` names that the graph shows, each its id and short id, oldest first:
    /// a graph's lower lines first, which `--topo-order` puts after what came of them.
    pub(crate) fn oldest_first(&self, marks: &[String]) -> Vec<(String, String)> {
        let mut shown: Vec<(usize, String, String)> = (marks.iter())
            .filter_map(|id| {
                let at = self.line_of(id)?;
                Some((at, id.clone(), self.line(at)?.short.clone()))
            })
            .collect();
        shown.sort_by_key(|(at, _, _)| std::cmp::Reverse(*at));
        shown
            .into_iter()
            .map(|(_, id, short)| (id, short))
            .collect()
    }

    /// The range between the two commits `marks` names, `OLDER..NEWER` as `review-range` reads
    /// it; `None` unless there are two the graph shows.
    pub(crate) fn range(&self, marks: &[String]) -> Option<String> {
        let ordered = self.oldest_first(marks);
        match (marks.len(), ordered.as_slice()) {
            (2, [(older, _), (newer, _)]) => Some(format!("{older}..{newer}")),
            _ => None,
        }
    }
}

/// A graph's text, highlights and table.
pub(crate) struct Laid {
    pub(crate) text: LoadSnapshot,
    pub(crate) highlights: Highlights,
    pub(crate) built: Arc<Built>,
}

/// The rows written so far: their bytes, their runs of faces, and each one's commit.
#[derive(Default)]
pub(crate) struct Text {
    bytes: Vec<u8>,
    len: usize,
    runs: Vec<(usize, Option<Highlight>)>,
    lines: Vec<LineCommit>,
}

impl Text {
    /// How many rows are written.
    pub(crate) fn rows(&self) -> usize {
        self.lines.len()
    }

    /// Writes the row of `commit`, with its lane `cells` and its `date`, and what `matcher`
    /// matches in its subject and author marked.
    pub(crate) fn push(&mut self, cells: &[Cell], commit: &Commit, date: &str, matcher: &Matcher) {
        let mut bytes = [0; 4];
        for cell in cells {
            let face = (cell.ch != ' ').then(|| LANES[cell.lane % LANES.len()]);
            self.part(cell.ch.encode_utf8(&mut bytes).as_bytes(), face);
        }
        self.part(commit.short.as_bytes(), Some(Highlight::GitHash));
        for label in commit.labels.iter().take(MAX_LABELS) {
            let face = match label.kind {
                Kind::Head => Highlight::GitDetail,
                Kind::Local => Highlight::GitBranchLocal,
                Kind::Remote => Highlight::GitBranchRemote,
                Kind::Tag => Highlight::GitTag,
            };
            let mut name = b" ".to_vec();
            push_name(&mut name, label.name.as_bytes());
            self.part(&name, Some(face));
        }
        if commit.labels.len() > MAX_LABELS {
            let more = format!(" +{}", commit.labels.len() - MAX_LABELS);
            self.part(more.as_bytes(), Some(Highlight::GitDetail));
        }
        self.part(b" ", None);
        let mut subject = Vec::new();
        push_name(&mut subject, &commit.subject);
        let (marks, number) = (matcher.in_subject(&subject), number_at(&subject));
        self.marked(&subject[..number], None, &within(&marks, 0..number));
        let quiet = number..subject.len();
        self.marked(
            &subject[quiet.clone()],
            Some(Highlight::GitDetail),
            &within(&marks, quiet),
        );
        self.part(b"  ", Some(Highlight::GitDetail));
        let mut author = Vec::new();
        push_name(&mut author, &commit.author);
        let marks = matcher.in_author(&author);
        self.marked(&author, Some(Highlight::GitDetail), &marks);
        self.part(b" ", Some(Highlight::GitDetail));
        self.part(date.as_bytes(), Some(Highlight::GitDetail));
        self.part(b"\n", None);
        self.lines.push(LineCommit {
            id: commit.id.clone(),
            short: commit.short.clone(),
            labels: commit.labels.iter().take(MAX_LABELS).cloned().collect(),
            merge: commit.parents.len() > 1,
        });
    }

    /// The whole text under the heading `title`, with the filters' `badges` after it, each a
    /// label and a value, empty for a switch; `more` if git has more commits, which a note says
    /// when [`MAX_COMMITS`] were read.
    pub(crate) fn laid(&self, title: &str, badges: &[(&str, String)], more: bool) -> Laid {
        let mut head = Text::default();
        head.part(title.as_bytes(), Some(Highlight::GitSectionHeading));
        for (at, (label, value)) in badges.iter().enumerate() {
            let gap: &[u8] = if at == 0 { b"  " } else { " · ".as_bytes() };
            head.part(gap, Some(Highlight::GitDetail));
            if value.is_empty() {
                head.part(label.as_bytes(), Some(Highlight::GitMatch));
                continue;
            }
            head.part(label.as_bytes(), Some(Highlight::GitDetail));
            head.part(b" ", Some(Highlight::GitDetail));
            let mut shown = Vec::new();
            push_name(&mut shown, value.as_bytes());
            head.part(&shown, Some(Highlight::GitMatch));
        }
        head.part(b"\n", None);
        let full = self.rows() >= MAX_COMMITS;
        let mut tail = Text::default();
        if more && full {
            tail.part(MORE_NOTE.as_bytes(), Some(Highlight::GitDetail));
            tail.part(b"\n", None);
        }
        let none = !badges.is_empty() && self.rows() == 0 && !more;
        if none {
            tail.part(NONE_MATCHES.as_bytes(), Some(Highlight::GitDetail));
            tail.part(b"\n", None);
        }
        let mut builder = Builder::new(None, Default::default());
        for piece in [&head.bytes, &self.bytes, &tail.bytes] {
            builder.push(piece);
        }
        builder.finish();
        let text = builder.snapshot();
        let len = head.len + self.len + tail.len;
        let mut highlights = Highlights::new(text.text().len());
        debug_assert_eq!(text.text().len(), len);
        let runs = (head.runs.iter().chain(&self.runs).chain(&tail.runs)).copied();
        highlights.replace(0..len, runs.collect::<Vec<_>>());
        let mut lines = Vec::with_capacity(self.rows() + 2);
        lines.push(None);
        lines.extend(self.lines.iter().cloned().map(Some));
        if (more && full) || none {
            lines.push(None);
        }
        Laid {
            text,
            highlights,
            built: Arc::new(Built {
                lines,
                more: more && !full,
            }),
        }
    }

    /// Adds `bytes` in `face`, but its `marks`, ranges in order that do not overlap, in
    /// `GitMatch`.
    fn marked(&mut self, bytes: &[u8], face: Option<Highlight>, marks: &[Range<usize>]) {
        let mut at = 0;
        for mark in marks {
            let (Some(before), Some(matched)) =
                (bytes.get(at..mark.start), bytes.get(mark.clone()))
            else {
                break;
            };
            self.part(before, face);
            self.part(matched, Some(Highlight::GitMatch));
            at = mark.end;
        }
        self.part(bytes.get(at..).unwrap_or_default(), face);
    }

    /// Adds `bytes`, a part of one line but a line break of its own, in `face`.
    fn part(&mut self, bytes: &[u8], face: Option<Highlight>) {
        let len = decoded_len(bytes);
        self.bytes.extend_from_slice(bytes);
        self.len += len;
        match self.runs.last_mut() {
            Some((run, last)) if *last == face => *run += len,
            _ if len > 0 => self.runs.push((len, face)),
            _ => {}
        }
    }
}

/// What of `marks` lies in `range`, counted from its start.
fn within(marks: &[Range<usize>], range: Range<usize>) -> Vec<Range<usize>> {
    (marks.iter())
        .map(|mark| mark.start.max(range.start)..mark.end.min(range.end))
        .filter(|mark| !mark.is_empty())
        .map(|mark| mark.start - range.start..mark.end - range.start)
        .collect()
}

#[cfg(test)]
mod tests;
