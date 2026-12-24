//! Tests of git status buffers in the editor (ADR 0127).
//!
//! Must not depend on: the host's threads, files or processes.

use super::{GitHeading, GitLines, GitRequest, GitShown, GraphFilters};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::load::decode_all;
use crate::project::ProjectId;
use crate::secret::Verdict;
use crate::syntax::{Highlight, Highlights, OrgLooks};

const TEXT: &str = "Head:     main\n\nUnstaged changes (1)\nM  src/a.rs  +1 -0\n";

fn shown(line: usize, lines: Vec<(crate::window::WindowId, usize)>) -> GitShown {
    let mut highlights = Highlights::new(TEXT.len());
    highlights.replace(10..14, [(4, Some(Highlight::GitBranchLocal))]);
    GitShown {
        highlights,
        outline: vec![
            GitHeading { line: 2, depth: 0 },
            GitHeading { line: 3, depth: 1 },
        ],
        line,
        lines,
    }
}

fn text() -> crate::load::LoadSnapshot {
    decode_all(TEXT.as_bytes(), Default::default())
}

#[test]
fn a_status_goes_in_with_point_on_its_line() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.show(id);
    let given = editor.set_git_text(id, text(), shown(3, Vec::new()));
    assert!(given.is_none());
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.text().to_string(), TEXT);
    assert_eq!(buffer.mode(), Mode::GitStatus);
    assert_eq!(buffer.name(), "*git: oso*");
    assert_eq!(buffer.verdict(), Verdict::Ordinary);
    assert!(buffer.read_only().is_some());
    assert!(!buffer.wraps());
    let highlights = buffer.highlights().expect("highlights");
    assert_eq!(highlights.at(11), Some(Highlight::GitBranchLocal));
    let cursor = editor.window().selections.primary().cursor;
    assert_eq!(cursor, TEXT.find("M  ").unwrap());
    assert_eq!(editor.git_points(id), vec![(editor.window().id(), 3)]);
    assert_eq!(
        editor.git_outline(id),
        [
            GitHeading { line: 2, depth: 0 },
            GitHeading { line: 3, depth: 1 }
        ]
    );
    assert_eq!(editor.git_status_of(id), Some(ProjectId(0)));
    assert_eq!(editor.git_status_buffer(ProjectId(0)), Some(id));
    assert_eq!(editor.git_status_buffer(ProjectId(1)), None);
}

#[test]
fn a_window_keeps_the_line_the_host_found() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.show(id);
    let window = editor.window().id();
    editor.set_git_text(id, text(), shown(3, vec![(window, 2)]));
    let cursor = editor.window().selections.primary().cursor;
    assert_eq!(cursor, TEXT.find("Unstaged").unwrap());
    // A line past the end goes to the last line.
    editor.set_git_text(id, text(), shown(99, Vec::new()));
    let cursor = editor.window().selections.primary().cursor;
    assert_eq!(cursor, TEXT.len());
}

#[test]
fn highlights_that_do_not_cover_the_text_come_back() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    let mut wrong = shown(0, Vec::new());
    wrong.highlights = Highlights::new(3);
    let given = editor.set_git_text(id, text(), wrong);
    assert_eq!(given.map(|given| given.len()), Some(3));
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), TEXT);
}

#[test]
fn another_buffer_takes_no_status_text() {
    let mut editor = Editor::default();
    let other = editor.window().buffer();
    let given = editor.set_git_text(other, text(), shown(0, Vec::new()));
    assert!(given.is_some());
    assert!(editor.git_outline(other).is_empty());
    assert_eq!(editor.git_status_of(other), None);
}

#[test]
fn a_person_goes_to_a_status_and_kills_it() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.set_git_text(id, text(), shown(0, Vec::new()));
    assert!(editor.buffers_by_recency().contains(&id));
    assert_eq!(editor.buffer_named("*git: oso*"), Some(id));
    editor.show(id);
    editor.kill_by_person(id, false).unwrap();
    assert!(editor.buffer(id).is_none());
    assert_eq!(editor.git_status_of(id), None);
    assert!(editor.git_statuses().next().is_none());
    assert!(editor.git_outline(id).is_empty());
}

#[test]
fn a_graph_keeps_its_filters_and_its_modeline_says_its_note() {
    let mut editor = Editor::default();
    let graph = editor.add_git_graph(ProjectId(0), "*graph: oso*");
    let status = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.show(graph);
    assert_eq!(
        editor.git_graph_filters(graph),
        Some(&GraphFilters::default())
    );
    assert!(GraphFilters::default().is_empty());
    let filters = GraphFilters {
        author: Some("ann".into()),
        no_merges: true,
        ..GraphFilters::default()
    };
    assert!(!filters.is_empty());
    assert!(editor.set_git_graph_filters(graph, filters.clone()));
    assert_eq!(editor.git_graph_filters(graph), Some(&filters));
    // Another kind of buffer has none, and takes none.
    assert_eq!(editor.git_graph_filters(status), None);
    assert!(!editor.set_git_graph_filters(status, filters));
    // The modeline says the host's note, marks and filters, and no encoding (steps 4b, 4c).
    editor.set_mode_note(graph, "1 marked, 2 filters".into());
    let mut line = crate::editor::Status::default();
    editor.status_into(editor.window().id(), &mut line);
    let modeline = line.modeline();
    assert!(
        modeline.contains("Git Graph 1 marked, 2 filters"),
        "{modeline}"
    );
    assert!(!modeline.contains("UTF-8"), "{modeline}");
}

#[test]
fn a_person_lists_and_kills_a_pull_request_s_buffer_and_a_list() {
    let mut editor = Editor::default();
    let pr = editor.add_git_pr(ProjectId(0), "*pr: #12*");
    let other = editor.add_git_pr(ProjectId(0), "*pr: #12*");
    let list = editor.add_git_pr_list(ProjectId(1), "*pull requests: oso*");
    assert_eq!(editor.buffer_named("*pr: #12*<2>"), Some(other));
    assert_eq!(editor.buffer(pr).map(|b| b.mode()), Some(Mode::GitPr));
    assert_eq!(editor.buffer(list).map(|b| b.mode()), Some(Mode::GitPrList));
    assert_eq!(editor.git_pr_of(list), Some(ProjectId(1)));
    assert_eq!(editor.git_status_of(pr), None, "not a status");
    // Its text goes in as a status's, and the person can come back to it and kill it.
    editor.set_git_text(pr, text(), shown(0, Vec::new()));
    assert!(editor.buffers_by_recency().contains(&pr));
    editor.show(pr);
    editor.kill_by_person(pr, false).unwrap();
    assert!(editor.buffer(pr).is_none());
    assert_eq!(editor.git_pr_of(pr), None);
}

#[test]
fn an_issue_s_buffer_is_listed_killed_and_never_taken_for_a_pull_request_s() {
    let mut editor = Editor::default();
    let issue = editor.add_git_issue(ProjectId(0), "*issue: #45*");
    let list = editor.add_git_issue_list(ProjectId(0), "*issues: oso*");
    let pr = editor.add_git_pr(ProjectId(0), "*pr: #12*");
    assert_eq!(editor.buffer(issue).map(|b| b.mode()), Some(Mode::GitIssue));
    assert_eq!(
        editor.buffer(list).map(|b| b.mode()),
        Some(Mode::GitIssueList)
    );
    assert_eq!(editor.git_issue_of(issue), Some(ProjectId(0)));
    assert_eq!(editor.git_pr_of(issue), None);
    assert_eq!(editor.git_issue_of(pr), None);
    editor.set_git_text(issue, text(), shown(0, Vec::new()));
    assert!(editor.buffers_by_recency().contains(&issue));
    editor.show(issue);
    editor.kill_by_person(issue, false).unwrap();
    assert_eq!(editor.git_issue_of(issue), None);
}

#[test]
fn requests_go_to_the_host_in_order() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    let lines = vec![GitLines {
        first: 3,
        last: 3,
        region: false,
    }];
    editor.request_git(GitRequest::Refresh { buffer: id });
    editor.request_git(GitRequest::Stage {
        buffer: id,
        lines: lines.clone(),
    });
    assert_eq!(
        editor.take_git_requests(),
        [
            GitRequest::Refresh { buffer: id },
            GitRequest::Stage { buffer: id, lines }
        ]
    );
    assert!(editor.take_git_requests().is_empty());
}

#[test]
fn the_highlights_a_new_text_replaces_go_back_to_the_host() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    assert!(
        editor
            .set_git_text(id, text(), shown(0, Vec::new()))
            .is_none()
    );
    // The ones before come back, for the host to free off the UI thread.
    let given = editor.set_git_text(id, text(), shown(0, Vec::new()));
    assert_eq!(given.map(|given| given.len()), Some(TEXT.len()));
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(
        buffer.highlights().and_then(|h| h.at(11)),
        Some(Highlight::GitBranchLocal)
    );
}

#[test]
fn two_statuses_of_one_name_are_told_apart() {
    let mut editor = Editor::default();
    let first = editor.add_git_status(ProjectId(0), "*git: oso*");
    let second = editor.add_git_status(ProjectId(1), "*git: oso*");
    assert_eq!(editor.buffer(first).unwrap().name(), "*git: oso*");
    assert_eq!(editor.buffer(second).unwrap().name(), "*git: oso*<2>");
    assert_eq!(editor.buffer_named("*git: oso*<2>"), Some(second));
}

#[test]
fn a_log_grows_at_its_end_and_keeps_its_last_whole_lines() {
    let mut editor = Editor::default();
    let log = editor.add_internal_buffer("*git log: oso*", Mode::GitLog);
    editor.show(log);
    editor.append_git_log(log, "$ git one\n");
    editor.append_git_log(log, "out\n");
    let text = |editor: &Editor| editor.buffer(log).unwrap().text().to_string();
    assert_eq!(text(&editor), "$ git one\nout\n");
    // Point at the end stays at the end, as a process buffer's.
    let end = editor.buffer(log).unwrap().text().len();
    editor.current_mut().0.selections = crate::selection::SelectionSet::new(end);
    editor.append_git_log(log, "more\n");
    assert_eq!(
        editor.window().selections.primary().cursor,
        text(&editor).len()
    );
    // Past the limit the oldest lines go, whole.
    let line = format!("{}\n", "x".repeat(1023));
    let many = line.repeat(super::MAX_GIT_LOG / 1024);
    editor.append_git_log(log, &many);
    let kept = text(&editor);
    assert!(kept.len() <= super::MAX_GIT_LOG);
    assert!(kept.starts_with('x') && kept.ends_with('\n'));
    // A piece larger than the whole keeps its own last lines.
    editor.append_git_log(log, &format!("{many}last\n"));
    let kept = text(&editor);
    assert!(kept.len() <= super::MAX_GIT_LOG);
    assert!(kept.ends_with("last\n"));
    // Another buffer takes nothing.
    let other = editor.add_internal_buffer("*other*", Mode::Fundamental);
    editor.append_git_log(other, "x\n");
    assert_eq!(editor.buffer(other).unwrap().text().len(), 0);
}

#[test]
fn the_logs_git_runs_in_are_listed_while_they_are_there() {
    let mut editor = Editor::default();
    let first = editor.add_internal_buffer("*git log: a*", Mode::GitLog);
    let second = editor.add_internal_buffer("*git log: b*", Mode::GitLog);
    editor.set_git_running(first, true);
    editor.set_git_running(second, true);
    editor.set_git_running(first, true);
    assert_eq!(editor.git_runs().collect::<Vec<_>>(), [second, first]);
    editor.set_git_running(second, false);
    assert_eq!(editor.git_runs().collect::<Vec<_>>(), [first]);
    // A log is killed as a status is, and one gone is not listed.
    editor.kill_buffer(first);
    assert!(editor.buffer(first).is_none());
    assert_eq!(editor.git_runs().count(), 0);
}

#[test]
fn a_progress_line_never_covers_news() {
    let mut editor = Editor::default();
    editor.echo_unless_news("", "git commit… 1 s");
    editor.echo_unless_news("git commit… 1 s", "git commit… 2 s");
    assert_eq!(editor.echo_text(), "git commit… 2 s");
    editor.echo("Saved");
    editor.echo_unless_news("git commit… 2 s", "git commit… 3 s");
    assert_eq!(editor.echo_text(), "Saved");
}

/// An annotation's text (ADR 0209): two lines of one age, then one no commit has, each line's
/// own text in its age after columns in none.
fn annotated() -> (crate::load::LoadSnapshot, GitShown) {
    let lines = [
        ("a (1) ", "one", Highlight::GitAge3),
        ("b (2) ", "two", Highlight::GitAge3),
        ("  (3) ", "three", Highlight::GitUncommitted),
    ];
    let mut text = String::new();
    let mut runs = Vec::new();
    for (columns, own, face) in lines {
        text.push_str(columns);
        text.push_str(own);
        text.push('\n');
        runs.extend([(columns.len(), None), (own.len(), Some(face)), (1, None)]);
    }
    let mut highlights = Highlights::new(text.len());
    highlights.replace(0..text.len(), runs);
    let shown = GitShown {
        highlights,
        outline: Vec::new(),
        line: 1,
        lines: Vec::new(),
    };
    (decode_all(text.as_bytes(), Default::default()), shown)
}

#[test]
fn an_annotation_goes_in_and_fills_its_own_text_by_age() {
    let mut editor = Editor::default();
    let id = editor.add_git_blame(ProjectId(2), "*annotate: a.rs*");
    editor.show(id);
    let (text, shown) = annotated();
    assert!(editor.set_git_text(id, text, shown).is_none());
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.mode(), Mode::GitBlame);
    assert!(buffer.read_only().is_some());
    assert!(!buffer.wraps());
    assert_eq!(editor.git_blame_of(id), Some(ProjectId(2)));
    assert_eq!(editor.git_points(id), vec![(editor.window().id(), 1)]);
    // Listed and killed as a person's buffer, as Emacs's annotations are.
    assert_eq!(editor.buffer_named("*annotate: a.rs*"), Some(id));
    // Its modeline says the host's note, and no encoding.
    editor.set_mode_note(id, "stale: g reads it again".into());
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.window().id(), &mut status);
    let modeline = status.modeline();
    assert!(
        modeline.contains("Annotate stale: g reads it again"),
        "{modeline}"
    );
    assert!(!modeline.contains("UTF-8"), "{modeline}");
    let window = editor.window().id();
    let mut screen = crate::window::Screen::default();
    editor.screen_of(window, &mut screen);
    let mut cells = crate::editor::ReviewCells::default();
    editor.review_cells(window, &screen, &mut cells);
    let text = editor.tiled_regions().text;
    let rects = |age: usize| -> Vec<(usize, usize, usize, usize)> {
        cells.ages[age]
            .iter()
            .map(|rect| (rect.row, rect.column, rect.rows, rect.columns))
            .collect()
    };
    // Only each line's own text, past its columns and not past its end, as Emacs's light fill.
    let at = text.column + "a (1) ".len();
    assert_eq!(
        rects(3),
        [(text.row, at, 1, 3), (text.row + 1, at, 1, 3)],
        "{:?}",
        cells.ages[3]
    );
    assert_eq!(rects(18), [(text.row + 2, at, 1, 5)]);
    assert!(cells.added.is_empty() && cells.headers.is_empty());
    // A graph is no annotation, and takes none.
    let graph = editor.add_git_graph(ProjectId(2), "*graph: p*");
    editor.show(graph);
    assert_eq!(editor.git_blame_of(graph), None);
    editor.screen_of(window, &mut screen);
    editor.review_cells(window, &screen, &mut cells);
    assert!(cells.ages.iter().all(Vec::is_empty));
}

#[test]
fn a_paint_replaces_a_status_s_highlights_and_keeps_its_text_and_point() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.show(id);
    let window = editor.window().id();
    editor.set_git_text(id, text(), shown(3, vec![(window, 2)]));
    let cursor = editor.window().selections.primary().cursor;
    let mut painted = Highlights::new(TEXT.len());
    painted.replace(0..4, [(4, Some(Highlight::Keyword))]);
    let old = editor.set_git_highlights(id, painted);
    assert_eq!(
        old.and_then(|old| old.at(11)),
        Some(Highlight::GitBranchLocal)
    );
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.text().to_string(), TEXT);
    let highlights = buffer.highlights().expect("highlights");
    assert_eq!(highlights.at(1), Some(Highlight::Keyword));
    assert_eq!(highlights.at(11), None);
    assert_eq!(editor.window().selections.primary().cursor, cursor);
    assert_eq!(editor.git_outline(id).len(), 2);
    // Ones that do not cover the text, or for another buffer, come back and change nothing.
    let short = editor.set_git_highlights(id, Highlights::new(3));
    assert_eq!(short.map(|short| short.len()), Some(3));
    let other = editor.add_git_graph(ProjectId(0), "*graph: oso*");
    let refused = editor.set_git_highlights(other, Highlights::new(TEXT.len()));
    assert!(refused.is_some());
    let highlights = editor.buffer(id).unwrap().highlights().expect("highlights");
    assert_eq!(highlights.at(1), Some(Highlight::Keyword));
}

/// The looks of a changed word in bold.
const BOLD: OrgLooks = OrgLooks {
    strong: true,
    emphasis: false,
    underline: false,
    strike: false,
};

/// A status with an open file's hunk: its header, a context line, a removed and an added line,
/// each after the sign in syntax faces, and a refined word on the added line.
fn hunk_status() -> (crate::load::LoadSnapshot, GitShown) {
    let lines: [&[(&str, Option<Highlight>)]; 6] = [
        &[("M  a.rs", None)],
        &[("@@ -1,2 +1,2 @@", Some(Highlight::DiffHunkHeader))],
        &[
            (" ", None),
            ("fn", Some(Highlight::Keyword)),
            (" a() {}", None),
        ],
        &[
            ("-", Some(Highlight::DiffRemoved)),
            ("let", Some(Highlight::Keyword)),
            (" b = 1;", None),
        ],
        &[
            ("+", Some(Highlight::DiffAdded)),
            ("let", Some(Highlight::Keyword)),
            (" b = ", None),
            ("2", Some(Highlight::DiffRefineAdded)),
            ("3", Some(Highlight::DiffRefineAddedIn(BOLD))),
            (";", None),
        ],
        &[("  ", None)],
    ];
    let mut text = String::new();
    let mut runs = Vec::new();
    for parts in lines {
        for (part, face) in parts {
            text.push_str(part);
            runs.push((part.len(), *face));
        }
        text.push('\n');
        runs.push((1, None));
    }
    let mut highlights = Highlights::new(text.len());
    highlights.replace(0..text.len(), runs);
    let shown = GitShown {
        highlights,
        outline: Vec::new(),
        line: 0,
        lines: Vec::new(),
    };
    (decode_all(text.as_bytes(), Default::default()), shown)
}

#[test]
fn a_status_s_hunk_takes_a_review_s_bands_by_its_lines_first_face() {
    let mut editor = Editor::default();
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.show(id);
    let (text, shown) = hunk_status();
    assert!(editor.set_git_text(id, text, shown).is_none());
    let window = editor.window().id();
    let mut screen = crate::window::Screen::default();
    editor.screen_of(window, &mut screen);
    let mut cells = crate::editor::ReviewCells::default();
    editor.review_cells(window, &screen, &mut cells);
    let area = editor.tiled_regions().text;
    let rows = |list: &[crate::frame::CellRect]| -> Vec<(usize, usize, usize, usize)> {
        list.iter()
            .map(|rect| (rect.row, rect.column, rect.rows, rect.columns))
            .collect()
    };
    let band = |line: usize| (area.row + line, area.column, 1, area.columns);
    // The header, the removed line and the added line, each its row across the window; the
    // file's row, a context line and the last are no hunk's change.
    assert_eq!(rows(&cells.headers), [band(1)]);
    assert_eq!(rows(&cells.removed), [band(3)]);
    assert_eq!(rows(&cells.added), [band(4)]);
    // The refined word, whose looks change inside it, on one band of its own over the added one.
    let at = area.column + "+let b = ".len();
    assert_eq!(rows(&cells.refine_added), [(area.row + 4, at, 1, 2)]);
    assert!(cells.refine_removed.is_empty() && cells.changed.is_empty());
}
