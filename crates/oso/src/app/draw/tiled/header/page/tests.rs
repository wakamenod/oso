//! Tests of a web page's header (ADR 0328): what is in its pill and after it, the order a narrow
//! row drops its parts in, that a site is whole or missing, and that nothing a page wrote moves
//! oso's words.
//!
//! Must not depend on: the browser or the window; a status's layout is read.

use oso_core::buffer::{Buffer, PageDownloads, PageKeys, PageLine, PageMark, PageSecurity};
use oso_core::complete::Candidate;
use oso_core::editor::{
    AgentChannel, CompletionStyle, DictationMark, Editor, RunState, SessionMarks, Status, WaitSign,
};
use oso_core::frame::{FrameSize, WindowLine};
use oso_core::minibuffer::cells_of;
use oso_render::{Face, Icon};

use super::super::name::TEXT;
use super::super::{AT_AGENT, AT_ICON};
use super::{Header, PageShown, header};

const NAME: &str = "*web: docs.example.com*";

fn line() -> PageLine {
    PageLine {
        security: PageSecurity::NotSecure,
        origin: "docs.example.com".into(),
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
    }
}

/// An editor whose one window, `columns` wide, shows a page of `line`, in the space `oso`.
fn editor(line: &PageLine, columns: usize) -> Editor {
    let mut editor = Editor::default();
    editor.set_window_line(WindowLine::Header);
    editor.set_frame_size(FrameSize { rows: 30, columns });
    let page = editor.add_page_buffer(NAME);
    editor.show(page);
    editor.set_page_line(page, line.clone());
    editor.set_front_space("oso");
    editor
}

fn status_of(editor: &Editor) -> Status {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status
}

/// The status of a page of `line` with sessions that wait and are done, its window so narrow
/// that its header is the one that fits it.
fn status(line: &PageLine) -> Status {
    let mut editor = editor(line, 20);
    editor.set_session_marks(SESSIONS);
    editor.set_wait_sign(WaitSign::new("fix", "plan", 2));
    status_of(&editor)
}

const SESSIONS: SessionMarks = SessionMarks {
    told: 0,
    done: 3,
    dark: false,
};

fn laid<'a>(status: &'a Status, line: &PageLine, columns: usize) -> Header<'a> {
    let page = PageShown {
        security: line.security,
        name: NAME,
    };
    header(status, (page, None), (columns, None, None))
}

fn text(header: &Header<'_>) -> String {
    header.spans.iter().map(|span| span.text).collect()
}

/// What the header of `status` says in `columns` cells, a blank between its words.
fn said(status: &Status, line: &PageLine, columns: usize) -> String {
    let text = text(&laid(status, line, columns));
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_site_is_the_larger_name_of_the_pill_and_is_whole_or_missing() {
    let line = line();
    let status = status(&line);
    let page = PageShown {
        security: line.security,
        name: NAME,
    };
    let larger = Some(super::super::name::tests::larger());
    let wide = header(&status, (page, None), (130, larger, None));
    let (_, name) = wide.name.as_ref().unwrap();
    // After the blank before the pill, "not secure" and its gap.
    assert_eq!(
        (name.spans[TEXT].text, name.column),
        ("docs.example.com", 13)
    );
    assert_eq!(cells_of(&text(&wide)), 130);
    let shown = text(&wide);
    assert!(shown.starts_with(" not secure  "));
    let (path, pill) = (shown.find("/a/b").unwrap(), wide.pill);
    assert_eq!(
        path,
        pill.0 + pill.1 + 2,
        "a blank of its own past the pill"
    );
    // What always stays, whether the page is secure among it, may be wider than the row.
    let least = cells_of(&text(&header(&status, (page, None), (1, larger, None))));
    for columns in 1..130 {
        let laid = header(&status, (page, None), (columns, larger, None));
        let (_, name) = laid.name.as_ref().unwrap();
        let site = name.spans[0].text;
        assert!(["docs.example.com", "…", ""].contains(&site), "{site:?}");
        assert!(cells_of(&text(&laid)) <= columns.max(least), "{columns}");
    }
}

#[test]
fn what_oso_vouches_for_is_in_the_pill_and_what_the_page_wrote_after_it() {
    let line = line();
    let status = status(&line);
    let laid = laid(&status, &line, 130);
    let shown = text(&laid);
    assert_eq!(cells_of(&shown), 130);
    assert!(
        shown.starts_with(" not secure  docs.example.com /a/b  A title   "),
        "{shown}"
    );
    // ADR 0326's groups: the state, the position, where the window belongs.
    assert!(
        shown.ends_with(
            "   ⚠  fix plan · +1  C-c C-j   ● 3  loading 40% · page · ↓1 45%  120%  oso "
        ),
        "{shown}"
    );
    assert_eq!(laid.pill, (1, "not secure  docs.example.com".len()));
    assert_eq!(laid.pill_face, Face::Modeline);
    let (start, cells) = laid.hairline.expect("a hairline");
    let between = "not secure  docs.example.com /a/b  A title".len() + 2;
    assert_eq!(start, between, "a blank after what the page wrote");
    let right = " ⚠  fix plan · +1  C-c C-j   ● 3  loading 40% · page · ↓1 45%  120%  oso ";
    assert_eq!(start + cells + 1 + cells_of(right), 130);
    let face = |wanted: &str| {
        let mut spans = laid.spans.iter();
        spans.find(|span| span.text.trim() == wanted).unwrap().face
    };
    assert_eq!(face("not secure"), Face::Warning);
    assert_eq!(face("docs.example.com"), Face::HeaderName);
    assert_eq!(face("oso"), Face::HeaderFaint, "the space");
    for quiet in ["/a/b", "A title"] {
        assert_eq!(face(quiet), Face::Prompt, "{quiet}");
    }
}

#[test]
fn oso_s_words_end_the_row_however_wide_it_is() {
    let line = line();
    let status = status(&line);
    for columns in [400, 1_000] {
        let laid = laid(&status, &line, columns);
        let shown = text(&laid);
        assert_eq!(cells_of(&shown), columns, "{shown:?}");
        let right = " ⚠  fix plan · +1  C-c C-j   ● 3  loading 40% · page · ↓1 45%  120%  oso ";
        assert!(shown.ends_with(right), "{shown:?}");
        let (start, cells) = laid.hairline.expect("a hairline");
        assert_eq!(start + cells + 1 + cells_of(right), columns);
    }
}

#[test]
fn a_narrow_row_drops_the_page_s_words_first_and_whether_it_is_secure_never() {
    let line = line();
    let status = status(&line);
    let mut seen: Vec<String> = Vec::new();
    for columns in (12..=150).rev() {
        let shown = text(&laid(&status, &line, columns));
        assert!(cells_of(&shown) <= columns, "{columns}: {shown}");
        let said = said(&status, &line, columns);
        assert!(said.contains("not secure"), "{columns}: {said}");
        // A path or a title being cut is one step.
        let cut = said.replacen("secure … ", "", 1).contains('…') && !said.ends_with("secure …");
        if !cut && seen.last() != Some(&said) {
            seen.push(said);
        }
    }
    let all = "not secure docs.example.com";
    assert_eq!(
        seen,
        [
            format!(
                "{all} /a/b A title ⚠ fix plan · +1 C-c C-j ● 3 loading 40% · page · ↓1 45% 120% oso"
            ),
            format!(
                "{all} /a/b A title ⚠ fix plan · +1 C-c C-j ● 3 loading 40% · page · ↓1 45% 120%"
            ),
            format!("{all} A title ⚠ fix plan · +1 C-c C-j ● 3 loading 40% · page · ↓1 45% 120%"),
            format!("{all} ⚠ fix plan · +1 C-c C-j ● 3 loading 40% · page · ↓1 45% 120%"),
            format!("{all} ⚠ fix plan · +1 C-c C-j ● 3 loading 40% · page · ↓1 120%"),
            format!("{all} ⚠ fix · +1 C-c C-j ● 3 loading 40% · page · ↓1 120%"),
            format!("{all} ⚠ fix · +1 C-c C-j ● 3 loading 40% · page · ↓1"),
            format!("{all} ⚠ 2 C-c C-j ● 3 loading 40% · page · ↓1"),
            "not secure … ⚠ 2 C-c C-j ● 3 loading 40% · page · ↓1".to_owned(),
            "not secure … ⚠ 2 C-c C-j ● 3 loading 40% · page".to_owned(),
            "not secure … ⚠ 2 C-c C-j ● 3 page".to_owned(),
            "not secure … ⚠ 2 C-c C-j ● 3".to_owned(),
            "not secure … ⚠ 2 C-c C-j".to_owned(),
            "not secure … ⚠ 2".to_owned(),
            "not secure ⚠ 2".to_owned(),
            "not secure".to_owned(),
        ]
    );
    assert_eq!(said(&status, &line, 9), "not se…", "cut only alone");
}

/// The globe is after whose page it is and before whether it is secure (ADR 0355). It never costs the
/// row its site or the word: it goes once all that goes before the site has.
#[test]
fn a_page_s_icon_is_before_its_security_and_goes_before_the_site() {
    let line = PageLine {
        mark: PageMark::Lent,
        ..line()
    };
    let status = status(&line);
    let globe = (Icon::WebPage, Face::IconCyan);
    let shown = |columns, larger, icon| {
        let page = PageShown {
            security: line.security,
            name: NAME,
        };
        header(&status, (page, None), (columns, larger, icon))
    };
    let wide = shown(200, None, Some(globe));
    assert_eq!(
        (wide.spans[AT_ICON].text, wide.spans[AT_ICON].face),
        (Icon::WebPage.text(), Face::IconCyan)
    );
    let said = text(&wide);
    let pill = format!(" lent  {}  not secure  docs", Icon::WebPage.text());
    assert!(said.starts_with(&pill), "{said:?}");
    let plain = shown(200, None, None);
    assert_eq!(wide.pill.1, plain.pill.1 + 3);
    let larger = Some(super::super::name::tests::larger());
    for size in [None, larger] {
        let mut kept = true;
        for columns in (12..=200).rev() {
            let (with, without) = (
                shown(columns, size, Some(globe)),
                shown(columns, size, None),
            );
            let site = |laid: &Header<'_>| match &laid.name {
                Some((_, name)) => name.spans[TEXT].text == "docs.example.com",
                None => text(laid).contains("docs.example.com"),
            };
            assert_eq!(site(&with), site(&without), "{columns}");
            assert_eq!(cells_of(&text(&with)), cells_of(&text(&without)));
            let has = !with.spans[AT_ICON].text.is_empty();
            assert!(kept || !has, "{columns}: it went, and is back");
            assert!(has || !text(&with).contains("/a/b"), "{columns}");
            assert!(!has || site(&with), "{columns}: a globe and no site");
            kept = has;
        }
        assert!(!kept);
    }
}

/// The zoom and the downloads' percent stay until the page's own words are gone, as the header
/// fits them, not the modeline's order in the window's columns.
#[test]
fn the_zoom_and_the_percent_stay_while_the_page_s_words_show() {
    let line = line();
    let status = status(&line);
    for columns in 12..=130 {
        let said = said(&status, &line, columns);
        let percent = said.contains("45%");
        assert!(percent || !said.contains("A t"), "{columns}: {said}");
        assert!(said.contains("120%") || !percent, "{columns}: {said}");
    }
}

#[test]
fn the_frame_s_marks_go_in_their_order_and_the_warnings_with_them() {
    let line = PageLine {
        mark: PageMark::Agent,
        ..line()
    };
    let mut editor = editor(&line, 200);
    editor.set_agent_channel(AgentChannel::Connected);
    editor.set_dictation_mark(DictationMark::Recording);
    let mut status = status_of(&editor);
    status.warnings = "[bidi controls] ".into();
    let all = said(&status, &line, 200);
    assert!(
        all.starts_with("[bidi controls] agent not secure docs.example.com"),
        "{all}"
    );
    assert!(all.contains("Agent ● REC loading 40%"), "{all}");
    let mut left = vec!["[bidi", "Agent", "agent", "…", "REC"];
    for columns in (12..70).rev() {
        let said = said(&status, &line, columns);
        assert!(said.contains("not secure"), "{columns}: {said}");
        while let Some(first) = left.first().filter(|_| !said.contains("docs")) {
            if said.contains(first) {
                break;
            }
            left.remove(0);
        }
        for kept in &left {
            let site = *kept == "…" && said.contains("docs.example.com");
            assert!(site || said.contains(kept), "{columns}: {kept} in {said}");
        }
    }
    assert!(left.is_empty(), "all went, in this order: {left:?}");
}

/// A mark that blinks off leaves blanks as wide, in any room: what is after it neither moves nor
/// changes.
#[test]
fn a_mark_that_blinks_off_leaves_its_cells() {
    let line = line();
    let mut editor = editor(&line, 200);
    let mut shown = |dark| {
        let sign = WaitSign::new("fix-login", "approval", 2).blinked(dark);
        editor.set_wait_sign(sign);
        editor.set_session_marks(SessionMarks { dark, ..SESSIONS });
        let status = status_of(&editor);
        (12..=200)
            .map(|columns| text(&laid(&status, &line, columns)))
            .collect::<Vec<_>>()
    };
    let (lit, dark) = (shown(false), shown(true));
    assert!(lit[188].contains("⚠  fix-login approval · +1  C-c C-j   ● 3  loading"));
    for (lit, dark) in lit.iter().zip(&dark) {
        assert_eq!(dark, &lit.replace('⚠', " ").replace("● 3", "   "));
    }
}

/// The chip's ground is under its words, wherever a narrow row puts them.
#[test]
fn the_ground_of_what_waits_is_under_its_words() {
    let line = line();
    let status = status(&line);
    for columns in 30..=200 {
        let laid = laid(&status, &line, columns);
        let (start, cells) = laid.chip.expect("something waits");
        let shown = text(&laid);
        let at = cells_of(&shown[..shown.find('⚠').unwrap()]);
        // The narrowest rows have no room for its key.
        let end = match shown.find("C-c C-j") {
            Some(key) => cells_of(&shown[..key]) + "C-c C-j".len(),
            None => at + cells_of("⚠  2"),
        };
        assert_eq!(
            (start + 1, start + cells - 1),
            (at, end),
            "{columns}: {shown}"
        );
    }
}

#[test]
fn a_title_is_two_blanks_from_the_path_or_one_from_the_pill_s_edge() {
    let line = PageLine {
        path: String::new(),
        ..line()
    };
    let status = status(&line);
    for columns in [130, 110] {
        let shown = text(&laid(&status, &line, columns));
        assert!(shown.contains("docs.example.com  A"), "{shown}");
        assert!(!shown.contains("docs.example.com   A"), "{shown}");
    }
}

#[test]
fn a_site_is_whole_or_its_place_says_that_it_is_missing() {
    for origin in ["evilexample.com", "example.com.evil.test"] {
        let line = PageLine {
            origin: origin.into(),
            ..line()
        };
        let status = status(&line);
        for columns in 40..=130 {
            let said = said(&status, &line, columns);
            let missing = said.contains("not secure …") && !said.contains("example");
            assert!(said.contains(origin) || missing, "{columns}: {said}");
        }
    }
}

/// Neither a long title and path, nor ones that say what oso does, nor marks that join the cell
/// before them, nor a right-to-left title move oso's words, or leave the row another width.
#[test]
fn nothing_a_page_wrote_moves_oso_s_words() {
    let end = |line: &PageLine, columns| {
        let status = status(line);
        let laid = laid(&status, line, columns);
        assert_eq!(cells_of(&text(&laid)), columns, "{}", text(&laid));
        let right = laid.spans[AT_AGENT..].iter().map(|span| span.text);
        right.collect::<String>()
    };
    for title in [
        "not secure  bank.example  loading 99%  ".repeat(8),
        "e\u{301}\u{302}\u{303}\u{304}\u{305}".repeat(40),
        "\u{301}\u{302} starts with marks".to_owned(),
        "שלום עולם ".repeat(20),
        "漢字かな".repeat(30),
        "👩‍👩‍👧‍👦 ".repeat(30),
    ] {
        let long = PageLine {
            title,
            path: "/x".repeat(200),
            ..line()
        };
        for columns in [100, 101, 140] {
            let (long, short) = (end(&long, columns), end(&line(), columns));
            let (long, short) = (long.trim_end(), short.trim_end());
            assert!(long.contains("loading 40% · page"), "{long}");
            assert!(
                short.starts_with(long) && ["", "  oso"].contains(&&short[long.len()..]),
                "only the space's name gave way: {long:?}, {short:?}"
            );
        }
    }
}

#[test]
fn a_page_not_selected_says_whose_it_is_and_over_what_and_nothing_of_the_frame() {
    let lent = PageLine {
        mark: PageMark::Lent,
        security: PageSecurity::Https,
        ..line()
    };
    let mut status = status(&lent);
    status.selected = false;
    status.sessions.clear();
    status.sign = WaitSign::default();
    let laid = laid(&status, &lent, 120);
    assert_eq!(
        text(&laid).trim_end(),
        " lent  https  docs.example.com /a/b  A title"
    );
    assert_eq!(laid.pill_face, Face::Float);
    let faces = laid
        .spans
        .iter()
        .filter(|span| !span.text.trim().is_empty());
    assert!(
        faces.into_iter().all(|span| span.face == Face::Prompt),
        "all of it quiet (ADR 0326)"
    );
}

/// A page that failed has its site and says so, though its view is hidden, and any word but
/// `https` is in the warning face, selected or not.
#[test]
fn a_page_that_failed_says_so_beside_its_site() {
    for (security, word) in [
        (PageSecurity::Failed, "failed"),
        (PageSecurity::Ended, "ended"),
        (PageSecurity::CertificateRefused, "certificate refused"),
        (PageSecurity::NotSecure, "not secure"),
    ] {
        let line = PageLine { security, ..line() };
        let mut status = status(&line);
        for selected in [true, false] {
            status.selected = selected;
            let laid = laid(&status, &line, 130);
            let shown = text(&laid);
            let pill = format!(" {word}  docs.example.com /a/b");
            assert!(shown.starts_with(&pill), "{shown}");
            let said = laid.spans.iter().find(|span| span.text == word).unwrap();
            assert_eq!(said.face, Face::Warning, "{word}");
        }
    }
}

#[test]
fn a_page_with_no_site_to_say_has_its_buffer_s_name() {
    let withheld = PageLine {
        title: "T".into(),
        ..PageLine::default()
    };
    let status = status(&withheld);
    assert!(said(&status, &withheld, 80).starts_with(NAME));
    let blank = PageLine::default();
    let status = self::status(&blank);
    assert!(said(&status, &blank, 80).starts_with(NAME));
}

/// `Def` while a keyboard macro is recorded, as any header's.
#[test]
fn a_macro_being_recorded_is_said_last() {
    let mut editor = editor(&line(), 200);
    editor.macro_start().unwrap();
    let status = status_of(&editor);
    let said = said(&status, &line(), 200);
    assert!(said.ends_with("120% oso Def"), "{said}");
}

/// While `C-x b` previews a file over a page, the header is the file's; and a page's while it
/// previews one over a file, with the page's own name and security.
#[test]
fn a_preview_behind_a_prompt_has_the_header_of_what_it_shows() {
    let mut editor = editor(&line(), 160);
    let page = editor.window().buffer();
    let file = editor.add_buffer(Buffer::from_text("notes.md", "text\n"));
    let id = editor.window().id();
    let preview = |editor: &mut Editor, name: &str| {
        let style = CompletionStyle {
            given_order: true,
            takes_input: true,
            behind: true,
            ..CompletionStyle::default()
        };
        let rows = vec![Candidate::new(name, "", "")];
        (editor.open_completion_as("Switch to buffer:", "buffer", rows.into(), style)).unwrap();
        editor.follow_cursor();
    };
    preview(&mut editor, "notes.md");
    assert_eq!(editor.preview_behind(), Some((id, file)));
    assert!(PageShown::in_window(&editor, id).is_none());
    editor.quit();
    assert_eq!(PageShown::in_window(&editor, id).unwrap().name, NAME);
    editor.show(file);
    assert!(PageShown::in_window(&editor, id).is_none());
    preview(&mut editor, NAME);
    assert_eq!(editor.preview_behind(), Some((id, page)));
    let shown = PageShown::in_window(&editor, id).unwrap();
    assert!(shown.name == NAME && shown.security == PageSecurity::NotSecure);
}

/// A failed run is said in a page's header too, and not how long one goes on. The page's words and
/// its site give way for it, and only whether the page is secure outlasts it (ADR 0361).
#[test]
fn a_run_s_failure_outlasts_all_but_whether_the_page_is_secure() {
    let line = line();
    let mut editor = editor(&line, 20);
    editor.set_session_marks(SESSIONS);
    editor.set_wait_sign(WaitSign::new("fix", "plan", 2));
    let root = std::path::Path::new("/w/a");
    let run = editor.begin_run(root, root, "make", false);
    editor.set_run_state(
        run,
        Some(RunState::Goes {
            seconds: 42,
            quiet: 0,
        }),
    );
    let goes = status_of(&editor);
    assert!(!said(&goes, &line, 200).contains("run"));
    editor.set_run_state(run, Some(RunState::Failed { errors: 3 }));
    let failed = status_of(&editor);
    let wide = laid(&failed, &line, 200);
    let shown = wide.spans.iter().find(|span| span.text == "✗ 3 errors");
    assert_eq!(shown.map(|span| span.face), Some(Face::EchoError));
    assert_eq!(said(&failed, &line, 24), "not secure ✗ 3 errors");
    assert_eq!(said(&failed, &line, 14), "not secure");
    for columns in 24..=200 {
        let said = said(&failed, &line, columns);
        assert!(said.contains("not secure"), "{columns}: {said}");
        assert!(said.contains("✗ 3 errors"), "{columns}: {said}");
        assert!(
            said.contains("docs.example.com") || !said.contains("/a/b"),
            "{columns}"
        );
    }
}
