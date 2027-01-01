//! Crafted nesting and random text for every grammar and Org: texts made of a few openers repeated, or
//! of any characters, highlighted on a thread with a small stack (ADR 0111). The openers are
//! combined here, so no case is written out; deeply nested inline links are among the
//! combinations.
//!
//! Must not depend on: the worker; these call a document directly.
//!
//! - Markdown's inline atoms make texts far longer than what overflows the test's stack in its
//!   inline grammar, so a missing cap aborts the test. The other cases are shorter: a query
//!   over a node of many children costs the square of their number in tree-sitter, so a long
//!   one would only spend the test's time.
//! - The property test reads its number of cases from `PROPTEST_CASES`, so that the weekly
//!   workflow runs many more.

use std::time::Duration;

use oso_core::buffer::Mode;
use oso_core::rope::Rope;
use oso_core::syntax::Highlight;
use proptest::prelude::*;

use super::fence::MAX_FENCE_BYTES;
use super::highlight_tests::highlighted;
use super::inline::MAX_INLINE_BYTES;
use super::tests::{LONG, cases};
use super::{Document, Failure, Highlighted, Parsed, wall};
use crate::language::Language;
use crate::queries::Queries;

/// What the texts are made of: openers and fillers of each grammar.
const ATOMS: [&str; 117] = [
    "[",
    "a",
    "](",
    "(",
    "*",
    "_",
    "`",
    "<",
    "!",
    "> ",
    "- ",
    "1. ",
    "{",
    "\"",
    "/*",
    "#[",
    "x=",
    "\n",
    "```rust\n",
    "~~~toml\n",
    "func(",
    "${`",
    "<a>",
    "=>(",
    "<script>",
    "<style>",
    "k:\n ",
    "[{",
    "template<",
    "a<",
    "#if X\n",
    "R\"(",
    "```cpp\n",
    "#{\"",
    "%w(",
    "<<A ",
    "do |x|",
    "$(",
    "\"$(",
    "${",
    "<<A\n",
    "case a in ",
    "$((",
    "[[ a =~ x(",
    "(defun ",
    "?\\",
    "#'(",
    ",@`",
    "[==[",
    "--[[",
    "::",
    "function(",
    "```elisp\n",
    "```lua\n",
    "* ",
    "#+begin_src sh\n",
    "#+end_src\n",
    ":PROPERTIES:\n",
    ":END:\n",
    "=",
    "[[a][",
    "<2026-12-05 ",
    "'''",
    "'${",
    "$",
    "a<b>",
    "/*x*/",
    "@a(",
    "case A(",
    "```dart\n",
    "#\"",
    "\\(",
    "##",
    "#if ",
    "{ in ",
    "a?.b ",
    "switch a { case ",
    "```swift\n",
    "f\"{",
    "\\\n",
    "\n  if a:\n",
    "\"\"\"",
    "lambda:",
    "```python\n",
    "FROM a\n",
    "RUN <<",
    "RUN a <<A\n",
    "\nA\n",
    "ENV A=${B:-",
    "RUN a \\\n#\n",
    "```dockerfile\n",
    "a:\n\t",
    "$(shell ",
    "$(call a,",
    "$$(",
    "ifdef A\n",
    "define A\n",
    "```make\n",
    "$$",
    "'",
    "begin ",
    "create table ",
    "a:\n  ",
    "{{",
    "f'{{",
    "```just\n",
    "(a) -> ",
    "@interface A {",
    "case A(int b) when ",
    "```java\n",
    "\"${",
    "a()\n@B(return@",
    "```kotlin\n",
    "\n- (a)",
    "[a ",
    "@selector(",
    "```objc\n",
];

/// The stack of the thread the texts are highlighted on: an eighth of the 8 MiB step 4 gives
/// the worker, and twice what the inline cap needs.
const STACK: usize = 1 << 20;

/// How long an inline case is: past what overflows `STACK` without the inline cap.
const INLINE_BYTES: usize = 64 << 10;

/// How long another case is.
const BYTES: usize = 16 << 10;

/// The worker's slice (ADR 0111).
const SLICE: Duration = Duration::from_millis(20);

/// Every language a buffer can be in: all but Markdown's inline one, which parses only text
/// under its cap inside Markdown's blocks; Org and SQL, which have no grammar, among them.
fn languages() -> Vec<Language> {
    Language::ALL
        .into_iter()
        .filter(|language| *language != Language::MarkdownInline)
        .chain([
            Language::Org,
            Language::Sql,
            Language::Xml,
            Language::Groovy,
            Language::Cabal,
            Language::Dune,
            Language::Opam,
            Language::Scss,
            Language::Terraform,
            Language::Graphql,
            Language::Perl,
            Language::Latex,
            Language::Ocamllex,
            Language::Menhir,
            Language::Vue,
            Language::Blade,
            Language::Literate,
            Language::ObjectiveC,
        ])
        .chain(Language::of(Mode::Csv))
        .collect()
}

/// Highlights `text` to the end in slices of `slice`, on a thread with a stack of [`STACK`], and
/// checks what came of it.
fn highlight_on_a_small_stack(
    language: Language,
    text: String,
    slice: Duration,
) -> Result<(), String> {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let mut document = Document::with_long_lines(language, Rope::from(text.as_str()));
            let mut queries = Queries::new();
            // A slice leaves plain what outlasts it, so each gets somewhere.
            for _ in 0..10_000 {
                match document.highlight(&mut queries, &[], slice, wall) {
                    Highlighted::Paused => continue,
                    Highlighted::Done => break,
                    // Too slow for a slice: plain, which the checks below still hold for.
                    Highlighted::Failed(Failure::TooSlow) => break,
                    failed => return Err(format!("{language:?}: {failed:?}")),
                }
            }
            let done = document.highlight(&mut queries, &[], slice, wall);
            if !matches!(
                done,
                Highlighted::Done | Highlighted::Failed(Failure::TooSlow)
            ) {
                return Err(format!("{language:?}: {done:?}"));
            }
            let highlights = document.highlights();
            if highlights.len() != text.len() {
                return Err(format!(
                    "{language:?}: {} of {}",
                    highlights.len(),
                    text.len()
                ));
            }
            match text
                .match_indices('\n')
                .find(|(at, _)| highlights.at(*at).is_some())
            {
                Some((at, _)) => Err(format!("{language:?}: line break at {at} highlighted")),
                None => Ok(()),
            }
        })
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| format!("{language:?} panicked"))?
}

fn repeated(atoms: &[usize], bytes: usize) -> String {
    let unit: String = atoms.iter().map(|&atom| ATOMS[atom]).collect();
    unit.repeat(bytes / unit.len() + 1)
}

/// Three of Markdown's inline atoms, in every order three at once.
#[test]
fn every_three_inline_atoms_nest_safely() {
    let inline = [0, 1, 2];
    for &a in &inline {
        for &b in &inline {
            for &c in &inline {
                // One slice, so that each parse ends: a short one would stop it first.
                let text = repeated(&[a, b, c], INLINE_BYTES);
                highlight_on_a_small_stack(Language::Markdown, text, LONG).unwrap();
            }
        }
    }
}

/// The same three atoms just under the inline cap, which the inline grammar parses: what the
/// cap lets through fits a stack far smaller than the worker's.
#[test]
fn every_three_inline_atoms_under_the_cap_fit_the_stack() {
    let inline = [0, 1, 2];
    for &a in &inline {
        for &b in &inline {
            for &c in &inline {
                let mut text = repeated(&[a, b, c], MAX_INLINE_BYTES);
                text.truncate(MAX_INLINE_BYTES - 1);
                highlight_on_a_small_stack(Language::Markdown, text, LONG).unwrap();
            }
        }
    }
}

/// A crafted text no piece of which fits a slice fails as too slow, and stays plain, in a few
/// slices once it is parsed: pieces halve from 16 KiB to 1 KiB first.
#[test]
fn a_text_too_slow_for_a_slice_fails_in_a_few_slices() {
    let text = repeated(&[3], 1 << 20);
    let mut document = Document::with_long_lines(Language::Rust, Rope::from(text.as_str()));
    while document.parse(SLICE, wall) == Parsed::Paused {}
    let mut queries = Queries::new();
    let mut calls = 0;
    let started = std::time::Instant::now();
    let done = loop {
        calls += 1;
        match document.highlight(&mut queries, &[], SLICE, wall) {
            Highlighted::Paused if calls < 100 => continue,
            done => break done,
        }
    };
    assert_eq!(done, Highlighted::Failed(Failure::TooSlow));
    assert!(calls <= 8, "{calls} slices");
    // The total limit and one piece past its slice, with room for a debug build.
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    let highlights = document.highlights();
    assert_eq!(highlights.len(), text.len());
    assert!(
        highlights
            .runs(0..text.len())
            .all(|(_, highlight)| highlight.is_none())
    );
}

/// Deep YAML nesting parses and nothing aborts (ADR 0157, oso's copy of tree-sitter-yaml):
/// keys nested a level a line, and items nested on one line, in a YAML file, on a small stack;
/// the items in a YAML fence too, which keeps to a fence's cap.
#[test]
fn deeply_nested_yaml_parses_safely() {
    let keys: String = (0..400)
        .map(|depth| format!("{}k{depth}:\n", " ".repeat(depth)))
        .collect();
    let items = format!("{}x\n", "- ".repeat(600));
    for text in [keys, items.clone()] {
        highlight_on_a_small_stack(Language::Yaml, text, LONG).unwrap();
    }
    let fenced = format!("```yaml\n{items}```\n");
    assert!(fenced.len() < MAX_FENCE_BYTES);
    let document = highlighted(Language::Markdown, &fenced);
    let x = fenced.rfind('x').unwrap();
    assert_eq!(document.highlights().at(x), Some(Highlight::String));
}

/// Nesting that a grammar reads two ways, Go's `[{` a line, highlights on a small stack: the
/// parser's stack nodes then have two links each, which tree-sitter released with a frame of the
/// stack per node until oso's copy of it (`patches/README.md`). 64 KiB of it overflowed this
/// stack in a debug build; the property test below found 16 KiB of it on Linux.
#[test]
fn nesting_read_two_ways_releases_on_a_small_stack() {
    let text = repeated(&[27, 17], 64 << 10);
    highlight_on_a_small_stack(Language::Go, text, LONG).unwrap();
}

/// Ruby's heredocs crafted against what its scanner serializes (ADR 0192, oso's copy of
/// tree-sitter-ruby): long words, one and two at once at every length around what its state
/// holds, a few and many open at once, and as many as one line of 16 KiB opens, each
/// highlighted to the end on a small stack.
#[test]
fn crafted_ruby_heredocs_highlight_safely() {
    let mut texts = Vec::new();
    for length in 1000..1030 {
        let word = "W".repeat(length);
        texts.push(format!("a = <<~{word}\n  text\n{word}\ndef after = 1\n"));
        let (first, second) = ("V".repeat(500), "U".repeat(length - 500));
        texts.push(format!(
            "p(<<~{first}, <<~{second})\n  a\n{first}\n  b\n{second}\ndef after = 1\n"
        ));
    }
    let long = |n: usize| format!("W{n}{}", "x".repeat(300));
    let few: Vec<String> = (0..3).map(long).collect();
    let many: Vec<String> = (0..8).map(long).collect();
    for words in [&few, &many] {
        let opened: Vec<String> = words.iter().map(|word| format!("<<~{word}")).collect();
        let bodies: String = words
            .iter()
            .map(|word| format!("  text #{{x}}\n{word}\n"))
            .collect();
        texts.push(format!("p({})\n{bodies}def after = 1\n", opened.join(", ")));
    }
    let line = format!("p {}\n", "<<A, ".repeat(16 << 10 >> 3));
    texts.push(format!("{line}{}", "A\n".repeat(16 << 10 >> 3)));
    texts.push(format!("{}x\n", "<<A ".repeat(4000)));
    for text in texts {
        highlight_on_a_small_stack(Language::Ruby, text, LONG).unwrap();
    }
}

proptest! {
    #![proptest_config(cases(24))]

    /// Any grammar, any text: it highlights to the end, and the invariants hold (ADR 0111, Q12).
    #[test]
    fn random_text_highlights_on_a_small_stack(
        language in prop::sample::select(languages()),
        text in "(\\PC|\n){0,3000}",
    ) {
        let result = highlight_on_a_small_stack(language, text, SLICE);
        prop_assert!(result.is_ok(), "{:?}", result);
    }

    /// Any grammar, any few atoms, repeated past the inline cap.
    #[test]
    fn crafted_nesting_highlights_on_a_small_stack(
        language in prop::sample::select(languages()),
        atoms in prop::collection::vec(0..ATOMS.len(), 1..4),
    ) {
        let text = repeated(&atoms, BYTES);
        let result = highlight_on_a_small_stack(language, text, SLICE);
        prop_assert!(result.is_ok(), "{:?}", result);
    }
}
