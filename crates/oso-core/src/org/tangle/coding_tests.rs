//! The coding a tangled target is written in and its bytes: the names and where Emacs finds
//! them, what is refused, and each encoder against bytes `emacs -Q` wrote. Golden fixtures
//! check whole files; `differential_tests` checks every code point against Emacs's tables.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::path::Path;

use super::coding::{Charset, Coding, Detector, Eol, encode};

/// The coding of a target `t.txt` with `text`.
fn coding_of(text: &str) -> Option<Coding> {
    Detector::new().coding(Path::new("/w/t.txt"), text)
}

fn coding(charset: Charset, eol: Eol) -> Option<Coding> {
    Some(Coding { charset, eol })
}

/// `text` written as Emacs would write the target `t.txt`.
fn written(text: &str) -> Option<Vec<u8>> {
    encode(text, coding_of(text)?)
}

/// Lines that end the last 3,072 characters' look-back, so a Local Variables block is not in
/// a short text's head.
fn after(body: &str) -> String {
    format!("{}{body}", "line\n".repeat(10))
}

#[test]
fn names_are_emacs_s_with_their_line_ends() {
    use Charset::*;
    use Eol::*;
    let cases = [
        ("utf-8", coding(Utf8, Lf)),
        ("mule-utf-8-dos", coding(Utf8, CrLf)),
        ("cp65001-mac", coding(Utf8, Cr)),
        ("utf-8-with-signature-unix", coding(Utf8Signature, Lf)),
        ("iso-latin-1", coding(Latin1, Lf)),
        ("iso-8859-1-dos", coding(Latin1, CrLf)),
        ("japanese-iso-8bit", coding(EucJp, Lf)),
        ("euc-japan-1990-mac", coding(EucJp, Cr)),
        ("sjis-dos", coding(ShiftJis, CrLf)),
        ("japanese-shift-jis", coding(ShiftJis, Lf)),
        ("japanese-cp932", coding(Cp932, Lf)),
        ("junet-unix", coding(Iso2022Jp, Lf)),
        // Case counts in a `-*-` line, as Emacs interns the name as written.
        ("EUC-JP", None),
        ("Utf-8", None),
        ("euc-jp!", None),
        ("utf-16", None),
        ("windows-1252", None),
        ("euc-jp-crlf", None),
    ];
    for (name, expected) in cases {
        assert_eq!(
            coding_of(&format!("# -*- coding: {name} -*-\nx")),
            expected,
            "{name}"
        );
    }
}

#[test]
fn the_cookie_is_read_where_emacs_reads_it() {
    let euc = coding(Charset::EucJp, Eol::Lf);
    let cases = [
        ("# -*- coding: euc-jp -*-\nx", euc),
        ("# -*- Coding:euc-jp -*-\nx", euc),
        ("-*-coding:euc-jp-*-\nx", euc),
        ("# -*- mode: text; coding: euc-jp; -*-\nx", euc),
        ("#!/bin/sh\n# -*- coding: euc-jp -*-\nx", euc),
        ("#!/bin/sh -*- coding: euc-jp -*-\nx", euc),
        ("'\\\" t\n.\\\" -*- coding: euc-jp -*-\nx", euc),
        // Emacs's pattern takes the last one after a `;`.
        ("# -*- coding: utf-8; coding: euc-jp -*-\nx", euc),
        // And any key that ends in `coding`.
        ("# -*- mycoding: euc-jp -*-\nx", euc),
        ("x\n# -*- coding: euc-jp -*-\n", Some(Coding::UTF8)),
        (
            "x\n#!/bin/sh\n# -*- coding: euc-jp -*-\n",
            Some(Coding::UTF8),
        ),
        ("# -*- mode: text -*-\nx", Some(Coding::UTF8)),
        ("# -*- coding: euc-jp\nx", Some(Coding::UTF8)),
    ];
    for (text, expected) in cases {
        assert_eq!(coding_of(text), expected, "{text:?}");
    }
    // Past the first 1,024 characters, Emacs's reading depends on more than this checks.
    let far = format!("# {} -*- coding: euc-jp -*-\nx", "x".repeat(1100));
    assert_eq!(coding_of(&far), None);
    let near = format!("# {} -*- coding: euc-jp -*-\nx", "あ".repeat(900));
    assert_eq!(coding_of(&near), euc);
}

#[test]
fn a_local_variables_block_is_read_as_emacs_reads_it() {
    let euc = coding(Charset::EucJp, Eol::Lf);
    let sjis = coding(Charset::ShiftJis, Eol::Lf);
    let cases = [
        ("# Local Variables:\n# coding: euc-jp\n# End:\n", euc),
        ("# Local Variables:\n# Coding: euc-jp\n# End:\n", euc),
        (
            "/* Local Variables: */\n/* coding: shift_jis */\n/* End: */\n",
            sjis,
        ),
        ("# local variables:\n# coding: euc-jp\n# end:\n", euc),
        // Emacs reads the block only when `coding:` is in the tail.
        (
            "# Local Variables:\n# coding : euc-jp\n# End:\n",
            Some(Coding::UTF8),
        ),
        (
            "# Local Variables:\n# mode: text\n# End:\n# coding: euc-jp\n",
            Some(Coding::UTF8),
        ),
        // Another prefix is not the block's.
        (
            "# Local Variables:\n;; coding: euc-jp\n# End:\n",
            Some(Coding::UTF8),
        ),
        ("# Local Variables:\n# coding: EUC-JP\n# End:\n", None),
        (
            "# Local Variables:\n# coding: euc-jp\n# unibyte: t\n# End:\n",
            None,
        ),
    ];
    for (block, expected) in cases {
        assert_eq!(coding_of(&after(block)), expected, "{block:?}");
    }
    // Emacs counts characters: 2,000 multibyte ones after the block still leave it in.
    let block = "# Local Variables:\n# coding: euc-jp\n# End:\n";
    assert_eq!(
        coding_of(&after(&format!("{block}{}", "い".repeat(2000)))),
        euc
    );
    assert_eq!(
        coding_of(&after(&format!("{block}{}", "い".repeat(3500)))),
        Some(Coding::UTF8)
    );
    // The `-*-` line wins.
    let both = format!("# -*- coding: cp932 -*-\n{}", after(block));
    assert_eq!(coding_of(&both), coding(Charset::Cp932, Eol::Lf));
}

#[test]
fn xml_and_html_are_read_as_emacs_reads_them() {
    use Charset::*;
    let cases = [
        (
            "<?xml version=\"1.0\" encoding=\"euc-jp\"?>\n<a/>",
            coding(EucJp, Eol::Lf),
        ),
        (
            "<?XML version=\"1.0\" encoding=\"EUC-JP\"?>\n<a/>",
            coding(EucJp, Eol::Lf),
        ),
        (
            "  \n<?xml version='1.0' encoding='ISO-8859-1'?>\n<a/>",
            coding(Latin1, Eol::Lf),
        ),
        (
            "<?xml version=\"1.0\" encoding=\"cp932\"?>\n<a/>",
            coding(Cp932, Eol::Lf),
        ),
        // A UTF-8 name keeps a new file's own UTF-8 with LF.
        (
            "<?xml version=\"1.0\" encoding=\"utf-8-dos\"?>\n<a/>",
            Some(Coding::UTF8),
        ),
        ("<?xml version=\"1.0\"?>\n<a/>", Some(Coding::UTF8)),
        // Emacs 32 drops a Shift_JIS name through an error in its own check.
        ("<?xml version=\"1.0\" encoding=\"shift_jis\"?>\n<a/>", None),
        (
            "<?xml version=\"1.0\" encoding=\"windows-31j\"?>\n<a/>",
            None,
        ),
        // Without an encoding, Emacs guesses from the bytes.
        ("<?xml version=\"1.0\"?>\n\u{1b}$B", None),
        (
            "<html><head><meta charset=\"euc-jp\"></head>x</html>",
            coding(EucJp, Eol::Lf),
        ),
        (
            "<!DOCTYPE html>\n<html><meta charset=latin-1>",
            coding(Latin1, Eol::Lf),
        ),
        (
            "<html><meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-2022-jp\">",
            coding(Iso2022Jp, Eol::Lf),
        ),
        ("<html><meta charset=\"UTF-8\">", Some(Coding::UTF8)),
        ("<html><meta charset=\"sjis\">", None),
        ("<p><meta charset=\"euc-jp\">", Some(Coding::UTF8)),
        (
            "<html><head></head><meta charset=\"euc-jp\">",
            Some(Coding::UTF8),
        ),
        // A `charset=` this does not read is refused, whether Emacs reads it or not.
        ("<html><meta  name=x charset=\"euc-jp\">", None),
        ("<html><meta charſet=\"euc-jp\">", None),
    ];
    for (text, expected) in cases {
        assert_eq!(coding_of(text), expected, "{text:?}");
    }
    // Only in the first ten lines, without `</head>`.
    let late = format!("<html>\n{}<meta charset=\"euc-jp\">", "\n".repeat(10));
    assert_eq!(coding_of(&late), Some(Coding::UTF8));
    // The `-*-` line wins over XML, and XML over HTML.
    let cookie = "# -*- coding: euc-jp -*-\n<?xml version=\"1.0\" encoding=\"cp932\"?>";
    assert_eq!(coding_of(cookie), coding(EucJp, Eol::Lf));
}

#[test]
fn other_starts_and_names_are_refused() {
    let cases = [
        "\u{feff}x",
        ";ELC   x",
        "# -*- coding: euc-jp; unibyte: t -*-\nx",
        "# -*- codıng: euc-jp -*-\nx",
        "<?xml version=\"1.0\" encodİng=\"euc-jp\"?>",
    ];
    for text in cases {
        assert_eq!(coding_of(text), None, "{text:?}");
    }
    let detector = Detector::new();
    let cookie = "# -*- coding: euc-jp -*-\nx";
    for name in [
        "/w/a.png",
        "/w/a.TAR",
        "/w/RMAIL",
        "/w/.editorconfig",
        "/w/#a#",
    ] {
        // Emacs writes these by their names alone.
        assert_eq!(detector.coding(Path::new(name), cookie), None, "{name}");
        assert_eq!(
            detector.coding(Path::new(name), "x"),
            Some(Coding::UTF8),
            "{name}"
        );
    }
}

#[test]
fn encoders_give_emacs_s_bytes() {
    let cases: [(&str, &[u8]); 9] = [
        (
            "# -*- coding: euc-jp -*-\nあ ｱ\n",
            b"# -*- coding: euc-jp -*-\n\xa4\xa2 \x8e\xb1\n",
        ),
        (
            "# -*- coding: sjis -*-\n日本\n",
            b"# -*- coding: sjis -*-\n\x93\xfa\x96{\n",
        ),
        (
            "# -*- coding: cp932 -*-\n①\n",
            b"# -*- coding: cp932 -*-\n\x87@\n",
        ),
        (
            "-*-coding:iso-2022-jp-*-\nあ い\nab漢字\n",
            b"-*-coding:iso-2022-jp-*-\n\x1b$B$\"\x1b(B \x1b$B$$\x1b(B\nab\x1b$B4A;z\x1b(B\n",
        ),
        ("-*-coding:latin-1-*-\né\n", b"-*-coding:latin-1-*-\n\xe9\n"),
        (
            "-*-coding:euc-jp-dos-*-\nあ\n",
            b"-*-coding:euc-jp-dos-*-\r\n\xa4\xa2\r\n",
        ),
        (
            "-*-coding:sjis-mac-*-\nあ\n",
            b"-*-coding:sjis-mac-*-\r\x82\xa0\r",
        ),
        (
            "-*-coding:utf-8-with-signature-*-\n",
            b"\xef\xbb\xbf-*-coding:utf-8-with-signature-*-\n",
        ),
        (
            "-*-coding:utf-8-dos-*-\nあ\n",
            b"-*-coding:utf-8-dos-*-\r\n\xe3\x81\x82\r\n",
        ),
    ];
    for (text, bytes) in cases {
        assert_eq!(written(text).as_deref(), Some(bytes), "{text:?}");
    }
}

#[test]
fn characters_emacs_would_write_otherwise_are_refused() {
    let cases = [
        // Not in the coding at all.
        ("euc-jp", "😀"),
        ("latin-1", "あ"),
        ("iso-2022-jp", "\u{1b}"),
        // Emacs writes these as other bytes, or asks.
        ("euc-jp", "①"),
        ("sjis", "①"),
        ("iso-2022-jp", "①"),
        ("euc-jp", "髙"),
        ("sjis", "～"),
        ("euc-jp", "¥"),
        ("iso-2022-jp", "a¥b"),
        ("iso-2022-jp", "ｱ"),
        ("cp932", "\u{2212}"),
        ("sjis", "\u{80}"),
        // Emacs writes these through JIS X 0212 or the user-defined area.
        ("euc-jp", "é"),
        ("cp932", "\u{e000}"),
    ];
    for (name, body) in cases {
        let text = format!("-*-coding:{name}-*-\n{body}\n");
        assert_eq!(written(&text), None, "{name} {body:?}");
    }
}
