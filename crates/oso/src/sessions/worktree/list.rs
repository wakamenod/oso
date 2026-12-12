//! The text of `*Worktrees*` (ADR 0121, `worktree-list`): for each linked worktree of a
//! repository, its path, branch, uncommitted and untracked counts, whether its branch is
//! merged and how that was found, whether a branch not merged would merge cleanly (ADR 0287),
//! what it holds on this machine only (ADR 0275, section 3),
//! the sessions in it with their states, the oso buffers in it
//! with unsaved changes, its space, and whether `worktree-remove` would take it or why not.
//!
//! Must not depend on: `app`, `dispatch` or threads; this is a plain function over
//! what the jobs found and what the UI thread holds.
//!
//! Paths, branch names and session names are untrusted text: each is shown with its control
//! characters escaped and its length capped.

use std::path::{Path, PathBuf};

use super::checks::{self, Held, Looked};
use super::merged::Merged;
use crate::git::printable;

/// The longest a field of a row is shown.
const MAX_FIELD: usize = 120;

/// The heading's line for a repository with no remote (ADR 0275, section 3).
const NO_REMOTE: &str = "No remote: every commit here is on this machine only.\n";

/// One worktree as the list shows it.
#[derive(Clone, Debug)]
pub struct Row {
    pub looked: Looked,
    pub held: Held,
    /// The hosted sessions in it, each as `name (state)`, of any project.
    pub sessions: Vec<String>,
    /// The name of its space, when it has one.
    pub space: Option<String>,
    /// Its branch's open pull request, as its line shows it (ADR 0127, step 5b-2).
    pub pull: Option<String>,
}

/// The list's text, and the line each row starts on, with its worktree's path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub rows: Vec<(usize, PathBuf)>,
}

/// The text for `rows` of the repository at `main`, `pending` more still being looked at.
#[cfg(test)]
pub fn render(main: &Path, rows: &[Row], pending: usize) -> Shown {
    let texts: Vec<RowText> = rows.iter().map(|row| row_lines(main, row)).collect();
    assemble(main, &texts, pending)
}

/// One row, formatted.
#[derive(Clone, Debug)]
pub struct RowText {
    /// Its worktree's path.
    pub path: PathBuf,
    pub lines: Vec<String>,
    /// Its repository has no remote, which the heading says once.
    pub no_remote: bool,
}

/// The text for rows already formatted, each by [`row_lines`], of the repository at `main`,
/// `pending` more still being looked at.
pub fn assemble(main: &Path, rows: &[RowText], pending: usize) -> Shown {
    let mut text = format!(
        "Worktrees of {}    g: list again   D: remove the one at point\n",
        printable(&main.display().to_string(), MAX_FIELD)
    );
    let mut line = 2;
    if rows.iter().any(|row| row.no_remote) {
        text.push_str(NO_REMOTE);
        line += 1;
    }
    text.push('\n');
    let mut starts = Vec::with_capacity(rows.len());
    if rows.is_empty() && pending == 0 {
        text.push_str("No linked worktrees.\n");
    }
    for row in rows {
        starts.push((line, row.path.clone()));
        for row_line in &row.lines {
            text.push_str(row_line);
            text.push('\n');
            line += 1;
        }
        text.push('\n');
        line += 1;
    }
    if pending > 0 {
        text.push_str(&format!("{pending} more being looked at…\n"));
    }
    Shown { text, rows: starts }
}

/// The lines of one row: a heading, then its facts indented.
pub fn row_lines(main: &Path, row: &Row) -> RowText {
    let looked = &row.looked;
    let listed = &looked.listed;
    let path = listed
        .path
        .strip_prefix(main)
        .unwrap_or(&listed.path)
        .display()
        .to_string();
    let branch = match (&listed.branch, listed.detached) {
        (Some(branch), _) => printable(branch, MAX_FIELD),
        (None, true) => "(detached)".to_owned(),
        (None, false) => "(no branch)".to_owned(),
    };
    let verdict = match checks::removable(looked, &row.held) {
        Ok(checks::Removal::Merged) => "removable".to_owned(),
        // Only the person's `y` removes it (ADR 0220).
        Ok(checks::Removal::Unmerged(unmerged)) => {
            format!("removable after a question: its branch {}", unmerged.words)
        }
        Err(checks::Check::Removing) => "removing…".to_owned(),
        Err(check) => format!("kept: {}", check.why()),
    };
    let mut lines = vec![format!("{}  {branch}", printable(&path, MAX_FIELD))];
    let changes = looked.status.map_or_else(
        || "changes: not known".to_owned(),
        |status| match (status.changed, status.untracked) {
            (0, 0) => "clean".to_owned(),
            (changed, untracked) => format!("{changed} changed, {untracked} untracked"),
        },
    );
    let merged = looked
        .merged
        .as_ref()
        .map_or_else(|| "merge: not known".to_owned(), |m| m.how());
    lines.push(format!("  {changes}; {}", printable(&merged, MAX_FIELD)));
    // Only a branch still not merged is forecast (ADR 0287).
    if let (Some(forecast), Some(Merged::No(_))) = (&looked.forecast, &looked.merged) {
        lines.push(format!("  {}", printable(&forecast.line(), MAX_FIELD * 2)));
    }
    let left = (looked.leftovers.as_ref()).and_then(|left| left.words(&looked.ignored));
    if let Some(left) = left {
        lines.push(format!("  on this machine only: {left}"));
    }
    if let Some(pull) = &row.pull {
        lines.push(format!("  {}", printable(pull, MAX_FIELD)));
    }
    if !row.sessions.is_empty() {
        let names: Vec<String> = row.sessions.iter().map(|s| printable(s, 60)).collect();
        lines.push(format!("  sessions: {}", names.join(", ")));
    }
    if !looked.external.is_empty() {
        lines.push(format!(
            "  sessions oso did not start: {}",
            looked.external.join(", ")
        ));
    }
    if row.held.unsaved > 0 {
        lines.push(format!("  unsaved buffers: {}", row.held.unsaved));
    }
    if let Some(space) = &row.space {
        lines.push(format!("  space: {}", printable(space, MAX_FIELD)));
    }
    lines.push(format!("  {}", printable(&verdict, MAX_FIELD * 2)));
    RowText {
        path: listed.path.clone(),
        lines,
        no_remote: looked.leftovers.as_ref().is_some_and(|left| left.no_remote),
    }
}

/// The row whose lines hold `line`, by its worktree's path.
pub fn row_at(shown: &Shown, line: usize) -> Option<&Path> {
    shown
        .rows
        .iter()
        .take_while(|(start, _)| *start <= line)
        .last()
        .map(|(_, path)| path.as_path())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Row, render, row_at};
    use crate::git::ListedWorktree;
    use crate::sessions::worktree::checks::{Held, Looked};
    use crate::sessions::worktree::leftovers::Leftovers;
    use crate::sessions::worktree::merged::Merged;
    use crate::sessions::worktree::porcelain::Status;

    fn row(name: &str, status: Status, merged: Merged) -> Row {
        Row {
            looked: Looked {
                listed: ListedWorktree {
                    path: PathBuf::from(format!("/r/.claude/worktrees/{name}")),
                    head: Some("a".repeat(40)),
                    branch: Some(name.to_owned()),
                    bare: false,
                    detached: false,
                    locked: false,
                    prunable: false,
                },
                linked: Ok(()),
                status: Some(status),
                merged: Some(merged),
                tip: None,
                ahead: None,
                ignored: Vec::new(),
                leftovers: None,
                external: Vec::new(),
                registry_untold: None,
                busy: Vec::new(),
                shell: Vec::new(),
                gh_pending: None,
                removing: false,
                forecast: None,
                looked_at: std::time::Instant::now(),
            },
            held: Held::default(),
            sessions: Vec::new(),
            space: None,
            pull: None,
        }
    }

    #[test]
    fn rows_say_what_removal_would_do() {
        let clean = Status {
            changed: 0,
            untracked: 0,
        };
        let dirty = Status {
            changed: 2,
            untracked: 1,
        };
        let rows = [
            row("a", clean, Merged::Ancestor("origin/main".into())),
            row("b", dirty, Merged::No("not merged".into())),
        ];
        let shown = render(Path::new("/r"), &rows, 0);
        assert!(
            shown.text.contains(
                ".claude/worktrees/a  a\n  clean; merged (in origin/main)\n  removable\n"
            )
        );
        assert!(shown.text.contains("2 changed, 1 untracked; not merged"));
        assert!(
            shown
                .text
                .contains("kept: 2 changed and 1 untracked files are not committed")
        );
        assert_eq!(row_at(&shown, 2), Some(Path::new("/r/.claude/worktrees/a")));
        assert_eq!(row_at(&shown, 4), Some(Path::new("/r/.claude/worktrees/a")));
        let second = shown.rows[1].0;
        assert_eq!(
            row_at(&shown, second),
            Some(Path::new("/r/.claude/worktrees/b"))
        );
        assert_eq!(row_at(&shown, 0), None);
    }

    #[test]
    fn a_row_names_its_space_and_the_busy_sessions_the_job_saw() {
        let clean = Status::default();
        let mut with = row("a", clean, Merged::Ancestor("origin/main".into()));
        with.space = Some("r/a".into());
        with.looked.busy = vec!["a".into()];
        let shown = render(Path::new("/r"), &[with], 0);
        assert!(shown.text.contains("\n  space: r/a\n"), "{}", shown.text);
        assert!(shown.text.contains("kept: session a in it is busy"));
        let without = row("b", clean, Merged::Ancestor("origin/main".into()));
        let shown = render(Path::new("/r"), &[without], 0);
        assert!(!shown.text.contains("space:"));
    }

    #[test]
    fn untrusted_names_are_escaped() {
        let mut odd = row("x", Status::default(), Merged::No("not merged".into()));
        odd.looked.listed.branch = Some("evil\u{1b}[2Jname".into());
        let shown = render(Path::new("/r"), &[odd], 1);
        assert!(!shown.text.contains('\u{1b}'));
        assert!(shown.text.contains("1 more being looked at"));
    }

    #[test]
    fn a_row_shows_its_branch_s_pull_request_escaped() {
        let mut with = row("a", Status::default(), Merged::No("not merged".into()));
        with.pull = Some("PR #7 open\u{1b}[2J ✓ 1".into());
        let shown = render(Path::new("/r"), &[with], 0);
        assert!(
            shown.text.contains("; not merged\n  PR #7 open"),
            "{}",
            shown.text
        );
        assert!(!shown.text.contains('\u{1b}'));
        let without = row("b", Status::default(), Merged::No("not merged".into()));
        assert!(!render(Path::new("/r"), &[without], 0).text.contains("PR #"));
    }

    #[test]
    fn a_row_says_what_is_on_this_machine_only_and_the_heading_a_missing_remote() {
        let mut left = row("a", Status::default(), Merged::No("not merged".into()));
        left.looked.leftovers = Some(Leftovers {
            unpushed: Some(2),
            upstream: Some(false),
            stashes: 1,
            no_remote: false,
        });
        left.looked.ignored = vec![PathBuf::from(".env")];
        let shown = render(Path::new("/r"), &[left.clone()], 0);
        assert!(
            shown.text.contains(
                "; not merged\n  on this machine only: 2 commits on no remote (no upstream); \
                 1 stash; ignored: .env\n"
            ),
            "{}",
            shown.text
        );
        assert!(!shown.text.contains("No remote"));
        assert_eq!(shown.rows[0].0, 2);
        // Nothing left: no line.
        let nothing = row("b", Status::default(), Merged::No("not merged".into()));
        assert!(
            !render(Path::new("/r"), &[nothing], 0)
                .text
                .contains("on this machine")
        );
        // No remote: said once, above the rows, which start a line later.
        let local = Leftovers {
            no_remote: true,
            ..Leftovers::default()
        };
        let mut first = left.clone();
        first.looked.leftovers = Some(local.clone());
        let mut second = row("c", Status::default(), Merged::No("not merged".into()));
        second.looked.leftovers = Some(local);
        let shown = render(Path::new("/r"), &[first, second], 0);
        assert_eq!(shown.text.matches("No remote: every commit").count(), 1);
        assert!(shown.text.starts_with("Worktrees of /r"), "{}", shown.text);
        assert_eq!(shown.rows[0].0, 3);
        assert_eq!(row_at(&shown, 3), Some(Path::new("/r/.claude/worktrees/a")));
        assert!(
            shown.text.contains("\n\n.claude/worktrees/a  a\n"),
            "{}",
            shown.text
        );
    }

    #[test]
    fn a_branch_not_merged_shows_its_forecast_and_a_merged_one_none() {
        use crate::sessions::worktree::forecast::{Conflicts, Forecast};
        let forecast = Forecast {
            into: Some("origin/main".into()),
            result: Ok(Conflicts {
                count: 2,
                files: vec!["a.rs".into(), "b\u{1b}[2J.rs".into()],
            }),
        };
        let mut open = row("a", Status::default(), Merged::No("not merged".into()));
        open.looked.forecast = Some(forecast.clone());
        let shown = render(Path::new("/r"), &[open], 0);
        assert!(
            shown.text.contains(
                "; not merged\n  merges into \"origin/main\": conflicts in 2 files: a.rs, b"
            ),
            "{}",
            shown.text
        );
        assert!(!shown.text.contains('\u{1b}'));
        // gh found it merged after the forecast was asked for: no line.
        let mut merged = row(
            "b",
            Status::default(),
            Merged::Ancestor("origin/main".into()),
        );
        merged.looked.forecast = Some(forecast);
        assert!(
            !render(Path::new("/r"), &[merged], 0)
                .text
                .contains("merges into")
        );
    }

    #[test]
    fn an_empty_list_says_so() {
        assert!(
            render(Path::new("/r"), &[], 0)
                .text
                .contains("No linked worktrees.")
        );
    }

    #[test]
    fn a_worktree_being_removed_says_so_before_any_other_check() {
        let dirty = Status {
            changed: 3,
            untracked: 0,
        };
        let mut removing = row("a", dirty, Merged::No("not merged".into()));
        removing.looked.removing = true;
        removing.looked.linked = Err("its directory is gone".into());
        let shown = render(Path::new("/r"), &[removing], 0);
        assert!(shown.text.contains("\n  removing…\n"), "{}", shown.text);
        assert!(!shown.text.contains("kept:"), "{}", shown.text);
    }
}
