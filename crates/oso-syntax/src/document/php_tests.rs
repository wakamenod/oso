//! Tests of PHP (ADR 0366): its captures, the HTML around it, code in strings, heredocs in the
//! language their name says, its fences, and what oso's copy of tree-sitter-php changes. Its
//! definitions are in `defuns`' tests, and the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use std::cell::RefCell;
use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::highlight_tests::{assert_runs, highlighted, highlighted_with, runs};
use super::lisp_lua_tests::bytes_read;
use super::tests::{LONG, apply, cases};
use super::vue_tests::{assert_follows_in, found, splices};
use super::{Document, Highlighted, Parsed, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Every byte of the first `part` of `text` is `highlight`, or plain.
#[track_caller]
fn assert_all(document: &Document, text: &str, part: &str, highlight: Option<Highlight>) {
    let at = text.find(part).expect("a part of the text");
    let classes: Vec<_> = (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect();
    assert!(
        classes.iter().all(|class| *class == highlight),
        "{part:?} as {highlight:?}: {classes:?}"
    );
}

const PHP: &str = r#"<h1 class="a"><?= $title ?></h1>
<?php
namespace DB\Core;
use App\{Model, function helper, const LIMIT};
#[ORM\Entity(table: 'users')]
final class User extends Model implements \Stringable
{
    use Loud;
    public const string KIND = 'x';
    public private(set) ?int $age = null { get => $this->age; }
    public function __construct(private readonly array $rows = []) {}
    public static function make(INT $a): static { return new self(E_ALL); }
}
enum Suit: string { case Hearts = 'H'; }
if ($a instanceof DB || $b?->size > 0x1F) { $c->run(Suit::Hearts, User::class, User::$all); }
echo "n: {$c->name()} \n"; // a comment ?>
"#;

#[test]
fn php_captures() {
    let document = highlighted(Language::Php, PHP);
    assert_runs(
        &runs(&document),
        &[
            ("h1", Function),
            ("class", Property),
            ("\"a\"", String),
            ("<?=", Keyword),
            ("<?php", Keyword),
            ("namespace", Keyword),
            ("Model", Type),
            ("helper", Function),
            ("LIMIT", Constant),
            ("#[", Macro),
            ("Entity", Macro),
            ("table", Property),
            ("'users'", String),
            ("final", Keyword),
            ("User", Type),
            ("Stringable", Type),
            ("Loud", Type),
            ("KIND", Constant),
            ("private(set)", Keyword),
            ("$age", Property),
            ("get", Function),
            ("$this", Keyword),
            ("age", Property),
            ("__construct", Function),
            ("array", Type),
            ("$rows", Property),
            ("INT", Type),
            ("static", Type),
            ("self", Type),
            ("E_ALL", Constant),
            ("Suit", Type),
            ("Hearts", Constant),
            ("instanceof", Keyword),
            ("DB", Type),
            ("size", Property),
            ("0x1F", Constant),
            ("run", Function),
            ("class", Keyword),
            ("$all", Property),
            ("\"n: ", String),
            ("name", Function),
            ("// a comment ", Comment),
            ("?>", Keyword),
        ],
    );
    for plain in ["$title", "DB\\Core", "ORM", "$c->"] {
        assert_all(&document, PHP, plain, None);
    }
}

/// A heredoc or a nowdoc named for a language has its colours; what PHP puts in it keeps PHP's.
#[test]
fn a_heredoc_has_the_colours_its_name_says() {
    let text = "<?php\n$a = <<<SQL\n  SELECT id FROM t WHERE a = {$b->id()} AND c = 'x'\n  SQL;\n\
                $c = <<<'json'\n{\"key\": true}\njson;\n$d = <<<HTML\n<p>$e</p>\nHTML;\n\
                $f = <<<TEXT\n  WHERE of $g\n  TEXT;\n$h = <<<C\nint i;\nC;\n";
    let document = highlighted(Language::Php, text);
    assert_runs(
        &runs(&document),
        &[
            ("SELECT", Keyword),
            ("WHERE", Keyword),
            ("AND", Keyword),
            ("id", Function),
            ("'x'", String),
            ("true", Constant),
        ],
    );
    for plain in [" id ", " a = ", "$b", " c = ", "$e"] {
        assert_all(&document, text, plain, None);
    }
    // A name that is no language's, and one too short to be meant as one.
    assert_all(&document, text, "  WHERE of ", Some(String));
    assert_all(&document, text, "int i;", Some(String));
}

/// Most PHP in Markdown has no `<?php`; a fence that starts with one is a file's.
#[test]
fn php_fences_with_a_tag_and_without() {
    for code in [
        "$a = f('b'); // c",
        "<?php\n$a = f('b'); // c",
        "\n<?php $a = f('b'); // c",
    ] {
        let text = format!("Text.\n\n```php\n{code}\n```\n");
        assert_runs(
            &runs(&highlighted(Language::Markdown, &text)),
            &[("f", Function), ("'b'", String), ("// c", Comment)],
        );
    }
}

/// The heredocs that 0.25.3 of the grammar took for an error over the rest of the file.
#[test]
fn a_variable_before_the_end_word_ends_no_heredoc() {
    let text = "<?php\n$a = <<<SQL\n{$b}SQL $c SQL\nSQL;\nfunction after() {}\n";
    let document = highlighted(Language::Php, text);
    assert_all(&document, text, "function", Some(Keyword));
    assert_all(&document, text, "after", Some(Function));
}

/// oso's copy reads at most 4,096 characters ahead for a `?>`, where the release reads every comment
/// that follows again after each.
#[test]
fn crafted_php_is_read_a_bounded_number_of_times() {
    const BYTES: usize = 64 << 10;
    for (start, atom) in [
        ("<?php\n$a = 1;\n", "//\n"),
        ("<?php\n$a = 1\n", "// b\n"),
        ("<?php\n$a = 1;\n", "\n"),
        ("<?php\n$a = 1;\n", "/**/\n\n"),
        ("<?php\n$a = 1;\n", "#\n"),
        ("<?php\n", "$a = <<<A\n"),
        ("<?php\n$a = \"", "{$b[\""),
        ("", "<?php ?>\n"),
    ] {
        let text = format!("{start}{}", atom.repeat(BYTES / atom.len()));
        let read = bytes_read(Language::Php, &text);
        assert!(
            read <= 2_100 * text.len(),
            "{atom:?}: {read} bytes read for {}",
            text.len()
        );
    }
}

/// A `?>` ends a statement with no `;`: after any number of comments, as the scanner is asked again
/// after each, and after as many blanks as the bound.
#[test]
fn a_closing_tag_ends_a_statement_after_comments_and_blanks() {
    let has_error = |between: &str| {
        let text = format!("<?php $a = 1{between}?>x\n");
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&Language::Php.grammar().unwrap())
            .unwrap();
        parser.parse(text, None).unwrap().root_node().has_error()
    };
    assert!(!has_error(""));
    assert!(!has_error(&" // b\n".repeat(2_000)));
    assert!(!has_error(&"\n".repeat(4_096)));
    assert!(has_error(&"\n".repeat(4_097)));
}

/// The pieces of HTML between the code are one text: a tag, an attribute's value or a comment may
/// have code in the middle.
#[test]
fn the_html_around_the_code_is_one_text() {
    let text = "<!DOCTYPE html>\n<a href=\"x<?= $url . 'q' ?>y\" id=\"b\">&amp;</a>\n<?php if ($a): ?>\n\
                <li <?= $c ?> class=\"d\">e</li>\n<!-- f <?= $g ?> h -->\n<?php endif ?>\n<p>i</p>\n";
    let document = highlighted(Language::Php, text);
    assert_runs(
        &runs(&document),
        &[
            ("<!DOCTYPE html>", Keyword),
            ("href", Property),
            ("\"x", String),
            ("'q'", String),
            ("y\"", String),
            ("id", Property),
            ("\"b\"", String),
            ("&amp;", Constant),
            ("if", Keyword),
            ("li", Function),
            ("class", Property),
            ("<!-- f ", Comment),
            (" h -->", Comment),
            ("endif", Keyword),
            ("p", Function),
        ],
    );
    for plain in ["$url . ", "$c", "$g"] {
        assert_all(&document, text, plain, None);
    }
    // With no code at all, and with nothing but code.
    let page = highlighted(Language::Php, "<p id=\"a\">b</p>\n");
    assert_runs(&runs(&page), &[("p", Function), ("id", Property)]);
    let code = highlighted(Language::Php, "<?php\n$a < $b;\n");
    assert_eq!(code.parts.as_ref().unwrap().trees().count(), 0);
}

/// A comment that is not closed takes the rest of the HTML, also where an edit ends the code further on.
#[test]
fn an_open_comment_goes_on_into_html_that_an_edit_adds() {
    let text = "<!-- a\n<?php\nb();\nd\n";
    let colours = [None, Some(Comment)];
    assert_follows_in(Language::Php, text, "b();\n", "b();\n?>\n", "d", colours);
    // What the test of random edits below found once.
    let (page, _) = EDITED.split_once("-->").unwrap();
    let text = format!("{page}->\n<?php\nfunctio");
    let (old, new) = ("<?php\nf", "<?ph ?>p\nf");
    assert_follows_in(Language::Php, &text, old, new, "functio", colours);
}

/// PHP's tree says what ends the code: a `?>` in a comment does, and one in a string or a heredoc
/// does not.
#[test]
fn a_closing_tag_in_a_string_starts_no_html() {
    let text = "<?php\n$a = '?> <b> ';\n$c = <<<X\n?> <i>\nX;\n// d ?> <u>\n<?php e();\n";
    let document = highlighted(Language::Php, text);
    assert_all(&document, text, "'?> <b> '", Some(String));
    assert_all(&document, text, "?> <i>", Some(String));
    assert_all(&document, text, "u", Some(Function));
    assert_all(&document, text, "e", Some(Function));
}

/// PHP's grammar takes them for comments, but they are the page's text.
#[test]
fn slashes_after_a_closing_tag_are_text() {
    let text = "<?php a() ?>\n// b\n<?php c() // d ?>\n// e\n";
    let document = highlighted(Language::Php, text);
    assert_all(&document, text, "// b", None);
    assert_all(&document, text, "// d ", Some(Comment));
    assert_all(&document, text, "// e", None);
}

/// Past the limit the HTML is plain, and the code is not.
#[test]
fn html_after_the_first_1000_pieces_is_plain() {
    let text = format!("{}<i>\n<?= 'a' ?>", "<b><?= 1 ?>".repeat(1_000));
    let document = highlighted(Language::Php, &text);
    let last = text.rfind("<b>").unwrap() + 1;
    assert_eq!(document.highlights().at(last), Some(Function));
    assert_all(&document, &text, "<i>", None);
    assert_all(&document, &text, "'a'", Some(String));
}

/// HTML that takes too long to parse is plain, and the code beside it keeps its colours.
#[test]
fn html_too_slow_to_parse_leaves_the_code_its_colours() {
    let text = format!("{}<?= 'a' ?>\n", "<b id=\"c\">d</b>\n".repeat(20_000));
    let mut document = Document::new(Language::Php, Rope::from(text.as_str()));
    // PHP's own parse has all its time, on a slow or loaded machine too, by a clock that stands
    // still; the HTML's then has none.
    let still = || Some(Duration::ZERO);
    let slice = Duration::from_millis(1);
    while document.tree.is_none() {
        assert_eq!(document.parse(slice, still), Parsed::Paused);
    }
    let limit = std::mem::replace(&mut document.limits.0, slice);
    while document.parse(slice, wall) == Parsed::Paused {}
    document.limits.0 = limit;
    let mut queries = Queries::new();
    let done = (0..100)
        .map(|_| document.highlight(&mut queries, &[], LONG, still))
        .find(|done| *done != Highlighted::Paused);
    assert_eq!(done, Some(Highlighted::Done));
    assert_all(&document, &text, "<b id=\"c\">", None);
    assert_all(&document, &text, "'a'", Some(String));
}

/// What an edit puts in: code and HTML that open and close, and halves of tags.
const PIECES: [&str; 20] = [
    "",
    "",
    "<?php ",
    "<?= $a ?>",
    " ?>",
    "?>\n<p id=\"b\">\n<?php\n",
    "\n",
    " c",
    "'",
    "\"",
    "<!--",
    "-->",
    "/*",
    "*/",
    "// d\n",
    "<b>",
    ">",
    "<",
    "function e() {}\n",
    "\u{e9}",
];

const EDITED: &str = "<ul class=\"f\">\n<?php foreach ($g as $h): ?>\n  <li id=\"<?= $h ?>\">\n    i\n  </li>\n\
     <?php endforeach ?>\n</ul>\n<!-- j\n<?= 'k' ?>\n-->\n<?php\nfunction l() {\n  return 'm ?>';\n}\n?>\n<p>\nn\n</p>\n";

/// Whether neither tree of `document` holds an error.
fn clean(document: &Document) -> bool {
    let html = document.parts.as_ref().expect("the parts").trees();
    let mut html = html.map(|(_, tree)| tree.expect("HTML's tree"));
    !document.tree().unwrap().root_node().has_error()
        && html.all(|tree| !tree.root_node().has_error())
}

/// Edited and painted after each batch, or in slices with edits between, a file has the colours
/// and the outline that reading it anew gives, wherever no tree holds an error.
#[test]
fn edits_give_what_reading_anew_does() {
    // Compiled once for all cases; each case still reads its texts anew.
    let queries = RefCell::new(Queries::new());
    proptest!(cases(256), |(
        batches in prop::collection::vec(
            prop::collection::vec(
                (0usize..=1000, prop::sample::select(vec![0usize, 0, 0, 1, 9, 60]), 0..PIECES.len()),
                1..3,
            ),
            1..6,
        ),
        slices in prop::collection::vec(prop::sample::select(vec![0u64, 60, 1_000_000, 1_000_000]), 6),
    )| {
        let mut queries = queries.borrow_mut();
        let mut text = Rope::from(EDITED);
        let mut document = highlighted_with(&mut queries, Language::Php, EDITED);
        let last = batches.len() - 1;
        for (at, (drawn, micros)) in batches.into_iter().zip(slices).enumerate() {
            let batch = splices(&text.to_string(), &PIECES, drawn);
            text = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &text);
            let slice = if at == last { LONG } else { Duration::from_micros(micros) };
            let done = document.highlight(&mut queries, &[], slice, wall);
            prop_assert_eq!(document.highlights().len(), text.len());
            if done != Highlighted::Done {
                continue;
            }
            let fresh = highlighted_with(&mut queries, Language::Php, &text.to_string());
            if clean(&document) && clean(&fresh) {
                prop_assert_eq!(found(&document), found(&fresh), "{}", text);
            }
        }
    });
}
