//! Tests of PHP (ADR 0366): its captures, the HTML around it, code in strings, heredocs in the
//! language their name says, its fences, and what oso's copy of tree-sitter-php changes. Its
//! definitions are in `defuns`' tests, and the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};

use super::Document;
use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use crate::language::Language;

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
    for plain in [
        "<h1 class=\"a\">",
        "$title",
        "</h1>",
        "DB\\Core",
        "ORM",
        "$c->",
    ] {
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
