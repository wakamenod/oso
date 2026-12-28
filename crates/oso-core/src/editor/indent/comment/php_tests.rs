//! Tests of the comment commands in a PHP file (ADR 0366): each line by what is on it.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::super::tests::LIMIT;
use super::CommentAct;
use super::tests::{marked, shown_in, text};
use crate::buffer::Mode;

/// A region is commented to `after`, and comes back by the same key.
#[test]
fn a_region_across_the_tags_leaves_the_php_whole() {
    for (before, after) in [
        // A piece of PHP with its tags.
        ("<?php\nf();\n?>", "<?php\n// f();\n?>"),
        (
            "  <?php\n  f();\n    g();\n  ?>\n",
            "  <?php\n  // f();\n  //   g();\n  ?>\n",
        ),
        // Code on the tag's line, whatever is before the tag.
        ("<?php f();\ng(); ?>", "<?php // f();\n// g(); ?>"),
        (
            "<p><?PHP\tif ($a) {\n}\n?>",
            "<p><?PHP\t// if ($a) {\n// }\n?>",
        ),
        ("<?= $a ?><? f();\n?>", "<?= $a ?><? // f();\n?>"),
        // The HTML around it, and tags whole on their line.
        (
            "<b/>\n<?php if ($a): ?>\n  <i><?= $b ?></i>\n<?php endif; ?>\n<?php\nf();\n?>\n<b/>\n",
            "<!-- <b/> -->\n<!-- <?php if ($a): ?> -->\n<!--   <i><?= $b ?></i> -->\n<!-- <?php endif; ?> -->\n\
             <?php\n// f();\n?>\n<!-- <b/> -->\n",
        ),
        // From PHP on to HTML.
        ("<?php f(); ?>", "<!-- <?php f(); ?> -->"),
        (
            "<?xml version=\"1.0\"?>\n<a/>",
            "<!-- <?xml version=\"1.0\"?> -->\n<!-- <a/> -->",
        ),
    ] {
        let all = format!("[{before}|");
        let (mut editor, id) = shown_in(Mode::Php, &all, true);
        editor.comment_dwim(LIMIT).unwrap();
        assert_eq!(text(&editor, id), after);
        editor.comment_region(CommentAct::Toggle, LIMIT).unwrap();
        assert_eq!(text(&editor, id), before);
    }
    let (mut editor, id) = shown_in(Mode::Php, "<?php\n[f();\n?>\n<b/>|", true);
    editor.comment_dwim(LIMIT).unwrap();
    assert_eq!(text(&editor, id), "<?php\n// f();\n?>\n<!-- <b/> -->");
}

/// A `?>` ends PHP's `//` too, so the HTML after it is the page's still; and what a heredoc holds takes the
/// `//` into its text, as in every mode.
#[test]
fn a_line_that_ends_the_php_and_a_line_of_text() {
    for (before, after) in [
        ("<?php\n[f(); ?>|", "<?php\n// f(); ?>"),
        ("<?php\n[f(); ?> <b>|", "<?php\n// f(); ?> <b>"),
        ("<?php\n[?> <b>|", "<?php\n?> <b>"),
        // One that also opens or closes another piece: a single `//`, so the other call still runs.
        ("[<?php f(); ?> <?php g();|", "<?php f(); ?> <?php // g();"),
        (
            "<?php\n[f(); ?> <?php g();|",
            "<?php\n// f(); ?> <?php g();",
        ),
        (
            "<?php\n[$a = <<<E\n  b\nE;|",
            "<?php\n// $a = <<<E\n//   b\n// E;",
        ),
        // One written by hand in another way is code like any other.
        (
            "<?php\n[# f();\n/* g(); */|",
            "<?php\n// # f();\n// /* g(); */",
        ),
    ] {
        let (mut editor, id) = shown_in(Mode::Php, before, true);
        editor.comment_dwim(LIMIT).unwrap();
        assert_eq!(text(&editor, id), after);
        editor.comment_region(CommentAct::Uncomment, LIMIT).unwrap();
        assert_eq!(text(&editor, id), before.replace(['[', '|'], ""));
    }
}

/// Two reads a line stay within one command's budget.
#[test]
fn a_long_region_is_commented_whole() {
    let line = "$a = $b ? 1 : 2;\n";
    let (mut editor, id) = shown_in(
        Mode::Php,
        &format!("[<?php\n{}|", line.repeat(30_000)),
        true,
    );
    editor.comment_dwim(LIMIT).unwrap();
    assert!(text(&editor, id) == format!("<?php\n{}", format!("// {line}").repeat(30_000)));
}

const PIECES: [&str; 26] = [
    "\n", "\n", "\r\n", "\n\t", "\n   ", "\n \t ", " ", "<?php", "<?php ", "<?PHP\n", "<?=", "<?",
    "<?xml", "?>", "?", ">", "<b>", "f();", "//", "// ", "#", "/* */", "<!-- ", " -->", "<<<E\n",
    "\u{e9}",
];

proptest! {
    /// Whatever a file holds, to comment it and to uncomment it gives the same bytes.
    #[test]
    fn there_and_back_is_the_same(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 1..40)) {
        let before = pieces.concat();
        let (mut editor, id) = shown_in(Mode::Php, &format!("[{before}|"), true);
        editor.comment_region(CommentAct::Comment, LIMIT).unwrap();
        editor.comment_region(CommentAct::Uncomment, LIMIT).unwrap();
        prop_assert_eq!(text(&editor, id), before);
    }
}

/// A tag alone holds nothing to comment out, and an open `<?=` needs its value.
#[test]
fn a_tag_alone_stays() {
    for before in [
        "<?php|",
        "<p> <?php|\nf();\n?>",
        "<?php\n?>|\n",
        "<?php\n?>|<b/>\n",
        "<?= $a|\n?>",
    ] {
        let (mut editor, id) = shown_in(Mode::Php, before, false);
        editor.comment_line(1, LIMIT).unwrap();
        assert_eq!(text(&editor, id), before.replace('|', ""), "{before}");
    }
}

/// ADR 0366: a line of HTML around PHP takes HTML's markers, and one that starts in PHP takes PHP's.
#[test]
fn a_php_files_html_comments_with_its_own_markers() {
    let all = "<p|></p>\n<?php\nf|();\n?>\n<b|/>\n";
    let (mut editor, id) = shown_in(Mode::Php, all, false);
    editor.comment_line(1, LIMIT).unwrap();
    assert_eq!(
        text(&editor, id),
        "<!-- <p></p> -->\n<?php\n// f();\n?>\n<!-- <b/> -->\n"
    );
    let commented = "<!-- <p|></p> -->\n<?php\n// f|();\n?>\n<!-- <b|/> -->\n";
    let (mut editor, id) = shown_in(Mode::Php, commented, false);
    editor.comment_line(1, LIMIT).unwrap();
    assert_eq!(text(&editor, id), all.replace('|', ""));
}

/// One after the code is in what the line ends in, so that it is a comment there.
#[test]
fn a_comment_after_php_is_php_s_and_one_after_its_end_is_html_s() {
    for (before, after) in [
        ("<?php|", "<?php // |"),
        ("<?php f();| ?>", "<?php f(); ?> <!-- | -->"),
        ("<?php\nf|();", "<?php\nf(); // |"),
        ("<?php\nf|(); ?>", "<?php\nf(); ?> <!-- | -->"),
        // The one that is there is gone to.
        ("<?php f|(); // a", "<?php f(); // |a"),
        ("<a href=\"//b\">|<?php", "<a href=\"//b\"><?php // |"),
    ] {
        let (mut editor, id) = shown_in(Mode::Php, before, false);
        editor.comment_dwim(LIMIT).unwrap();
        assert_eq!(marked(&editor, id), after, "{before}");
    }
    let (mut editor, id) = shown_in(Mode::Php, "<?php f|(); // a", false);
    editor.comment_kill(1).unwrap();
    assert_eq!(text(&editor, id), "<?php f();");
    // The `?>` is the page's, and stays.
    let (mut editor, id) = shown_in(Mode::Php, "<?php\nf|(); // a ?>", false);
    editor.comment_kill(1).unwrap();
    assert_eq!(text(&editor, id), "<?php\nf(); // a ?>");
}
