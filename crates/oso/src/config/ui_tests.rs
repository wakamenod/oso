//! The tests of `[ui]` in [`parse`](super::parse): `marks`' two values, and what is reported of
//! a bad one (ADR 0231); `unfocused_translucency`'s range (ADR 0257) and `inactive_dim`'s
//! (ADR 0298), `pane_cards`' switch and `pane_gap`'s points; `font_size`'s and `line_height`'s
//! ranges (ADR 0324); `font`'s family or families (ADR 0337); `window_line`'s two values
//! (ADR 0300); `messages`' two (ADR 0301).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use oso_core::frame::WindowLine;

use super::Ui;
use super::tests::{Fixture, messages};

#[test]
fn ui_marks_are_images_or_text() {
    let f = Fixture::new();
    let loaded = f.parse("[ui]\nmarks = \"text\"\n");
    assert!(loaded.problems.is_empty());
    assert_eq!(
        loaded.settings.ui,
        Ui {
            marks: Some(false),
            ..Ui::default()
        }
    );
    let loaded = f.parse("[ui]\nmarks = \"images\"\n");
    assert_eq!(
        loaded.settings.ui,
        Ui {
            marks: Some(true),
            ..Ui::default()
        }
    );
    let loaded = f.parse("[ui]\nmarks = \"icons\"\nsize = 2\n");
    assert_eq!(
        messages(&loaded),
        [
            r#"2:9: [ui] marks takes "images" or "text", not "icons""#,
            r#"3:1: unknown name "size" in [ui], skipped"#,
        ]
    );
    assert_eq!(loaded.settings.ui, Ui::default());
}

/// `[ui] unfocused_translucency` as parsed from `value`, with the problems reported.
fn translucency(value: &str) -> (Option<u8>, Vec<String>) {
    let f = Fixture::new();
    let loaded = f.parse(&format!("[ui]\nunfocused_translucency = {value}\n"));
    (loaded.settings.ui.unfocused_translucency, messages(&loaded))
}

#[test]
fn ui_unfocused_translucency_is_absent_by_default() {
    let f = Fixture::new();
    assert_eq!(f.parse("[ui]\n").settings.ui.unfocused_translucency, None);
}

#[test]
fn ui_unfocused_translucency_takes_numbers_from_0_to_0_9() {
    let none: Vec<String> = Vec::new();
    assert_eq!(translucency("0.0"), (Some(0), none.clone()));
    assert_eq!(translucency("0.4"), (Some(40), none.clone()));
    assert_eq!(translucency("0.9"), (Some(90), none.clone()));
    // A whole number is a number too.
    assert_eq!(translucency("0"), (Some(0), none));
}

#[test]
fn ui_unfocused_translucency_out_of_range_is_reported_and_clamped() {
    assert_eq!(
        translucency("-0.1"),
        (
            Some(0),
            vec![
                "2:26: [ui] unfocused_translucency takes a number from 0 to 0.9, not -0.1; clamped"
                    .to_owned()
            ]
        )
    );
    assert_eq!(
        translucency("1.5"),
        (
            Some(90),
            vec![
                "2:26: [ui] unfocused_translucency takes a number from 0 to 0.9, not 1.5; clamped"
                    .to_owned()
            ]
        )
    );
}

#[test]
fn ui_unfocused_translucency_of_another_type_is_reported_and_ignored() {
    assert_eq!(
        translucency("\"x\""),
        (
            None,
            vec![
                "2:26: [ui] unfocused_translucency takes a number from 0 to 0.9, not a string"
                    .to_owned()
            ]
        )
    );
    let (value, problems) = translucency("nan");
    assert_eq!(value, None);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

/// `[ui] inactive_dim` as parsed from `value`, with the problems reported.
fn inactive_dim(value: &str) -> (Option<u8>, Vec<String>) {
    let f = Fixture::new();
    let loaded = f.parse(&format!("[ui]\ninactive_dim = {value}\n"));
    (loaded.settings.ui.inactive_dim, messages(&loaded))
}

#[test]
fn ui_inactive_dim_takes_numbers_from_0_to_0_3() {
    let none: Vec<String> = Vec::new();
    assert_eq!(inactive_dim("0"), (Some(0), none.clone()));
    assert_eq!(inactive_dim("0.12"), (Some(12), none.clone()));
    assert_eq!(inactive_dim("0.3"), (Some(30), none));
    let f = Fixture::new();
    assert_eq!(f.parse("[ui]\n").settings.ui.inactive_dim, None);
}

#[test]
fn ui_inactive_dim_out_of_range_is_clamped_and_another_type_ignored() {
    assert_eq!(
        inactive_dim("0.5"),
        (
            Some(30),
            vec![
                "2:16: [ui] inactive_dim takes a number from 0 to 0.3, not 0.5; clamped".to_owned()
            ]
        )
    );
    assert_eq!(
        inactive_dim("true"),
        (
            None,
            vec![
                "2:16: [ui] inactive_dim takes a number from 0 to 0.3, not true or false"
                    .to_owned()
            ]
        )
    );
}

#[test]
fn ui_pane_cards_takes_true_or_false() {
    let f = Fixture::new();
    assert_eq!(f.parse("[ui]\n").settings.ui.pane_cards, None);
    let off = f.parse("[ui]\npane_cards = false\n");
    assert_eq!(off.settings.ui.pane_cards, Some(false));
    let bad = f.parse("[ui]\npane_cards = \"yes\"\n");
    assert_eq!(bad.settings.ui.pane_cards, None);
    assert_eq!(
        messages(&bad),
        ["2:14: [ui] pane_cards takes true or false, not a string"]
    );
}

#[test]
fn ui_pane_gap_takes_whole_points_from_0_to_16() {
    let f = Fixture::new();
    assert_eq!(f.parse("[ui]\n").settings.ui.pane_gap, None);
    let gap = f.parse("[ui]\npane_gap = 10\n");
    assert_eq!(gap.settings.ui.pane_gap, Some(10));
    for (bad, what) in [("17", "17"), ("1.5", "a number")] {
        let parsed = f.parse(&format!("[ui]\npane_gap = {bad}\n"));
        assert_eq!(parsed.settings.ui.pane_gap, None, "{bad}");
        assert_eq!(
            messages(&parsed),
            [format!(
                "2:12: [ui] pane_gap takes a whole number of points from 0 to 16, not {what}"
            )]
        );
    }
}

#[test]
fn ui_window_line_is_header_or_modeline() {
    let f = Fixture::new();
    let line = |text: &str| f.parse(text).settings.ui.window_line;
    assert_eq!(line("[ui]\n"), None);
    assert_eq!(
        line("[ui]\nwindow_line = \"header\"\n"),
        Some(WindowLine::Header)
    );
    assert_eq!(
        line("[ui]\nwindow_line = \"modeline\"\n"),
        Some(WindowLine::Modeline)
    );
    let bad = f.parse("[ui]\nwindow_line = \"top\"\n");
    assert_eq!(bad.settings.ui.window_line, None);
    assert_eq!(
        messages(&bad),
        [r#"2:15: [ui] window_line takes "header" or "modeline", not "top""#]
    );
}

#[test]
fn ui_messages_are_echo_or_toast() {
    let f = Fixture::new();
    let toasts = |text: &str| f.parse(text).settings.ui.toasts;
    assert_eq!(toasts("[ui]\n"), None);
    assert_eq!(toasts("[ui]\nmessages = \"echo\"\n"), Some(false));
    assert_eq!(toasts("[ui]\nmessages = \"toast\"\n"), Some(true));
    let bad = f.parse("[ui]\nmessages = \"popup\"\n");
    assert_eq!(bad.settings.ui.toasts, None);
    assert_eq!(
        messages(&bad),
        [r#"2:12: [ui] messages takes "echo" or "toast", not "popup""#]
    );
}

/// `[ui] font_size` and `line_height` as parsed from `lines`, with the problems reported.
fn font(lines: &str) -> (Option<u16>, Option<u16>, Vec<String>) {
    let loaded = Fixture::new().parse(&format!("[ui]\n{lines}\n"));
    let ui = &loaded.settings.ui;
    (ui.font_size, ui.line_height, messages(&loaded))
}

#[test]
fn ui_font_size_and_line_height_take_numbers_in_their_ranges() {
    let none: Vec<String> = Vec::new();
    assert_eq!(font(""), (None, None, none.clone()));
    for (lines, size, line_height) in [
        ("font_size = 8\nline_height = 1", 80, 100),
        ("font_size = 15\nline_height = 1.3", 150, 130),
        ("font_size = 13.5\nline_height = 1.25", 135, 125),
        // To the nearest tenth of a point, and hundredth.
        ("font_size = 13.46\nline_height = 1.333", 135, 133),
        ("font_size = 32.0\nline_height = 2.0", 320, 200),
    ] {
        assert_eq!(
            font(lines),
            (Some(size), Some(line_height), none.clone()),
            "{lines}"
        );
    }
}

#[test]
fn ui_font_size_and_line_height_out_of_range_are_clamped_and_another_type_ignored() {
    assert_eq!(
        font("font_size = 7.9\nline_height = 2.5"),
        (
            Some(80),
            Some(200),
            vec![
                "2:13: [ui] font_size takes a number from 8 to 32, not 7.9; clamped".to_owned(),
                "3:15: [ui] line_height takes a number from 1 to 2, not 2.5; clamped".to_owned(),
            ]
        )
    );
    let (size, line_height, problems) = font("font_size = 400\nline_height = -1");
    assert_eq!((size, line_height), (Some(320), Some(100)));
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(
        font("font_size = \"15\"\nline_height = true"),
        (
            None,
            None,
            vec![
                "2:13: [ui] font_size takes a number from 8 to 32, not a string".to_owned(),
                "3:15: [ui] line_height takes a number from 1 to 2, not true or false".to_owned(),
            ]
        )
    );
}

/// `[ui] font` as parsed from `value`, with the problems reported.
fn families_of(value: &str) -> (Option<Vec<String>>, Vec<String>) {
    let f = Fixture::new();
    let loaded = f.parse(&format!("[ui]\nfont = {value}\n"));
    (loaded.settings.ui.font.clone(), messages(&loaded))
}

#[test]
fn ui_font_takes_a_family_or_a_list_tried_in_order() {
    let none: Vec<String> = Vec::new();
    let names = |names: &[&str]| Some(names.iter().map(|&name| name.to_owned()).collect());
    let f = Fixture::new();
    assert_eq!(f.parse("[ui]\n").settings.ui.font, None, "the defaults");
    assert_eq!(
        families_of(r#""Go Mono Square UD""#),
        (names(&["Go Mono Square UD"]), none.clone())
    );
    assert_eq!(
        families_of(r#"[" Monaco ", "Menlo"]"#),
        (names(&["Monaco", "Menlo"]), none)
    );
}

#[test]
fn ui_font_reports_what_is_no_name_and_keeps_the_rest() {
    let (got, said) = families_of(r#"["Monaco", 12, "", ["Menlo"]]"#);
    assert_eq!(got, Some(vec!["Monaco".to_owned()]));
    assert_eq!(
        said,
        [
            "2:19: [ui] font takes a font family's name, or a list of them, not a number",
            r#"2:23: [ui] font takes a font family's name, or a list of them, not """#,
            "2:27: [ui] font takes a font family's name, or a list of them, not a list",
        ]
    );
    let (got, said) = families_of("true");
    assert_eq!(got, None);
    assert_eq!(
        said,
        ["2:8: [ui] font takes a font family's name, or a list of them, not true or false"]
    );
    assert_eq!(
        families_of("[]"),
        (None, Vec::new()),
        "an empty list is the defaults"
    );
}

#[test]
fn ui_font_takes_at_most_16_families() {
    let names: Vec<String> = (0..18).map(|i| format!(r#""F{i}""#)).collect();
    let (got, said) = families_of(&format!("[{}]", names.join(", ")));
    assert_eq!(got.map(|names| names.len()), Some(16));
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].ends_with("[ui] font takes at most 16 families; left out"));
}

#[test]
fn ui_ligatures_are_on_or_off() {
    let f = Fixture::new();
    let ligatures = |text: &str| f.parse(text).settings.ui.ligatures;
    assert_eq!(ligatures("[ui]\n"), None);
    assert_eq!(ligatures("[ui]\nligatures = true\n"), Some(true));
    assert_eq!(ligatures("[ui]\nligatures = false\n"), Some(false));
    let bad = f.parse("[ui]\nligatures = \"off\"\n");
    assert_eq!(bad.settings.ui.ligatures, None);
    assert_eq!(
        messages(&bad),
        ["2:13: [ui] ligatures takes true or false, not a string"]
    );
}

#[test]
fn ui_motion_is_on_or_off() {
    let f = Fixture::new();
    let motion = |text: &str| f.parse(text).settings.ui.motion;
    assert_eq!(motion("[ui]\n"), None);
    assert_eq!(motion("[ui]\nmotion = false\n"), Some(false));
    let bad = f.parse("[ui]\nmotion = 120\n");
    assert_eq!(bad.settings.ui.motion, None);
    assert_eq!(
        messages(&bad),
        ["2:10: [ui] motion takes true or false, not a number"]
    );
}
