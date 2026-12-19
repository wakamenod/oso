//! Tests of what is drawn over a web page's view (ADR 0313, as amended): the selected page's
//! chip, its page line after the frame's marks, a page not selected with its name pill and its
//! dim, oso's words on a page that is not secure, and nothing under the modeline layout.
//!
//! Must not depend on: the browser or the window layer; a frame only reads the editor's state.

use oso_core::buffer::{PageKeys, PageLine, PageSecurity, Replacement};
use oso_core::display_map::Preedit;
use oso_core::editor::{AgentChannel, DictationMark, Editor};
use oso_core::frame::{Cards, CellRect, FrameSize, PixelGrid, Way, WindowLine};
use oso_core::minibuffer::Kind;
use oso_core::window::WindowId;
use oso_render::Face;

use super::super::super::tiled::statuses_into;
use super::super::super::toast::under_a_chip;
use super::super::super::{Cells, with_panes};
use super::{Corner, PageDress, name_pill, page_dresses};

/// A frame of 160 columns under `line`, a file's window on the left and a page's on the right,
/// the page's selected if `page_selected`: the editor, and the page's window.
fn frame(line: WindowLine, page_selected: bool, security: PageSecurity) -> (Editor, WindowId) {
    let mut editor = Editor::default();
    editor.set_window_line(line);
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 160,
    });
    let right = editor.split_window(Way::Across, page_selected).unwrap();
    let page = editor.add_page_buffer("*web: example.com*");
    let left = editor.window().id();
    if !page_selected {
        editor.select_window(right);
    }
    editor.show(page);
    if !page_selected {
        editor.select_window(left);
    }
    editor.set_page_line(
        page,
        PageLine {
            security,
            origin: "example.com".into(),
            path: "/a/b".into(),
            title: "A title".into(),
            keys: if page_selected {
                PageKeys::Page
            } else {
                PageKeys::Unsaid
            },
            zoom: Some(120),
            ..PageLine::default()
        },
    );
    (editor, right)
}

fn dresses(editor: &Editor, dim: f32) -> Vec<PageDress> {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let mut out = Vec::new();
    page_dresses(editor, (&statuses, &Cells::default()), dim, &mut out);
    out
}

fn text(spans: &[(String, Face)]) -> String {
    spans.iter().map(|(text, _)| text.as_str()).collect()
}

#[test]
fn the_selected_page_s_chip_says_its_whole_line_at_its_top_right() {
    let (editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    let dresses = dresses(&editor, 0.12);
    assert_eq!(dresses.len(), 1, "the file's window has none");
    let dress = &dresses[0];
    assert_eq!(dress.window, page);
    assert!(!dress.dimmed, "in use");
    let (corner, spans) = dress.chip.as_ref().unwrap();
    assert_eq!(*corner, Corner::TopRight);
    assert_eq!(text(spans), "https  example.com/a/b  A title  page  120%");
    // The path and the title dim, as the modeline draws them.
    let face_of = |part: &str| {
        spans
            .iter()
            .find(|(text, _)| text.contains(part))
            .unwrap()
            .1
    };
    assert_eq!(face_of("example.com"), Face::Float);
    assert_eq!(face_of("/a/b"), Face::Prompt);
    assert_eq!(face_of("A title"), Face::Prompt);
    assert_eq!(face_of("https"), Face::Float);
}

#[test]
fn the_selected_page_s_chip_carries_the_frame_s_marks_first() {
    let (mut editor, _) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_agent_channel(AgentChannel::Connected);
    editor.set_dictation_mark(DictationMark::Recording);
    let dresses = dresses(&editor, 0.0);
    let (_, spans) = dresses[0].chip.as_ref().unwrap();
    let said = text(spans);
    assert!(
        said.starts_with("Agent  ● REC  https  example.com"),
        "{said:?}"
    );
    assert!(said.contains("● REC"), "{said:?}");
    assert!(said.ends_with("120%"), "{said:?}");
    let agent = spans
        .iter()
        .find(|(text, _)| text.contains("Agent"))
        .unwrap();
    assert_eq!(agent.1, Face::Warning, "bright while an agent is connected");
    let rec = spans.iter().find(|(text, _)| text.contains("REC")).unwrap();
    assert_eq!(rec.1, Face::Dictation);
}

#[test]
fn a_page_not_selected_has_its_name_pill_at_its_top_left_and_is_dimmed() {
    let (editor, page) = frame(WindowLine::Header, false, PageSecurity::Https);
    let dresses = dresses(&editor, 0.12);
    let dress = &dresses[0];
    assert_eq!(dress.window, page);
    assert!(dress.dimmed);
    let (corner, spans) = dress.chip.as_ref().unwrap();
    assert_eq!(*corner, Corner::TopLeft);
    assert_eq!(spans, &[("*web: example.com*".to_owned(), Face::Float)]);
    // `[ui] inactive_dim = 0` dims nothing.
    assert!(!self::dresses(&editor, 0.0)[0].dimmed);
}

#[test]
fn a_page_that_is_not_plain_https_says_so_in_the_warning_face() {
    for security in [
        PageSecurity::NotSecure,
        PageSecurity::CertificateRefused,
        PageSecurity::Failed,
        PageSecurity::Ended,
    ] {
        let (editor, _) = frame(WindowLine::Header, false, security);
        let (_, pill) = dresses(&editor, 0.12)[0].chip.clone().unwrap();
        assert_eq!(pill.len(), 2, "{security:?}");
        assert_eq!(pill[1].1, Face::Warning, "{security:?}");
        let (editor, _) = frame(WindowLine::Header, true, security);
        let (_, chip) = dresses(&editor, 0.12)[0].chip.clone().unwrap();
        assert_eq!(chip[0].1, Face::Warning, "{security:?}");
    }
}

#[test]
fn under_the_modeline_layout_a_page_has_no_chip_and_is_still_dimmed() {
    let (editor, _) = frame(WindowLine::Modeline, false, PageSecurity::Https);
    let dresses = dresses(&editor, 0.12);
    assert_eq!(dresses[0].chip, None);
    assert!(dresses[0].dimmed);
}

#[test]
fn one_window_is_never_dimmed() {
    let mut editor = Editor::default();
    editor.set_window_line(WindowLine::Header);
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 160,
    });
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    let dresses = dresses(&editor, 0.3);
    assert!(!dresses[0].dimmed);
}

/// Under toasts, a message over the selected page is a toast's chip at the top right of its
/// text, below the status chip's row; an error has its edge and the text `✕`; a tell, as the
/// hint letters, is at the bottom left; and nothing under `"echo"` (ADR 0323).
#[test]
fn under_toasts_the_selected_pages_message_and_tell_are_a_toasts_chip() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.echo("Saved");
    assert_eq!(dresses(&editor, 0.0)[0].tell, None, "not under echo");
    editor.set_toasts(true);
    let area = editor.frame().regions(page).unwrap().text;
    let tell = dresses(&editor, 0.0)[0].tell.clone().expect("a chip");
    let rows: Vec<String> = tell.rows.iter().map(|row| text(row)).collect();
    assert_eq!(rows, ["Saved"]);
    assert!(!tell.error);
    let at = tell.cells;
    assert_eq!(at.row, 1, "below the status chip's row");
    assert_eq!(
        at.column + at.columns,
        area.columns - 1,
        "a column in from the right"
    );
    assert_eq!((at.rows, at.columns), (1, "Saved".len() + 2));

    editor.echo_error("C-x C-z is undefined");
    let tell = dresses(&editor, 0.0)[0].tell.clone().unwrap();
    assert!(tell.error);
    assert_eq!(tell.rows[0][0], ("✕ ".to_owned(), Face::EchoError));

    editor.echo_as_tell("Hint: AB");
    let tell = dresses(&editor, 0.0)[0].tell.clone().unwrap();
    assert_eq!(
        tell.cells,
        CellRect {
            row: area.rows - 1,
            column: 1,
            rows: 1,
            columns: "Hint: AB".len() + 2,
        },
        "the bottom left"
    );
}

/// The text of the ask line's chip over the selected page, with blanks where it shows none, and
/// its cursor's box.
fn asked(editor: &Editor) -> (String, Option<std::ops::Range<usize>>) {
    let ask = dresses(editor, 0.0)[0].ask.clone().expect("an ask line");
    let mut line = String::new();
    let mut at = 0;
    for (column, text, _) in &ask.texts {
        line.extend(std::iter::repeat_n(' ', column - at));
        line.push_str(text);
        at = column + oso_core::minibuffer::cells_of(text);
    }
    (line, ask.caret)
}

const TEXT: Kind = Kind::Text { history: None };

/// Types `text` in the innermost prompt, empty until now, its cursor after it.
fn typed(editor: &mut Editor, text: &str) {
    let buffer = editor.prompt().unwrap().buffer();
    editor
        .apply_edits(buffer, &[Replacement { range: 0..0, text }])
        .unwrap();
    editor.follow_cursor();
}

/// Under toasts, a one-row ask over the selected page is a chip at its bottom: the label, the
/// answer with its cursor, and the message, at the cells the prompt's layout gives the input
/// method; what is composed goes in the answer, with its lines; and none under `"echo"`
/// (ADR 0323, section 4).
#[test]
fn under_toasts_a_one_row_ask_is_the_ask_line_s_chip() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.open_prompt("Find in page: ", TEXT).unwrap();
    assert_eq!(dresses(&editor, 0.0)[0].ask, None, "not under echo");
    editor.set_toasts(true);
    let area = editor.frame().regions(page).unwrap().text;
    let ask = dresses(&editor, 0.0)[0].ask.clone().unwrap();
    let panel = CellRect {
        row: area.rows - 1,
        column: 1,
        rows: 1,
        columns: area.columns - 2,
    };
    assert_eq!(ask.cells, Some(panel));
    assert!(!format!("{ask:?}").contains("Find"), "not in a log");
    // The frame's panel under it is the card the chip is, in its place and its fill.
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    with_panes(&editor, &statuses, &mut Cells::default(), |panes| {
        let of_ask = |pane: &&oso_render::Pane<'_>| pane.region.row == area.row + panel.row;
        let drawn = (panes.iter().filter(of_ask)).find_map(|pane| pane.panel.as_ref());
        let drawn = drawn.expect("the ask's panel");
        assert_eq!(drawn.cells.column, area.column + panel.column);
        assert_eq!(drawn.cells.columns, panel.columns);
        assert_eq!(drawn.fill, oso_render::FloatFill::Surface);
        assert_eq!(drawn.edge, Face::FloatEdge);
    });
    // A column of the panel before the label.
    assert_eq!(asked(&editor), (" Find in page: ".to_owned(), Some(15..16)));

    typed(&mut editor, "ab日");
    editor.prompt_says("2/9");
    let (line, caret) = asked(&editor);
    assert!(line.starts_with(" Find in page: ab日 "), "{line}");
    assert!(line.contains(" [2/9]"), "{line}");
    assert_eq!(caret, Some(19..20));
    // The box is where the input method is told the cursor is.
    let grid = PixelGrid::new(8.0, 16.0);
    editor.set_pixel_grid(grid);
    let input = editor.cursor_area(grid).unwrap();
    assert_eq!(input.x, grid.cell(0, (area.column + 1 + 19) as i64)[0]);

    editor.set_preedit(Some(Preedit::new("ほん".into(), Some(0..3))));
    let ask = dresses(&editor, 0.0)[0].ask.clone().unwrap();
    assert!(asked(&editor).0.starts_with(" Find in page: ab日ほん"));
    assert_eq!(ask.composed.unwrap().0, 19..23);
}

/// A passphrase shows its stars, a question its keys, each letter's cell filled (ADR 0326).
#[test]
fn the_ask_line_masks_a_passphrase_and_fills_a_question_s_keys() {
    let (mut editor, _) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_toasts(true);
    editor
        .open_prompt("Passphrase: ", Kind::Passphrase)
        .unwrap();
    typed(&mut editor, "sesame");
    let (line, caret) = asked(&editor);
    assert_eq!(line, " Passphrase: ******");
    assert_eq!(caret, Some(19..20));
    editor.quit();
    editor
        .ask("Lend the page? (y or n)", "keyboard-quit")
        .unwrap();
    let ask = dresses(&editor, 0.0)[0].ask.clone().unwrap();
    assert!(asked(&editor).0.starts_with(" Lend the page?"));
    let keys: Vec<Face> = ask.fills.iter().map(|(_, face)| *face).collect();
    assert_eq!(keys, [Face::MenuKey, Face::MenuKey]);
    let line = asked(&editor).0;
    let filled = ask.fills.iter().map(|(cells, _)| &line[cells.clone()]);
    assert_eq!(filled.collect::<Vec<_>>(), ["y", "n"]);
    assert_eq!(ask.caret, None);
}

/// A message over the page leaves the ask where it is, and a tell goes above its line (ADR
/// 0323, section 2).
#[test]
fn under_toasts_an_ask_stays_while_a_message_or_a_tell_shows() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_toasts(true);
    editor.open_prompt("Find in page: ", TEXT).unwrap();
    let rows = editor.frame().regions(page).unwrap().text.rows;
    editor.message("Zoom 125%");
    let dress = dresses(&editor, 0.0).remove(0);
    assert_eq!(dress.tell.unwrap().cells.row, 1);
    assert!(dress.ask.is_some());
    editor.echo_as_tell("C-x-");
    let dress = dresses(&editor, 0.0).remove(0);
    assert_eq!(dress.tell.unwrap().cells.row, rows - 2, "above the line");
}

/// Whether the frame draws a panel on `row` that is no toast's.
fn panel_drawn(editor: &Editor, row: usize) -> bool {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    with_panes(editor, &statuses, &mut Cells::default(), |panes| {
        (panes.iter())
            .any(|pane| pane.region.row == row && pane.panel.is_some() && !under_a_chip(pane.id))
    })
}

/// On a narrow page the line keeps 8 cells for the answer, cuts the label and names no keys
/// (ADR 0323, B2e).
#[test]
fn a_narrow_page_s_ask_line_cuts_the_label() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_toasts(true);
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 50,
    });
    let columns = editor.frame().regions(page).unwrap().text.columns;
    assert!((20..26).contains(&columns), "{columns}");
    editor.open_prompt("Find in page: ", TEXT).unwrap();
    typed(&mut editor, "kanji");
    editor.prompt_says("2/9");
    let (line, caret) = asked(&editor);
    let cut = line.find('…').expect("a cut label");
    assert_eq!(&line[cut..], "… kanji", "{line}");
    assert!(" Find in page:".starts_with(&line[..cut]), "{line}");
    let before = oso_core::minibuffer::cells_of(&line);
    assert_eq!(caret, Some(before..before + 1));
}

/// A search begun over a page, as by `C-M-s`, has its line in the chip, what is composed in it
/// underlined; a message's chip leaves it there (ADR 0323, B2e).
#[test]
fn a_search_over_a_page_is_on_its_ask_line() {
    let (mut editor, _) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_toasts(true);
    editor.set_migemo(false);
    editor.isearch_begin(false, false);
    editor.isearch_add("ab");
    let (line, caret) = asked(&editor);
    assert!(line.contains("I-search: ab"), "{line}");
    assert_eq!(caret, None);
    let before = line.find("ab").unwrap() + 2;
    editor.set_preedit(Some(Preedit::new("ほん".into(), Some(0..3))));
    let ask = dresses(&editor, 0.0)[0].ask.clone().unwrap();
    assert!(asked(&editor).0.contains("I-search: abほん"));
    let composed = ask.composed.expect("underlined");
    assert_eq!(composed, (before..before + 4, Some(before..before + 2)));
    editor.set_preedit(None);
    editor.message("Zoom 125%");
    let dress = dresses(&editor, 0.0).remove(0);
    assert!(dress.tell.is_some() && dress.ask.is_some());
    editor.isearch_exit();
    editor.clear_echo();
    assert_eq!(dresses(&editor, 0.0)[0].ask, None);
}

/// On a page of two rows the status chip has one and an ask the other: a message takes the
/// ask's until the next key, in the frame too, as it took the echo row (ADR 0323, B2e).
#[test]
fn a_message_with_no_other_row_takes_the_ask_line() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_toasts(true);
    editor.set_frame_size(FrameSize {
        rows: 2,
        columns: 160,
    });
    assert_eq!(editor.frame().regions(page).unwrap().text.rows, 2);
    let begins: [fn(&mut Editor); 2] = [
        |editor| {
            editor.open_prompt("Find in page: ", TEXT).unwrap();
        },
        |editor| {
            editor.isearch_begin(false, false);
        },
    ];
    for begin in begins {
        begin(&mut editor);
        assert!(dresses(&editor, 0.0)[0].ask.is_some());
        assert!(panel_drawn(&editor, 1));
        editor.error("The page did not load");
        let dress = dresses(&editor, 0.0).remove(0);
        assert_eq!(dress.ask, None);
        let tell = dress.tell.expect("the error");
        assert!(tell.error);
        assert_eq!((tell.cells.row, tell.cells.rows), (1, 1));
        assert!(!panel_drawn(&editor, 1));
        editor.clear_echo();
        assert!(
            dresses(&editor, 0.0)[0].ask.is_some(),
            "back at the next key"
        );
        editor.quit();
        editor.isearch_exit();
        editor.clear_echo();
    }
}

/// On a page too narrow for both, a pill's name gives way and the security words stay whole;
/// where they have no room alone, their cut is marked (ADR 0313, section 1).
#[test]
fn a_narrow_page_s_pill_keeps_its_security_words() {
    let (editor, _) = frame(WindowLine::Header, false, PageSecurity::NotSecure);
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let status = statuses
        .iter()
        .map(|(_, status)| status)
        .find(|status| !status.page_parts()[0].0.is_empty())
        .expect("the page's");
    let pill = |columns| text(&name_pill("*web: 127.0.0.1*", status, true, columns - 4));
    for (columns, shown) in [
        (32, "*web: 127.0.0.1*  not secure"),
        (31, "…  not secure"),
        (17, "…  not secure"),
        (16, "not secure"),
        (14, "not secure"),
        (10, "not s…"),
    ] {
        let shown_now = pill(columns);
        assert_eq!(shown_now, shown, "{columns}");
        assert!(oso_core::minibuffer::cells_of(&shown_now) <= columns - 4);
    }
    let https = text(&name_pill("*web: 127.0.0.1*", status, false, 10));
    assert_eq!(https, "…", "no part of it");
}

/// A pill has its page's name whole, or `…` in its place: cut at its start,
/// `*web: evilexample.com*` would show as `…example.com*`, another site's.
#[test]
fn a_pill_s_name_never_shows_as_another_site_s() {
    let (editor, _) = frame(WindowLine::Header, false, PageSecurity::NotSecure);
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let status = (statuses.iter().map(|(_, status)| status))
        .find(|status| !status.page_parts()[0].0.is_empty())
        .expect("the page's");
    let name = "*web: evilexample.com*";
    for insecure in [true, false] {
        let words = if insecure { "  not secure" } else { "" };
        for room in 13..60 {
            let shown = text(&name_pill(name, status, insecure, room));
            let whole = [name, words].concat();
            let missing = ["…", words].concat();
            assert!([whole, missing].contains(&shown), "{room}: {shown}");
        }
    }
}

/// Under cards, the toast the frame draws under a page's chip is on the page's grid, on a wide
/// page and on one too narrow to hold a window's toast, where it stuck out over the window left
/// of it (ADR 0298, ADR 0323).
#[test]
fn under_cards_the_toast_is_on_the_page_s_grid() {
    let (mut editor, page) = frame(WindowLine::Header, true, PageSecurity::Https);
    editor.set_toasts(true);
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_cards(Some(Cards {
        gap: 12,
        padding: 8,
    }));
    for (width, narrow) in [(1600, false), (520, true)] {
        editor.set_surface(width, 800);
        let regions = *editor.frame().regions(page).unwrap();
        assert_eq!(regions.text.columns < 26, narrow);
        let origin = regions.origin();
        assert_ne!(origin, editor.frame().windows()[0].1.origin());
        editor.echo_error("C-o is undefined");
        let mut statuses = Vec::new();
        statuses_into(&editor, &mut statuses);
        let mut cells = Cells::default();
        cells.looks.toasts = true;
        with_panes(&editor, &statuses, &mut cells, |panes| {
            let toast: Vec<_> = (panes.iter().filter(|pane| under_a_chip(pane.id)))
                .map(|pane| pane.origin)
                .collect();
            assert_eq!(toast, [Some(origin); 2], "{width}");
        });
    }
}
