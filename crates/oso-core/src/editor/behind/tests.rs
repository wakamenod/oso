//! Tests of `C-x b`'s stand-in behind its float (ADR 0232).
//!
//! Must not depend on: the host's window, threads or I/O.

use std::path::PathBuf;

use super::super::edit_tests::plain_edit;
use super::super::test_buffers::secret_buffer;
use super::*;
use crate::buffer::PageLine;
use crate::complete::Candidate;
use crate::editor::CompletionStyle;
use crate::editor::SCRATCH;
use crate::frame::{FrameSize, WindowLine};
use crate::selection::SelectionSet;
use crate::window::Scroll;

/// Sixty numbered lines.
fn lines() -> String {
    (1..=60).map(|line| format!("line {line}\n")).collect()
}

/// An editor in a frame of 20 rows by 80 columns, with `a` and `b` of sixty lines each, on
/// `*scratch*`.
fn editor() -> (Editor, BufferId, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    let a = editor.add_buffer(Buffer::from_text("a", &lines()));
    let b = editor.add_buffer(Buffer::from_text("b", &lines()));
    (editor, a, b)
}

/// Opens `C-x b` listing `names`, as the dispatcher does, and ends the command as the host
/// does.
fn switch(editor: &mut Editor, names: &[&str]) {
    let rows: Vec<Candidate> = names
        .iter()
        .map(|name| Candidate::new(*name, "", ""))
        .collect();
    let style = CompletionStyle {
        given_order: true,
        takes_input: true,
        behind: true,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as("Switch to buffer:", "buffer", rows.into(), style)
        .unwrap();
    editor.follow_cursor();
}

/// Moves `C-x b`'s selection by `by` rows and ends the command.
fn step(editor: &mut Editor, by: isize) {
    editor.move_completion(by).unwrap();
    editor.follow_cursor();
}

/// What the tiled window draws: its buffer, primary cursor and top.
fn drawn(editor: &Editor) -> (BufferId, usize, usize) {
    let id = editor.tiled().0.id();
    let (window, buffer, _) = editor.drawn_window(id).unwrap();
    let cursor = window.selections.primary().cursor;
    let _ = buffer;
    (window.buffer(), cursor, window.scroll().start)
}

/// All a visit could change: the window's buffer, cursors, view, places and way back, the
/// order of the buffers and the recent files.
fn visible(editor: &Editor) -> String {
    let window = editor.tiled().0;
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        window.buffer(),
        window.selections,
        window.scroll(),
        window.places().collect::<Vec<_>>(),
        window.way_back(),
        editor.buffers_by_recency(),
        editor.recent_files(),
    )
}

#[test]
fn the_window_draws_the_selected_buffer_and_stays_on_its_own() {
    let (mut editor, a, b) = editor();
    let scratch = editor.window().buffer();
    switch(&mut editor, &["b", "a"]);
    let id = editor.tiled().0.id();
    assert_eq!(editor.preview_behind(), Some((id, b)));
    assert_eq!(drawn(&editor).0, b);
    assert_eq!(
        editor.tiled().0.buffer(),
        scratch,
        "the window itself stays"
    );
    step(&mut editor, 1);
    assert_eq!(editor.preview_behind(), Some((id, a)));
    assert_eq!(drawn(&editor).0, a);
    // Nothing behind once it closes.
    editor.quit();
    editor.follow_cursor();
    assert_eq!(editor.preview_behind(), None);
    assert_eq!(drawn(&editor).0, scratch);
}

#[test]
fn it_draws_the_window_where_ret_puts_it() {
    let (mut editor, a, b) = editor();
    editor.show(a);
    editor.restore_positions(
        SelectionSet::new(400),
        Scroll {
            start: 300,
            left: 0,
        },
    );
    let scratch = editor.buffer_named(SCRATCH).unwrap();
    editor.show(scratch);
    switch(&mut editor, &["a", "b"]);
    let at_a = drawn(&editor);
    assert_eq!(at_a.0, a);
    assert_eq!((at_a.1, at_a.2), (400, 300), "where the window left it");
    step(&mut editor, 1);
    let at_b = drawn(&editor);
    assert_eq!(
        (at_b.0, at_b.1, at_b.2),
        (b, 0, 0),
        "a buffer it never showed, at its start"
    );
    editor.quit();
    editor.show(a);
    editor.follow_cursor();
    let window = editor.window();
    assert_eq!(
        (
            window.buffer(),
            window.selections.primary().cursor,
            window.scroll().start
        ),
        at_a,
        "RET lands where the preview drew"
    );
}

#[test]
fn moving_and_cancelling_change_nothing_a_visit_would() {
    let (mut editor, a, _) = editor();
    editor.show(a);
    editor.restore_positions(
        SelectionSet::new(200),
        Scroll {
            start: 100,
            left: 0,
        },
    );
    editor.note_persons_command();
    let before = visible(&editor);
    switch(&mut editor, &["b", "*scratch*", "a"]);
    for by in [1, 1, -1, -1, 1] {
        step(&mut editor, by);
        assert_eq!(
            visible(&editor),
            before,
            "moving through the list visits nothing"
        );
    }
    editor.quit();
    editor.follow_cursor();
    assert_eq!(
        visible(&editor),
        before,
        "C-g puts nothing back, as nothing moved"
    );
}

#[test]
fn a_buffer_that_may_hold_secrets_never_shows_and_the_last_safe_one_stays() {
    let (mut editor, a, _) = editor();
    let secret = editor.add_buffer(secret_buffer());
    let unjudged = editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/notes.txt")));
    let unjudged_name = editor.buffer(unjudged).unwrap().name().to_owned();
    // The first row may hold secrets: the window shows its own.
    switch(&mut editor, &[".env", "a", &unjudged_name]);
    assert_eq!(editor.preview_behind(), None);
    step(&mut editor, 1);
    let id = editor.tiled().0.id();
    assert_eq!(editor.preview_behind(), Some((id, a)));
    // Onto one not judged yet, and back onto the secret one: `a` stays.
    step(&mut editor, 1);
    assert_eq!(editor.preview_behind(), Some((id, a)));
    step(&mut editor, -2);
    assert_eq!(editor.preview_behind(), Some((id, a)));
    assert_ne!(drawn(&editor).0, secret);
    assert!(!editor.shows_secret());
}

#[test]
fn a_buffer_found_to_hold_secrets_while_behind_stops_showing_at_once() {
    let (mut editor, _, _) = editor();
    let path = PathBuf::from("/tmp/notes.txt");
    let mut notes = Buffer::visiting(path.clone());
    notes.judge_secret(Some(std::slice::from_ref(&path)));
    let notes = editor.add_buffer(notes);
    let name = editor.buffer(notes).unwrap().name().to_owned();
    switch(&mut editor, &[&name]);
    assert_eq!(editor.preview_behind().map(|(_, id)| id), Some(notes));
    // Its file turns out to be reached through a link to one that may hold secrets.
    let link = PathBuf::from("/tmp/.env");
    editor
        .buffer_mut(notes)
        .unwrap()
        .judge_secret(Some(std::slice::from_ref(&link)));
    assert_eq!(
        editor.preview_behind(),
        None,
        "before any command ends, the next frame draws the window's own"
    );
    assert_ne!(drawn(&editor).0, notes);
}

#[test]
fn the_row_of_the_buffer_shown_draws_the_window_as_it_is() {
    let (mut editor, a, _) = editor();
    editor.show(a);
    switch(&mut editor, &["b", "a"]);
    assert!(editor.preview_behind().is_some());
    step(&mut editor, 1);
    assert_eq!(editor.preview_behind(), None);
    assert_eq!(drawn(&editor).0, a);
}

#[test]
fn the_list_takes_the_floats_width() {
    let (mut editor, _, _) = editor();
    switch(&mut editor, &["a", "b"]);
    let regions = editor.prompt_layout().unwrap().regions;
    assert_eq!(regions.preview.columns, 0);
    assert_eq!(regions.candidates.columns, regions.inner.columns);
}

#[test]
fn an_edit_of_the_buffer_behind_is_followed() {
    let (mut editor, a, _) = editor();
    switch(&mut editor, &["a"]);
    plain_edit(&mut editor, a, 0..0, "new first line\n");
    let id = editor.tiled().0.id();
    assert_eq!(editor.preview_behind(), Some((id, a)));
    let (window, buffer, _) = editor.drawn_window(id).unwrap();
    assert_eq!(window.buffer(), a);
    assert!(buffer.text().len() > lines().len());
}

#[test]
fn the_stand_in_takes_the_gutter_its_buffer_needs_in_the_windows_area() {
    let (mut editor, _, _) = editor();
    editor.set_visual_aids(crate::editor::VisualAids {
        line_numbers: true,
        ..crate::editor::VisualAids::default()
    });
    let long: String = (1..=2000).map(|line| format!("{line}\n")).collect();
    editor.add_buffer(Buffer::from_text("long", &long));
    switch(&mut editor, &["long"]);
    let id = editor.tiled().0.id();
    let own = *editor.regions(id).unwrap();
    let (_, _, regions) = editor.drawn_window(id).unwrap();
    assert_eq!(regions.area(), own.area());
    assert!(regions.gutter.columns > own.gutter.columns);
    assert_eq!(regions.header, own.header);
}

#[test]
fn a_stand_in_has_the_row_that_a_tables_names_take_in_the_window() {
    let (mut editor, a, _) = editor();
    let rows: String = (1..=60).map(|k| format!("tea,{k}\n")).collect();
    let mut table = Buffer::from_text("a.csv", &format!("name,n\n{rows}"));
    assert!(table.set_mode(crate::buffer::Mode::Csv));
    let table = editor.add_buffer(table);
    editor.show(table);
    let end = editor.current().1.text().len();
    editor.current_mut().0.selections = SelectionSet::new(end);
    editor.follow_cursor();
    editor.line_up_tables();
    let id = editor.tiled().0.id();
    assert_eq!(editor.regions(id).unwrap().names.rows, 1);
    switch(&mut editor, &["a"]);
    let own = *editor.regions(id).unwrap();
    let (window, _, regions) = editor.drawn_window(id).unwrap();
    assert_eq!(window.buffer(), a);
    assert_eq!((own.names.rows, regions.names.rows), (1, 0));
    assert_eq!(regions.text.rows, own.text.rows + 1);
    assert_eq!(window.size().rows, regions.text.rows);
}

#[test]
fn the_selected_buffer_shows_behind_as_the_prompt_opens() {
    // A reader opens its prompt after its command ended, with no command end after it.
    let (mut editor, a, _) = editor();
    let rows = [Candidate::new("a", "", "")];
    let style = CompletionStyle {
        given_order: true,
        takes_input: true,
        behind: true,
        ..CompletionStyle::default()
    };
    editor
        .open_completion_as("Switch to buffer:", "buffer", rows.into(), style)
        .unwrap();
    assert_eq!(editor.preview_behind().map(|(_, id)| id), Some(a));
}

/// The home directory of the recent files' tests, spelled for the OS.
fn home() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Users\me")
    } else {
        PathBuf::from("/home/me")
    }
}

/// An editor as [`editor`]'s that remembers `~/notes/todo.md` and `~/src/main.rs`, with `C-x b`
/// open on `a`, then those two files' rows, the first file's selected.
fn on_a_file_row() -> (Editor, BufferId) {
    let (mut editor, a, _) = editor();
    editor.set_home(Some(home()));
    editor.remember_recent_files([
        home().join("notes").join("todo.md"),
        home().join("src").join("main.rs"),
    ]);
    switch(&mut editor, &["a", "~/notes/todo.md", "~/src/main.rs"]);
    step(&mut editor, 1);
    (editor, a)
}

/// Gives the host's read of `request`: `lines` from the file's first line.
fn read(editor: &mut Editor, request: &crate::editor::FilePreviewRequest, lines: &str) {
    let at = (1, crate::editor::VisitColumn::Chars(0));
    let excerpt = crate::editor::Excerpt::new(lines.as_bytes(), 1, at, None);
    editor.preview_read(
        request.generation,
        crate::editor::FilePreviewRead::Text(excerpt),
    );
    editor.follow_cursor();
}

#[test]
fn c_m_n_on_a_recent_files_row_reads_its_start_and_draws_it_behind_opening_nothing() {
    let (mut editor, a) = on_a_file_row();
    // The row alone asks for nothing: the window keeps the last buffer, `a`.
    assert!(editor.take_preview_request().is_none());
    assert_eq!(editor.preview_behind().map(|(_, id)| id), Some(a));
    let before = visible(&editor);
    let buffers = editor.buffers_by_recency().len();
    editor.preview_selected_file().unwrap();
    let request = editor.take_preview_request().expect("the file is read");
    assert_eq!(request.root, home().join("notes"));
    assert_eq!(&*request.path, "todo.md");
    assert_eq!(request.at.line(), 1);
    let id = editor.tiled().0.id();
    let rows = editor.regions(id).unwrap().text.rows;
    assert_eq!(
        request.rows,
        2 * rows,
        "half before its first line, which has none"
    );
    // Until it comes, the last buffer stays.
    assert_eq!(editor.window_behind(), Some(id));
    read(&mut editor, &request, "first\nsecond\n");
    assert_eq!(editor.preview_behind(), None);
    assert_eq!(editor.window_behind(), Some(id));
    let (display, _, regions, _) = editor.drawn_excerpt(id).expect("its lines are drawn");
    assert_eq!(display.len(), "first\nsecond".len());
    assert_eq!(regions.gutter.columns, 0);
    assert_eq!(regions.area(), editor.regions(id).unwrap().area());
    let mut status = crate::editor::Status::default();
    editor.drawn_status_into(id, &mut status);
    assert_eq!(
        (status.name.as_str(), status.state.as_str()),
        ("%% todo.md  ", "not open")
    );
    let mut screen = crate::window::Screen::default();
    editor.drawn_screen_of(id, &mut screen);
    assert_eq!(screen.rows().len(), 2);
    assert_eq!(visible(&editor), before, "nothing is visited");
    assert_eq!(
        editor.buffers_by_recency().len(),
        buffers,
        "nor any buffer made"
    );
    assert!(editor.take_visits().is_empty());
}

/// A recent file's name that starts with a mark is cut as a buffer's is, with the space before
/// it, which the mark joins: the variation selector after it is then boxed (`U+E0100`, 7 cells),
/// more than the name alone took, and the modeline still fits.
#[test]
fn a_recent_files_name_whose_mark_joins_its_space_is_cut_as_it_is_drawn() {
    let (mut editor, _, _) = editor();
    editor.set_home(Some(home()));
    let name = format!("\u{1e023}\u{e0100}{}", "n".repeat(200));
    editor.remember_recent_files([home().join("notes").join(&name)]);
    switch(&mut editor, &["a", &format!("~/notes/{name}")]);
    step(&mut editor, 1);
    editor.preview_selected_file().unwrap();
    let request = editor.take_preview_request().expect("the file is read");
    read(&mut editor, &request, "first\n");
    let id = editor.tiled().0.id();
    let mut status = crate::editor::Status::default();
    editor.drawn_status_into(id, &mut status);
    assert_eq!(status.state, "not open");
    let modeline = status.modeline();
    let cells: usize = crate::display_map::text_clusters(&modeline, 0)
        .map(|cluster| cluster.cells)
        .sum();
    assert!(cells <= 80, "{modeline}");
    // Cut in its middle, as a buffer's name is (ADR 0300).
    let name = &status.name;
    let cut = name.contains('…') && name.starts_with("%% \u{1e023}") && name.ends_with("n  ");
    assert!(cut, "{name:?}");
}

/// A recent file's lines drawn over a window have nothing of the window's own buffer on its
/// modeline or header: neither a web page's line nor the size of a region.
#[test]
fn a_recent_files_lines_say_nothing_of_the_windows_own_page_or_region() {
    for line in [WindowLine::Modeline, WindowLine::Header] {
        for shows_page in [true, false] {
            let (mut editor, a, _) = editor();
            editor.set_window_line(line);
            editor.show(a);
            if shows_page {
                let page = editor.add_page_buffer("*web: docs.example.com*");
                let said = PageLine {
                    origin: "docs.example.com".into(),
                    title: "Counting words".into(),
                    ..PageLine::default()
                };
                editor.set_page_line(page, said);
                editor.show(page);
            } else {
                let mut region = SelectionSet::new(0);
                region.push_marks();
                region.move_primary(6);
                region.set_mark_active(crate::selection::MarkActive::Active);
                editor.current_mut().0.selections = region;
            }
            editor.set_home(Some(home()));
            editor.remember_recent_files([home().join("notes").join("todo.md")]);
            let id = editor.tiled().0.id();
            let mut status = crate::editor::Status::default();
            editor.drawn_status_into(id, &mut status);
            let own = |status: &crate::editor::Status| (status.page.clone(), status.region.clone());
            assert_ne!(own(&status), Default::default(), "its own is said");
            switch(&mut editor, &["a", "~/notes/todo.md"]);
            step(&mut editor, 1);
            editor.preview_selected_file().unwrap();
            let request = editor.take_preview_request().expect("the file is read");
            read(&mut editor, &request, "first\n");
            assert!(editor.drawn_excerpt(id).is_some());
            editor.drawn_status_into(id, &mut status);
            assert_eq!(status.state, "not open");
            assert_eq!(own(&status), Default::default(), "{}", status.modeline());
        }
    }
}

#[test]
fn the_lines_stay_on_another_files_row_and_a_buffers_row_takes_their_place() {
    let (mut editor, a) = on_a_file_row();
    editor.preview_selected_file().unwrap();
    let request = editor.take_preview_request().unwrap();
    read(&mut editor, &request, "todo\n");
    let id = editor.tiled().0.id();
    step(&mut editor, 1);
    assert!(
        editor.drawn_excerpt(id).is_some(),
        "as the last buffer stays"
    );
    step(&mut editor, -2);
    assert!(editor.drawn_excerpt(id).is_none());
    assert_eq!(editor.preview_behind(), Some((id, a)));
    // Back on the file's row, nothing comes back until it is asked for again.
    step(&mut editor, 1);
    assert_eq!(editor.preview_behind(), Some((id, a)));
    assert!(editor.take_preview_request().is_none());
    editor.preview_selected_file().unwrap();
    let request = editor.take_preview_request().unwrap();
    read(&mut editor, &request, "todo\n");
    assert!(editor.drawn_excerpt(id).is_some());
    editor.quit();
    editor.follow_cursor();
    assert_eq!(editor.window_behind(), None);
    assert!(editor.take_preview_request().is_none());
}

#[test]
fn a_read_for_an_older_press_is_dropped() {
    let (mut editor, _) = on_a_file_row();
    editor.preview_selected_file().unwrap();
    let first = editor.take_preview_request().unwrap();
    step(&mut editor, 1);
    editor.preview_selected_file().unwrap();
    let second = editor.take_preview_request().unwrap();
    assert_eq!(&*second.path, "main.rs");
    let id = editor.tiled().0.id();
    read(&mut editor, &first, "todo\n");
    assert!(editor.drawn_excerpt(id).is_none());
    read(&mut editor, &second, "main\n");
    let (display, _, _, _) = editor.drawn_excerpt(id).unwrap();
    assert_eq!(display.len(), "main".len());
}

#[test]
fn a_file_found_to_hold_secrets_or_not_read_says_so_and_draws_nothing() {
    for (read, said) in [
        (crate::editor::FilePreviewRead::Withheld, "may hold secrets"),
        (crate::editor::FilePreviewRead::Unreadable, "not read"),
    ] {
        let (mut editor, a) = on_a_file_row();
        editor.preview_selected_file().unwrap();
        let request = editor.take_preview_request().unwrap();
        editor.preview_read(request.generation, read);
        editor.follow_cursor();
        let id = editor.tiled().0.id();
        assert!(editor.drawn_excerpt(id).is_none(), "{said}");
        assert_eq!(editor.preview_behind(), Some((id, a)), "{said}");
        assert_eq!(editor.prompt().unwrap().message(), Some(said));
    }
}

/// From the browser area a page draws in the area's window, where `RET` shows it, and any other
/// buffer in the tree's (ADR 0234, amended 2026-12-28).
#[test]
fn a_page_draws_in_the_browser_area_s_window_when_it_is_selected() {
    let (mut editor, a, _) = editor();
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 160,
    });
    let tree = editor.tiled().0.id();
    let [one, two] = ["*web: a.example*", "*web: b.example*"].map(|n| editor.add_page_buffer(n));
    let area = editor.place_page(one).unwrap().window();
    editor.select_window(area);
    switch(&mut editor, &["*web: b.example*", "*web: a.example*", "a"]);
    assert_eq!(editor.preview_behind(), Some((area, two)));
    assert_eq!(editor.drawn_window(area).unwrap().0.buffer(), two);
    step(&mut editor, 1);
    assert_eq!(editor.preview_behind(), None, "its own page");
    step(&mut editor, 1);
    assert_eq!(editor.preview_behind(), Some((tree, a)));
    editor.quit();
    assert_eq!(editor.window_by_id(area).unwrap().buffer(), one);
}
