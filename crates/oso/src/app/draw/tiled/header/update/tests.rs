//! Tests of an update in a header, a web page's header and a modeline: the bar's share, what a
//! narrow row drops of it, and that a window not selected says nothing of it.
//!
//! Must not depend on: the updater; a status's layout is read.

use oso_core::buffer::{Buffer, PageLine};
use oso_core::editor::{Editor, Status};
use oso_core::frame::{FrameSize, WindowLine};
use oso_core::minibuffer::cells_of;
use oso_render::{Face, PaneContent, Span};

use super::super::{Header, PageShown, header, page};
use super::{AT_UPDATE, BAR_CELLS, EMPTY, FULL, UpdateShown, turns};
use crate::app::draw::tiled::modeline::{modeline_content, modeline_spans};

fn status(editor: &Editor) -> Status {
    let mut status = Status::default();
    editor.status_into(editor.window().id(), &mut status);
    status
}

fn file() -> Status {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.txt", "text\n"));
    let size = FrameSize {
        rows: 10,
        columns: 100,
    };
    editor.set_frame_size(size);
    status(&editor)
}

fn text(spans: &[Span<'_>]) -> String {
    spans.iter().map(|span| span.text).collect()
}

fn laid<'a>(status: &'a Status, update: &'a UpdateShown, columns: usize) -> Header<'a> {
    header(status, (None, false, Some(update)), (columns, None, None))
}

#[test]
fn the_bar_shows_the_share_that_is_here_and_is_full_only_at_the_end() {
    assert_eq!(cells_of(FULL), BAR_CELLS);
    assert_eq!(cells_of(EMPTY), BAR_CELLS + 1);
    let status = file();
    for (received, bar) in [
        (0, "dist-31 ──────────── 0%"),
        (420, "dist-31 ━━━━━─────── 42%"),
        (999, "dist-31 ━━━━━━━━━━━─ 99%"),
        (1000, "dist-31 ━━━━━━━━━━━━ 100%"),
        (2000, "dist-31 ━━━━━━━━━━━━ 100%"),
    ] {
        let update = UpdateShown::downloads("dist-31", received, 1000);
        let shown = text(&laid(&status, &update, 100).spans);
        assert!(shown.ends_with(&format!("  {bar}  1:0 ")), "{shown:?}");
        assert_eq!(cells_of(&shown), 100);
    }
    let nothing = UpdateShown::downloads("dist-31", 0, 0);
    assert!(text(&laid(&status, &nothing, 100).spans).contains(" 0%"));
}

#[test]
fn a_narrow_row_drops_the_bar_first_and_the_percent_after_the_position() {
    let status = file();
    let update = UpdateShown::downloads("dist-31", 420, 1000);
    let shown = |columns| {
        let shown = text(&laid(&status, &update, columns).spans);
        let words: Vec<_> = shown.split_whitespace().collect();
        words.join(" ")
    };
    assert_eq!(
        shown(60),
        "main.txt Fundamental dist-31 ━━━━━─────── 42% 1:0"
    );
    assert_eq!(shown(44), "main.txt Fundamental dist-31 42% 1:0");
    assert_eq!(shown(32), "main.txt dist-31 42% 1:0");
    assert_eq!(shown(25), "main.txt dist-31 42%");
    assert_eq!(shown(16), "main.txt");
}

#[test]
fn what_runs_is_green_and_what_may_wait_for_the_person_is_a_warning() {
    let status = file();
    let face = |update: &UpdateShown, words: &str| {
        let laid = laid(&status, update, 100);
        let found = laid.spans.iter().find(|span| span.text == words);
        found.map(|span| span.face)
    };
    let come = UpdateShown::downloads("dist-31", 420, 1000);
    assert_eq!(face(&come, "━━━━━"), Some(Face::SessionWorking));
    assert_eq!(face(&come, "─────── "), Some(Face::Prompt));
    assert_eq!(face(&come, "42%"), Some(Face::Prompt));
    let goes = UpdateShown::goes('⠹', "dist-31 verifying 3/4");
    assert_eq!(face(&goes, "⠹"), Some(Face::SessionWorking));
    assert_eq!(face(&goes, " dist-31 verifying 3/4"), Some(Face::Prompt));
    let waits = UpdateShown::MayWait("⚠ CEF 158 signing 5/7: keychain".to_owned());
    let words = "⚠ CEF 158 signing 5/7: keychain";
    assert_eq!(face(&waits, words), Some(Face::Warning));
}

/// The mark alone is an image, with a blank more after it, in a header and in a modeline; a bar's
/// build, a warning and a row with no room for it are text.
#[test]
fn the_mark_of_what_goes_on_draws_as_an_image_and_nothing_else_does() {
    let status = file();
    let goes = UpdateShown::goes('⠹', "dist-31 verifying 3/4").with_image();
    let header = laid(&status, &goes, 100);
    assert_eq!(header.spans[AT_UPDATE].text, "⠹");
    assert!(turns(&header.spans));
    assert!(text(&header.spans).contains("⠹  dist-31 verifying 3/4"));
    assert!(!turns(&laid(&status, &goes, 16).spans), "no room");
    let modeline = |update: &UpdateShown, as_text| {
        let spans = modeline_spans(&status, Some(update));
        let lines = [&spans[..]];
        let PaneContent::MarkedLines(shown) = modeline_content(&lines, as_text) else {
            panic!("marked lines");
        };
        let marked = shown.marks.iter().map(|&(_, at)| spans[at].text);
        marked.filter(|text| !text.is_empty()).collect::<String>()
    };
    assert_eq!(modeline(&goes, false), "⠹");
    assert_eq!(modeline(&goes, true), "");
    let waits = UpdateShown::MayWait("⚠ CEF 158 signing 5/7: keychain".to_owned());
    for other in [UpdateShown::downloads("dist-31", 420, 1000), waits] {
        assert_eq!(other.clone().with_image(), other);
        assert!(!turns(&laid(&status, &other, 100).spans));
        assert_eq!(modeline(&other, false), "");
    }
}

#[test]
fn a_window_not_selected_says_nothing_of_it() {
    let mut status = file();
    status.selected = false;
    let update = UpdateShown::downloads("dist-31", 420, 1000);
    assert!(!text(&laid(&status, &update, 100).spans).contains("dist-31"));
    assert!(!text(&modeline_spans(&status, Some(&update))).contains("dist-31"));
}

#[test]
fn a_modeline_ends_with_it_and_has_no_bar() {
    let status = file();
    let update = UpdateShown::downloads("dist-31", 420, 1000);
    let shown = text(&modeline_spans(&status, Some(&update)));
    assert_eq!(shown, format!("{}  dist-31 42%", status.modeline()));
    assert_eq!(text(&modeline_spans(&status, None)), status.modeline());
    let goes = UpdateShown::goes('⠹', "dist-31 verifying 3/4");
    let spans = modeline_spans(&status, Some(&goes));
    let said = format!("{}  ⠹ dist-31 verifying 3/4", status.modeline());
    assert_eq!(text(&spans), said);
    assert!(spans.iter().all(|span| span.face != Face::SessionWorking));
}

#[test]
fn a_web_pages_header_says_it_and_drops_it_before_the_site() {
    let mut editor = Editor::default();
    editor.set_window_line(WindowLine::Header);
    let size = FrameSize {
        rows: 30,
        columns: 120,
    };
    editor.set_frame_size(size);
    let id = editor.add_page_buffer("*web: docs.example.com*");
    editor.show(id);
    let line = PageLine {
        origin: "docs.example.com".into(),
        title: "A title".into(),
        loading: Some(40),
        ..PageLine::default()
    };
    editor.set_page_line(id, line);
    let status = status(&editor);
    let update = UpdateShown::downloads("dist-31", 420, 1000);
    let window = editor.window().id();
    let shown = |columns| {
        let shows = PageShown::in_window(&editor, window).unwrap();
        text(&page::header(&status, (shows, Some(&update)), (columns, None, None)).spans)
    };
    let wide = shown(120);
    assert!(
        wide.contains("loading 40% · dist-31 ━━━━━─────── 42% "),
        "{wide:?}"
    );
    let mut before = wide;
    for columns in (10..120).rev() {
        let row = shown(columns);
        assert!(cells_of(&row) <= columns, "{row:?}");
        // The title is not cut while the bar shows, and the site stays while the update does.
        assert!(!row.contains('─') || row.contains("A title"), "{row:?}");
        assert!(
            !row.contains("dist-31") || row.contains("docs.example.com"),
            "{row:?}"
        );
        assert!(
            before.contains("dist-31") || !row.contains("dist-31"),
            "{row:?}"
        );
        before = row;
    }
}
