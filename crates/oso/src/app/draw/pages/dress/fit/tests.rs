//! Tests of how the selected page's chip gives way on a narrow page (ADR 0313, as amended).
//!
//! Must not depend on: the browser or the window layer; they run on the editor alone.

use oso_core::buffer::{PageDownloads, PageKeys, PageLine, PageMark, PageSecurity};
use oso_core::editor::{AgentChannel, DictationMark, Editor, SessionMarks, Status};
use oso_core::frame::{FrameSize, WindowLine};
use oso_core::minibuffer::cells_of;
use oso_render::Face;

use super::selected_chip;

const SESSIONS: SessionMarks = SessionMarks {
    needs_input: 2,
    done: 3,
    dark: false,
};

/// An editor whose one window, 200 columns wide, shows a page with every part of its line.
fn editor(security: PageSecurity) -> Editor {
    let mut editor = Editor::default();
    editor.set_window_line(WindowLine::Header);
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 200,
    });
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    let line = PageLine {
        security,
        origin: "example.com".into(),
        path: "/a/b".into(),
        title: "A title".into(),
        loading: Some(40),
        keys: PageKeys::Page,
        zoom: Some(120),
        downloads: Some(PageDownloads {
            count: 1,
            percent: Some(45),
        }),
        ..PageLine::default()
    };
    editor.set_page_line(page, line);
    editor.set_front_space("main");
    editor
}

/// The frame's every mark but a waiting question.
fn marked(editor: &mut Editor) {
    editor.set_agent_channel(AgentChannel::Connected);
    editor.set_dictation_mark(DictationMark::Recording);
    editor.set_session_marks(SESSIONS);
}

fn asks(editor: &mut Editor) {
    editor
        .ask_for_agent("Let it in?", "agent-channel-allow", ["allow", "refuse"])
        .unwrap();
}

fn chip(editor: &Editor, warnings: &str, room: usize) -> Vec<(String, Face)> {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    selected_chip(&status, (warnings, editor.session_marks()), true, room)
}

fn said(editor: &Editor, warnings: &str, room: usize) -> String {
    (chip(editor, warnings, room).iter())
        .map(|(text, _)| text.as_str())
        .collect()
}

/// Each part goes whole, in the author's order, as the chip narrows by a cell at a time.
#[test]
fn the_parts_give_way_whole_and_the_security_last() {
    let mut editor = editor(PageSecurity::NotSecure);
    marked(&mut editor);
    let warnings = "[docked hidden] ";
    let mut seen: Vec<String> = Vec::new();
    for room in (10..=160).rev() {
        let said = said(&editor, warnings, room);
        assert!(cells_of(&said) <= room, "{room}: {said}");
        assert!(said.contains("not secure"), "{room}: {said}");
        if seen.last() != Some(&said) {
            seen.push(said);
        }
    }
    let marks = "[docked hidden]  Agent  ● REC  ⚠ 2  ● 3  not secure";
    let after = |rest: &str| format!("{marks}{rest}");
    assert_eq!(
        seen,
        [
            after("  example.com/a/b  A title  loading 40%  page  120%  ↓1 45%  main"),
            after("  example.com/a/b  A title  loading 40%  page  120%  ↓1 45%"),
            after("  example.com/a/b  loading 40%  page  120%  ↓1 45%"),
            after("  example.com  loading 40%  page  120%  ↓1 45%"),
            after("  example.com  loading 40%  page  120%  ↓1"),
            after("  example.com  loading 40%  page  ↓1"),
            after("  …  loading 40%  page  ↓1"),
            after("  …  loading 40%  page"),
            after("  …  page"),
            after("  …"),
            "[docked hidden]  Agent  ● REC  ⚠ 2  not secure  …".to_owned(),
            "Agent  ● REC  ⚠ 2  not secure  …".to_owned(),
            "● REC  ⚠ 2  not secure  …".to_owned(),
            "● REC  ⚠ 2  not secure".to_owned(),
            "● REC  not secure".to_owned(),
            "not secure".to_owned(),
        ]
    );
}

/// On a page of any width the chip has the site whole, or says with `…` that it is missing, as
/// long as that has room beside the security; never a part of it, which could be another
/// site's name.
#[test]
fn a_site_is_whole_or_its_place_says_it_is_missing() {
    for origin in ["evilexample.com", "example.com.evil.test"] {
        let mut editor = editor(PageSecurity::NotSecure);
        let page = editor.window().buffer();
        let mut line = editor.buffer(page).unwrap().page_line().unwrap().clone();
        line.origin = origin.into();
        editor.set_page_line(page, line);
        for columns in 17..=200 {
            editor.set_frame_size(FrameSize { rows: 30, columns });
            let said = said(&editor, "", columns - 4);
            assert!(said.contains("not secure"), "{columns}: {said}");
            if !said.contains(origin) {
                assert!(said.contains("not secure  …"), "{columns}: {said}");
                assert!(!said.contains("ample"), "{columns}: {said}");
            }
        }
    }
}

/// A waiting question keeps its mark as it gives way: first the key that goes to it.
#[test]
fn a_waiting_question_shortens_before_it_goes() {
    let mut editor = editor(PageSecurity::NotSecure);
    asks(&mut editor);
    for (room, shown) in [
        (37, "⚠ Agent asks · C-c C-j  not secure  …"),
        (36, "⚠ Agent asks  not secure  …"),
        (27, "⚠ Agent asks  not secure  …"),
        (26, "⚠ Agent  not secure  …"),
        (22, "⚠ Agent  not secure  …"),
        (21, "⚠ Agent  not secure"),
        (19, "⚠ Agent  not secure"),
        (18, "not secure"),
    ] {
        assert_eq!(said(&editor, "", room), shown, "{room}");
    }
    let face = chip(&editor, "", 20)[0].1;
    assert_eq!(face, Face::SessionAlert);
    // A recording outlasts it.
    editor.set_dictation_mark(DictationMark::Recording);
    assert_eq!(said(&editor, "", 20), "● REC  not secure");
}

/// On a page of 24 columns, 20 cells of chip, a refused certificate leaves no room for a mark;
/// with less than its own, it is cut, marked.
#[test]
fn a_refused_certificate_has_the_chip_of_a_narrow_page_alone() {
    let mut editor = editor(PageSecurity::CertificateRefused);
    marked(&mut editor);
    asks(&mut editor);
    assert_eq!(said(&editor, "", 20), "certificate refused");
    assert_eq!(said(&editor, "", 12), "certificate…");
    assert_eq!(chip(&editor, "", 12)[0].1, Face::Warning);
}

/// Whose page it is goes after the frame's `Agent`, before the sessions that need input.
#[test]
fn whose_page_it_is_gives_way_after_the_channel() {
    let mut editor = editor(PageSecurity::NotSecure);
    let page = editor.window().buffer();
    editor.set_page_line(
        page,
        PageLine {
            mark: PageMark::Lent,
            security: PageSecurity::NotSecure,
            ..PageLine::default()
        },
    );
    editor.set_agent_channel(AgentChannel::Connected);
    editor.set_session_marks(SESSIONS);
    assert_eq!(said(&editor, "", 27), "⚠ 2  lent  not secure");
    assert_eq!(said(&editor, "", 20), "⚠ 2  not secure");
}

/// A mark that blinks off leaves blanks as wide, in any room: what is after it neither moves
/// nor changes.
#[test]
fn a_mark_that_blinks_off_leaves_its_cells() {
    let mut editor = editor(PageSecurity::NotSecure);
    marked(&mut editor);
    asks(&mut editor);
    for room in 10..160 {
        editor.set_agent_asks_dark(false);
        editor.set_session_marks(SESSIONS);
        let lit = said(&editor, "", room);
        editor.set_agent_asks_dark(true);
        editor.set_session_marks(SessionMarks {
            dark: true,
            ..SESSIONS
        });
        let dark = said(&editor, "", room);
        assert_eq!(cells_of(&dark), cells_of(&lit), "{room}");
        let mut blanked = lit.clone();
        for mark in [
            "⚠ Agent asks · C-c C-j",
            "⚠ Agent asks",
            "⚠ Agent",
            "⚠ 2",
            "● 3",
        ] {
            blanked = blanked.replace(mark, &" ".repeat(cells_of(mark)));
        }
        assert_eq!(dark, blanked, "{room}");
    }
}
