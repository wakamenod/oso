//! How a question quotes a name, branch or path (ADR 0121, "Questions show CJK as it is"):
//! what shows as written, what shows as an escape, and how a long field is cut.
//!
//! Must not depend on: the app or threads; quoting is a plain function over text.

use super::super::{quoted, quoted_within};

/// Invisible and look-alike characters show as escapes, and a long path keeps its end.
#[test]
fn a_question_shows_what_no_eye_would_see_and_the_end_of_a_long_path() {
    for hidden in [
        "main\u{200b}",
        "m\u{430}in",
        "a\u{feff}",
        "a\u{a0}b",
        "\u{201d}x",
    ] {
        let shown = quoted(hidden);
        assert!(shown.is_ascii(), "{shown}");
        assert!(shown.contains("\\u{"), "{shown}");
    }
    let long = format!("/{}/.claude/worktrees/the-one", "deep/".repeat(40));
    let shown = quoted(&long);
    assert!(shown.ends_with("the-one\""), "{shown}");
    assert!(shown.chars().count() <= 82, "{shown}");
}

/// Japanese, Chinese and Korean names show as they are written, beside ASCII and halfwidth
/// katakana; what looks like ASCII or a blank, or joins the character before it, still shows as
/// an escape.
#[test]
fn a_question_shows_cjk_names_as_they_are_written() {
    for name in [
        "日本語の課題",
        "jp-日本語メモ.txt",
        "カタカナ・ひらがな「漢字」、〜",
        "ﾊﾝｶｸ",
        "修正-v2",
        "中文",
        "한국어",
        "𠮷野家",
    ] {
        assert_eq!(quoted(name), format!("\"{name}\""));
    }
    for (hidden, escape) in [
        // Fullwidth ASCII, the ideographic space and the half fill space.
        ("ｍａｉｎ", "\\u{ff4d}"),
        ("a\u{3000}b", "\\u{3000}"),
        ("a\u{303f}b", "\\u{303f}"),
        // A combining voiced mark and a tone mark, which join the character before them.
        ("か\u{3099}", "\\u{3099}"),
        ("語\u{302a}", "\\u{302a}"),
        // A compatibility ideograph, the same as U+8C48.
        ("\u{f900}", "\\u{f900}"),
        // An emoji, and a variation selector after a kanji.
        ("🙂", "\\u{1f642}"),
        ("葛\u{e0100}", "\\u{e0100}"),
    ] {
        let shown = quoted(hidden);
        assert!(shown.contains(escape), "{shown}");
    }
}

/// A long name is cut to its cells, counting a wide character as two and an escape as its
/// length, never through a character or an escape, and keeps its end.
#[test]
fn a_long_cjk_name_is_cut_to_its_cells_and_keeps_its_end() {
    use oso_core::minibuffer::cells_of;
    let long = format!("/作業/{}/日本語メモ.txt", "深い階層/".repeat(30));
    let shown = quoted(&long);
    assert!(shown.ends_with("/日本語メモ.txt\""), "{shown}");
    assert!(shown.starts_with("\"/作業/"), "{shown}");
    assert!(shown.contains('…'), "{shown}");
    // The field and its two quotes.
    assert!(
        cells_of(&shown) <= 82,
        "{} cells: {shown}",
        cells_of(&shown)
    );
    let escapes = format!("a{}b", "\u{200b}".repeat(40));
    let shown = quoted(&escapes);
    let inner = &shown[1..shown.len() - 1];
    let pieces = inner.replace('…', "");
    assert!(
        pieces
            .trim_start_matches('a')
            .trim_end_matches('b')
            .split("\\u{200b}")
            .all(str::is_empty),
        "an escape was cut: {shown}"
    );
    assert!(cells_of(&shown) <= 82, "{shown}");
    // Within a field no shorter than it, a name is whole.
    let name = "日本語の課題".repeat(20);
    assert_eq!(quoted_within(&name, usize::MAX), format!("\"{name}\""));
}
