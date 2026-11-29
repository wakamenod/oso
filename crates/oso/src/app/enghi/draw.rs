//! The task list's text (ADR 0191, E3; ADR 0193): what `*enghi*` shows in its float, written
//! out from the lists and the view.
//!
//! Must not depend on: the editor, processes or the thread; lists and a view in, text and its
//! looks out.
//!
//! - It is as enghi.el's task list in a posframe: the last action's result, a tab line with
//!   each list's count, at most 15 rows with what is above and below them, a rule, and the keys.
//! - Its height is fixed, whichever list shows: lines that are not there are left blank, and
//!   the key table takes the room of the larger of the tasks' and the projects'. A float with
//!   fewer rows than it takes shows fewer task rows.
//! - Only the rows shown are written, so a list of 1000 costs what one of 15 does.
//! - A row's title is cut to the float's columns, by the cells oso draws it in; every text from
//!   enghi was written out (`api`) before it came here.

use std::borrow::Cow;
use std::ops::Range;

use oso_core::date::Date;
use oso_core::display_map::text_clusters;

use super::api::Task;
use super::list::{Lists, TABS, View};

/// The float's text area, in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub columns: usize,
    pub rows: usize,
}

/// How a piece of the text looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The chosen row.
    Current,
    /// Text that stays back: the other tabs, the side column, the counts of rows not shown.
    Quiet,
    /// The tab of the list shown.
    Strong,
    /// A heading over the keys.
    Heading,
    /// A key, as a keycap.
    Key,
    /// A project with no next action.
    Alert,
    /// The mark of a task being worked on.
    Working,
}

/// The list written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub text: String,
    /// Each look and the bytes of `text` it covers, in order.
    pub looks: Vec<(Range<usize>, Look)>,
    /// Where the cursor goes: the start of the chosen row's line.
    pub cursor: usize,
}

/// The most task rows shown at a time, as enghi.el's `enghi-task-list-height`.
const HEIGHT: usize = 15;
/// The cells a title takes at most, and the side column, as enghi.el's widths.
const TITLE: usize = 48;
const SIDE: usize = 20;
/// The cells of a row besides its title and side: its marks and the gap between.
const MARKS: usize = 4;
const GAP: usize = 2;
/// What a line that says something of the rows starts with.
const LEAD: &str = "   ";
/// The mark of a task being worked on, as enghi.el's.
const WORKING: &str = "▶";

/// The lines besides the rows and the key table: the result, the tabs, the lines above and below
/// the rows, the rule, the blank line over the last row of keys and that row.
const FIXED: usize = 7;

/// A key and what it does, as the key table shows it.
type Key = (&'static str, &'static str);

/// The tasks' keys in columns, each under its heading, as enghi.el's `enghi--triage-columns`
/// with only the keys there are: `s` comes with the calendar (E5).
const TASK_KEYS: &[(&str, &[Key])] = &[
    (
        "Move to",
        &[
            ("n", "Next"),
            ("p", "Project"),
            ("l", "Later"),
            ("w", "Waiting"),
            ("m", "Someday"),
        ],
    ),
    ("Finish", &[("d", "Done"), ("S", "Skip"), ("x", "Drop")]),
    ("Task", &[(".", "Start"), ("t", "Rename"), ("f", "File")]),
    ("View", &[("RET", "Details"), ("o", "Open URL")]),
];

/// The projects' keys, as `enghi--triage-project-columns`: `m` comes with the calendar (E5).
const PROJECT_KEYS: &[(&str, &[Key])] = &[
    ("Project", &[("a", "Add next"), ("t", "Rename")]),
    ("Status", &[("d", "Done"), ("x", "Drop")]),
    ("View", &[("RET", "Details"), ("o", "Open URL")]),
];

/// The keys of every list, under the table.
const NAVIGATION: &[Key] = &[
    ("j/k", "Move"),
    ("Tab", "List"),
    ("g", "Refresh"),
    ("q", "Quit"),
];

/// One piece of a line, and how it looks.
type Piece = (String, Option<Look>);

/// `lists` as `view` shows them in a float of `size`, a task's age as of `now`, seconds since
/// 1970 in UTC.
pub fn draw(lists: &Lists, view: &View, size: Size, now: i64) -> Drawn {
    let columns = size.columns.max(1);
    let title = columns.saturating_sub(MARKS + GAP + SIDE).clamp(1, TITLE);
    let width = (MARKS + title + GAP + SIDE).min(columns);
    let task_keys = key_table(TASK_KEYS);
    let project_keys = key_table(PROJECT_KEYS);
    let table_rows = task_keys.len().max(project_keys.len());
    let height = size
        .rows
        .saturating_sub(FIXED + table_rows)
        .clamp(1, HEIGHT);
    let mut out = Out::new(columns);
    out.line(vec![(view.last.clone().unwrap_or_default(), None)]);
    out.line(tabs(lists, view));
    let count = lists.len(view.tab);
    let index = view.index(lists);
    let start = index
        .saturating_sub((height - 1) / 2)
        .min(count.saturating_sub(height));
    let end = count.min(start + height);
    let more = |arrow: &str, n: usize| match n {
        0 => vec![],
        n => vec![(format!("{LEAD}{arrow} {n} more"), Some(Look::Quiet))],
    };
    out.line(more("↑", start));
    if count == 0 {
        out.cursor = Some(out.text.len() + 1);
        out.line(vec![(format!("{LEAD}(empty)"), Some(Look::Quiet))]);
    }
    for at in start..end {
        let chosen = at == index;
        if chosen {
            // Past the line break the line starts with.
            out.cursor = Some(out.text.len() + 1);
        }
        out.line(row(lists, view.tab, at, chosen, title, now));
    }
    for _ in (end - start).max(1)..height {
        out.line(vec![]);
    }
    out.line(more("↓", count - end));
    out.line(vec![("─".repeat(width), Some(Look::Quiet))]);
    let table = if lists.tasks.get(view.tab).is_some() {
        task_keys
    } else {
        project_keys
    };
    let blank = table_rows - table.len();
    for line in table {
        out.line(line);
    }
    for _ in 0..blank {
        out.line(vec![]);
    }
    out.line(vec![]);
    out.line(navigation());
    let Out {
        text,
        looks,
        cursor,
        ..
    } = out;
    Drawn {
        cursor: cursor.unwrap_or(0).min(text.len()),
        text,
        looks,
    }
}

/// The tab line: each list and its count, the one shown strong.
fn tabs(lists: &Lists, view: &View) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (at, tab) in TABS.iter().enumerate() {
        if at > 0 {
            pieces.push((" · ".to_owned(), Some(Look::Quiet)));
        }
        let look = if at == view.tab {
            Look::Strong
        } else {
            Look::Quiet
        };
        pieces.push((format!("{} {}", tab.label(), lists.len(at)), Some(look)));
    }
    pieces
}

/// The row `at` of the list `tab`, its title in `title` cells: its marks, its title and its
/// side column, lit whole if it is `chosen`.
fn row(lists: &Lists, tab: usize, at: usize, chosen: bool, title: usize, now: i64) -> Vec<Piece> {
    let (name, working, side, alert) = match lists.tasks.get(tab) {
        Some(tasks) => {
            let task = &tasks[at];
            (
                task.title.as_str(),
                task.working,
                task_side(task, now),
                false,
            )
        }
        None => {
            let project = &lists.projects[at];
            let stalled = lists.stalled.contains(&project.id);
            let side = if stalled {
                Cow::Borrowed("no next")
            } else {
                Cow::Borrowed(project.area.as_str())
            };
            (project.title.as_str(), false, side, stalled)
        }
    };
    let mark = if chosen { "›" } else { " " };
    let work = if working { WORKING } else { " " };
    let name = padded(name, title);
    let side = padded(&side, SIDE);
    if chosen {
        let whole = format!("{mark} {work} {name}{}{side}", " ".repeat(GAP));
        return vec![(whole, Some(Look::Current))];
    }
    let side_look = if alert { Look::Alert } else { Look::Quiet };
    vec![
        (format!("{mark} "), None),
        (work.to_owned(), working.then_some(Look::Working)),
        (format!(" {name}{}", " ".repeat(GAP)), None),
        (side, Some(side_look)),
    ]
}

/// What the side column says of `task`, as enghi.el's: how long ago an Inbox task was captured,
/// who a waiting one waits for, a scheduled one's date, else its project or its area.
fn task_side(task: &Task, now: i64) -> Cow<'_, str> {
    let own = match task.state.as_str() {
        "inbox" => age(&task.created_at, now).map(Cow::Owned),
        "waiting" => Some(Cow::Borrowed(task.waiting_for.as_str())),
        "scheduled" => Some(Cow::Borrowed(task.scheduled_on.as_str())),
        _ => None,
    };
    [
        own,
        Some(Cow::Borrowed(task.project_title.as_str())),
        Some(Cow::Borrowed(task.area.as_str())),
    ]
    .into_iter()
    .flatten()
    .find(|side| !side.is_empty())
    .unwrap_or_default()
}

/// How long ago `created`, UTC `YYYY-MM-DD HH:MM:SS`, was as of `now`: `today` within a day,
/// else in whole days. None for a time that is not one.
fn age(created: &str, now: i64) -> Option<String> {
    let (date, clock) = created.split_once(' ')?;
    let number = |text: &str, len: usize| {
        (text.len() == len && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<i64>().ok())
            .flatten()
    };
    let mut date = date.split('-');
    let (year, month, day) = (
        number(date.next()?, 4)?,
        number(date.next()?, 2).filter(|m| (1..=12).contains(m))?,
        number(date.next()?, 2).filter(|d| (1..=31).contains(d))?,
    );
    let mut clock = clock.split(':');
    let (hour, minute, second) = (
        number(clock.next()?, 2).filter(|h| *h < 24)?,
        number(clock.next()?, 2).filter(|m| *m < 60)?,
        number(clock.next()?, 2).filter(|s| *s <= 60)?,
    );
    if date.next().is_some() || clock.next().is_some() {
        return None;
    }
    let date = Date::new(year, u8::try_from(month).ok()?, u8::try_from(day).ok()?)?;
    let days = date.days();
    let then = days * 86_400 + hour * 3600 + minute * 60 + second;
    match (now - then).div_euclid(86_400) {
        days if days < 1 => Some("today".to_owned()),
        days => Some(format!("{days} d. ago")),
    }
}

/// The key table of `columns`: their headings, then their keys, as lines.
fn key_table(columns: &[(&str, &[Key])]) -> Vec<Vec<Piece>> {
    let cap = |key: &str| format!(" {key} ");
    // Each column's cells: its heading, then each key's cap padded to the widest, and its label.
    let cells: Vec<Vec<Vec<Piece>>> = columns
        .iter()
        .map(|(heading, keys)| {
            let widest = keys.iter().map(|(key, _)| cells(&cap(key))).max();
            let mut column = vec![vec![((*heading).to_owned(), Some(Look::Heading))]];
            for (key, label) in *keys {
                let pad = widest.unwrap_or(0) - cells(&cap(key));
                column.push(vec![
                    (cap(key), Some(Look::Key)),
                    (format!("{} {label}", " ".repeat(pad)), None),
                ]);
            }
            column
        })
        .collect();
    let widths: Vec<usize> = (cells.iter())
        .map(|column| {
            (column.iter())
                .map(|cell| cell.iter().map(|(text, _)| self::cells(text)).sum())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let rows = cells.iter().map(Vec::len).max().unwrap_or(0);
    (0..rows)
        .map(|at| {
            let mut line: Vec<Piece> = vec![(" ".to_owned(), None)];
            for (column, width) in cells.iter().zip(&widths) {
                let cell = column.get(at).cloned().unwrap_or_default();
                let used: usize = cell.iter().map(|(text, _)| self::cells(text)).sum();
                line.extend(cell);
                line.push((" ".repeat(width + 4 - used), None));
            }
            trimmed(line)
        })
        .collect()
}

/// The keys of every list, as one row.
fn navigation() -> Vec<Piece> {
    let mut line: Vec<Piece> = vec![(" ".to_owned(), None)];
    for (at, (key, label)) in NAVIGATION.iter().enumerate() {
        if at > 0 {
            line.push(("   ".to_owned(), None));
        }
        line.push((format!(" {key} "), Some(Look::Key)));
        line.push((" ".to_owned(), None));
        line.push(((*label).to_owned(), Some(Look::Quiet)));
    }
    line
}

/// `line` without the blanks it ends in.
fn trimmed(mut line: Vec<Piece>) -> Vec<Piece> {
    while let Some((text, None)) = line.last_mut() {
        let kept = text.trim_end().len();
        if kept > 0 {
            text.truncate(kept);
            break;
        }
        line.pop();
    }
    line
}

/// `text` in exactly `width` cells: cut with `…` if it is wider, padded with blanks if not.
///
/// One pass, which stops at the first cluster past `width`: a long title costs what its first
/// cells do.
fn padded(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    // Where the text would be cut for the `…`, and the cells before it.
    let mut cut = None;
    for cluster in text_clusters(text, 0) {
        if cut.is_none() && used + cluster.cells + 1 > width {
            cut = Some((out.len(), used));
        }
        if used + cluster.cells > width {
            let (at, kept) = cut.unwrap_or((out.len(), used));
            out.truncate(at);
            used = kept;
            if width > 0 {
                out.push('…');
                used += 1;
            }
            break;
        }
        out.push_str(cluster.text);
        used += cluster.cells;
    }
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(used)));
    out
}

/// The cells `text` takes as oso draws it.
fn cells(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

/// The text being written, a line at a time, each cut to the float's columns.
struct Out {
    text: String,
    looks: Vec<(Range<usize>, Look)>,
    /// Where the cursor goes, once its line is written.
    cursor: Option<usize>,
    columns: usize,
    lines: usize,
}

impl Out {
    fn new(columns: usize) -> Self {
        Self {
            text: String::new(),
            looks: Vec::new(),
            cursor: None,
            columns,
            lines: 0,
        }
    }

    /// Writes `pieces` as the next line, cut with `…` where they run past the columns.
    fn line(&mut self, pieces: Vec<Piece>) {
        if self.lines > 0 {
            self.text.push('\n');
        }
        self.lines += 1;
        let total: usize = pieces.iter().map(|(text, _)| cells(text)).sum();
        // Past the columns, the line keeps a cell for the `…`.
        let room = if total <= self.columns {
            total
        } else {
            self.columns - 1
        };
        let mut used = 0;
        for (text, look) in pieces {
            let start = self.text.len();
            let mut cut = false;
            for cluster in text_clusters(&text, 0) {
                if used + cluster.cells > room {
                    cut = true;
                    break;
                }
                self.text.push_str(cluster.text);
                used += cluster.cells;
            }
            if cut {
                self.text.push('…');
            }
            if let Some(look) = look
                && self.text.len() > start
            {
                self.looks.push((start..self.text.len(), look));
            }
            if cut {
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "draw_tests.rs"]
mod tests;
