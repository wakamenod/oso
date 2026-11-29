//! Tests of Ruby (ADR 0192): its captures, the code in `#{…}`, heredocs, long heredoc words
//! (oso's copy of tree-sitter-ruby), comments, line breaks and fences. Crafted heredocs and
//! nesting are `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{Comment, Constant, Function, Keyword, Property, String, Type};
use oso_core::syntax::Splice;

use super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::tests::LONG;
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

#[test]
fn ruby_captures() {
    let text = "# a \"b\" :c 1\n\
                require \"json\"\n\
                module Shop\n  \
                  class Cart < Base\n    \
                    MAX_ITEMS = 10\n    \
                    attr_reader :items\n\n    \
                    def initialize(items = [])\n      \
                      @items = items\n      \
                      @@count = 0\n      \
                      $total = nil\n    \
                    end\n\n    \
                    def self.build(**opts) = new(opts)\n\n    \
                    private\n\n    \
                    def label?\n      \
                      return 'x' if items.empty?\n      \
                      %w[a b].join + `ls` + /a+b/.source + ?c\n      \
                      {key: :value, \"k\" => true, false => self, 2.5 => __FILE__}\n      \
                      super\n    \
                    end\n  \
                  end\n\
                end\n";
    let runs = runs(&highlighted(Language::Ruby, text));
    assert_runs(
        &runs,
        &[
            ("# a \"b\" :c 1", Comment),
            ("require", Function),
            ("\"json\"", String),
            ("module", Keyword),
            ("Shop", Type),
            ("class", Keyword),
            ("Cart", Type),
            ("Base", Type),
            ("MAX_ITEMS", Constant),
            ("10", Constant),
            ("attr_reader", Function),
            (":items", Constant),
            ("def", Keyword),
            ("initialize", Function),
            ("@items", Property),
            ("@@count", Property),
            ("0", Constant),
            ("$total", Property),
            ("nil", Constant),
            ("end", Keyword),
            ("self", Keyword),
            ("build", Function),
            ("new", Function),
            ("private", Keyword),
            ("label?", Function),
            ("return", Keyword),
            ("'x'", String),
            ("if", Keyword),
            ("empty?", Function),
            // A word array's delimiters and words, the blanks between them plain.
            ("%w[a", String),
            ("b]", String),
            ("join", Function),
            ("`ls`", String),
            ("/a+b/", String),
            ("source", Function),
            ("?c", String),
            ("key", Property),
            (":value", Constant),
            ("\"k\"", String),
            ("true", Constant),
            ("false", Constant),
            ("2.5", Constant),
            ("__FILE__", Constant),
            ("super", Keyword),
        ],
    );
    // A bare name is a variable or a call, which no locals query tells apart: plain.
    assert_plain(&runs, "opts");
}

/// Visibility is a keyword with arguments too, and `alias` names methods, a global's names
/// staying properties; `alias_method` is a call, its symbols symbols.
#[test]
fn visibility_and_aliases() {
    let text = "private_constant :MAX\nprivate def label? = 1\nmodule_function def f; end\n\
                alias_method :size, :count\nalias count length\nalias $out $stdout\n";
    let runs = runs(&highlighted(Language::Ruby, text));
    assert_runs(
        &runs,
        &[
            ("private_constant", Keyword),
            (":MAX", Constant),
            ("private", Keyword),
            ("label?", Function),
            ("module_function", Keyword),
            ("alias_method", Function),
            (":size", Constant),
            ("alias", Keyword),
            ("count", Function),
            ("length", Function),
            ("$out", Property),
            ("$stdout", Property),
        ],
    );
}

/// A string's text is a string, and the code in its `#{…}` is code; so in a heredoc, a regular
/// expression, a backtick command and a symbol.
#[test]
fn the_code_in_an_interpolation_is_code() {
    let text = "s = \"a #{f(1)} b\"\nr = /x#{Y}z/\nc = `ls #{dir(2)}`\nk = :\"q#{3}\"\n";
    let runs = runs(&highlighted(Language::Ruby, text));
    assert_runs(
        &runs,
        &[
            ("\"a ", String),
            ("f", Function),
            ("1", Constant),
            (" b\"", String),
            ("Y", Type),
            ("dir", Function),
            ("2", Constant),
            ("3", Constant),
        ],
    );
    assert!(runs.iter().all(|(run, _)| !run.contains("#{")), "{runs:?}");
}

#[test]
fn heredocs_are_strings_and_their_code_is_code() {
    let text = "a = <<~SQL\n  SELECT #{cols(1)}\n  FROM t\nSQL\nb = <<-'RAW'\n  #{not_code}\n  RAW\n\
                def after = 2\n";
    let runs = runs(&highlighted(Language::Ruby, text));
    assert_runs(
        &runs,
        &[
            ("<<~SQL", String),
            ("cols", Function),
            ("1", Constant),
            ("SQL", String),
            ("<<-'RAW'", String),
            ("def", Keyword),
            ("after", Function),
            ("2", Constant),
        ],
    );
    assert!(
        runs.iter()
            .any(|(run, h)| run.contains("#{not_code}") && *h == String),
        "{runs:?}"
    );
}

/// A heredoc with a long word ends where its word comes again, and what follows is code,
/// fresh and after edits inside the heredoc, which make the scanner read its state back (oso's
/// copy of tree-sitter-ruby, ADR 0192).
#[test]
fn a_long_heredoc_word_ends_where_it_comes_again() {
    for length in [255, 256, 300, 600, 1000, 1014] {
        let word = "W".repeat(length);
        let body = "  text #{x}\n".repeat(20);
        let text = format!("a = <<~{word}\n{body}{word}\ndef after = 1\n");
        let mut queries = Queries::new();
        let mut document = Document::with_long_lines(Language::Ruby, Rope::from(text.as_str()));
        assert_eq!(
            document.highlight(&mut queries, &[], LONG, wall),
            Highlighted::Done
        );
        assert!(
            !document.tree().unwrap().root_node().has_error(),
            "{length}"
        );
        let after = text.rfind("after").unwrap();
        assert_eq!(document.highlights().at(after), Some(Function), "{length}");
        // Typing inside the body makes the scanner start from its state there.
        let mut text = text;
        for round in 0..5 {
            let at = text.find("text").unwrap() + 4 + round * 12;
            text.insert(at, 'y');
            let splice = Splice {
                start: at,
                old_len: 0,
                new_len: 1,
            };
            document.edit(&[splice], &Rope::from(text.as_str()));
            assert_eq!(
                document.highlight(&mut queries, &[], LONG, wall),
                Highlighted::Done
            );
            assert!(
                !document.tree().unwrap().root_node().has_error(),
                "{length} after {round}"
            );
            let after = text.rfind("after").unwrap();
            assert_eq!(
                document.highlights().at(after),
                Some(Function),
                "{length} after {round}"
            );
        }
    }
}

/// `C-e` takes a comment's run for the whole comment (ADR 0111, step 6), so no capture may
/// paint inside one.
#[test]
fn a_comment_is_one_run() {
    let runs = runs(&highlighted(
        Language::Ruby,
        "x = 1 # \"b\" :c @d 2 #{e}\n=begin\ndef f; end\n=end\n",
    ));
    assert_runs(
        &runs,
        &[
            ("# \"b\" :c @d 2 #{e}", Comment),
            ("=begin", Comment),
            ("def f; end", Comment),
            ("=end", Comment),
        ],
    );
}

#[test]
fn line_breaks_are_never_highlighted() {
    let text = "=begin\na\nb\n=end\ns = \"a\nb\"\nh = <<~A\n  x\n  y\nA\nw = %w[\na\nb\n]\n# c\n";
    let document = highlighted(Language::Ruby, text);
    let highlights = document.highlights();
    for (at, _) in text.match_indices('\n') {
        assert_eq!(highlights.at(at), None, "at {at}");
    }
    assert!(!runs(&document).is_empty());
}

#[test]
fn ruby_fences_take_its_grammar() {
    let text =
        "```rb\ndef f = :a\n```\n\n```Ruby\nclass C; end\n```\n\n```erb\n<% def g; end %>\n```\n";
    let runs = runs(&highlighted(Language::Markdown, text));
    assert_runs(
        &runs,
        &[
            ("def", Keyword),
            ("f", Function),
            (":a", Constant),
            ("class", Keyword),
            ("C", Type),
        ],
    );
    // `erb` names no grammar of oso's.
    assert_plain(&runs, "g;");
}
