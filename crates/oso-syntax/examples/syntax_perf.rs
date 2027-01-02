//! Measures highlighting on a large file: the first parse and highlight, in one call and in
//! the worker's slices, and the same after one key typed in the middle (ADR 0111, ADR 0147, ADR
//! 0157, ADR 0192, ADR 0228, ADR 0343 and ADR 0346, as built).
//!
//! Must not depend on: the editor; it calls a document directly.
//!
//! Run it in a release build, with files that are joined and cut at a line to the largest text oso
//! highlights, less the key typed later: `cargo run --release -p oso-syntax --example syntax_perf -- rust FILE...`.
//! `fenced` makes Markdown of Rust files, every 40 lines in a fence of `rust` between two
//! paragraphs.

// A benchmark that reports to stdout, not editor code (ADR 0038).
#![expect(clippy::disallowed_macros, reason = "the benchmark prints its timings")]

use std::time::{Duration, Instant};

use oso_core::buffer::Mode;
use oso_core::rope::Rope;
use oso_core::syntax::{MAX_MARKDOWN_BYTES, Splice};
use oso_syntax::{Document, Highlighted, Language, MAX_BYTES, Parsed, Queries};

const LONG: Duration = Duration::from_secs(60);

/// The worker's slice (ADR 0111).
const SLICE: Duration = Duration::from_millis(20);

fn main() {
    let mut args = std::env::args().skip(1);
    let Some((language, fenced)) = args.next().as_deref().and_then(language) else {
        return eprintln!(
            "usage: syntax_perf \
             rust|markdown|fenced|toml|go|javascript|typescript|tsx|html|css|json|yaml|c|cpp|ruby|bash|elisp|lua|dart|swift|python|dockerfile|make|just|java|csharp|kotlin|haskell|ocaml|ocaml-interface|org|sql|xml|groovy|cabal|dune|opam|objc|csv \
             FILE..."
        );
    };
    // Less one byte, for the key.
    let most = match language {
        Language::Markdown => MAX_MARKDOWN_BYTES,
        _ => MAX_BYTES,
    } - 1;
    let mut text = String::new();
    let files: Vec<String> = args.collect();
    while text.len() < most && !files.is_empty() {
        for file in &files {
            match std::fs::read_to_string(file) {
                Ok(read) if fenced => text.push_str(&in_fences(&read)),
                Ok(read) => text.push_str(&read),
                Err(error) => return eprintln!("{file}: {error}"),
            }
        }
    }
    text.truncate(
        text[..text.floor_char_boundary(most)]
            .rfind('\n')
            .map_or(0, |at| at + 1),
    );
    // The first screen, at the top and in the middle, in the worker's slices from a new
    // document, as after a file is opened (ADR 0278).
    first_screen(language, &text, 0);
    first_screen(
        language,
        &text,
        text[..text.len() / 2].rfind('\n').map_or(0, |at| at + 1),
    );
    let mut queries = Queries::new();
    let start = Instant::now();
    let mut document = Document::new(language, Rope::from(text.as_str()));
    // A clock that reads none: the limits count the wall clock's time, which this example
    // measures, and which is never less than the thread's CPU time the app counts (ADR 0172).
    match document.parse(LONG, || None) {
        Parsed::Failed(failure) => ended(Highlighted::Failed(failure)),
        parsed => assert_eq!(parsed, Parsed::Done),
    }
    let parsed = start.elapsed();
    ended(document.highlight(&mut queries, &[], LONG, || None));
    let first = start.elapsed();
    let runs = document.highlights().runs(0..text.len()).count();
    println!(
        "{} bytes, {runs} runs: parse {parsed:.1?}, parse and highlight {first:.1?}",
        text.len()
    );
    // Again in the worker's slices of 20 ms: how many, and the longest. Its queries are
    // compiled afresh, in the slices, as on a worker's first document.
    let mut queries = Queries::new();
    let mut sliced = Document::new(language, Rope::from(text.as_str()));
    let (mut slices, mut longest) = (0, Duration::ZERO);
    loop {
        let start = Instant::now();
        let done = sliced.highlight(&mut queries, &[], SLICE, || None);
        longest = longest.max(start.elapsed());
        slices += 1;
        if done != Highlighted::Paused {
            ended(done);
            break;
        }
    }
    let same = sliced
        .highlights()
        .runs(0..text.len())
        .eq(document.highlights().runs(0..text.len()));
    println!("in slices of {SLICE:?}: {slices}, the longest {longest:.1?}, same runs: {same}");
    // One key in the middle, highlighted as the worker will: the shown lines first, in one
    // call, then in the worker's slices.
    let (took, ..) = after_one_key(&mut document, &mut queries, &text, LONG);
    let (_, slices, longest) = after_one_key(&mut sliced, &mut queries, &text, SLICE);
    println!(
        "after one key: {took:.2?}; in slices of {SLICE:?}: {slices}, the longest {longest:.1?}"
    );
}

/// Ends the run, saying why, if highlighting stopped for good. A text near the largest one takes most of the time it may
/// take, and here the wall clock counts, so that a busy machine alone can be too slow.
fn ended(done: Highlighted) {
    if let Highlighted::Failed(failure) = done {
        println!("stopped: {failure:?}. The wall clock counts here: run it on a quiet machine");
        std::process::exit(1);
    }
    assert_eq!(done, Highlighted::Done);
}

/// The lines a window of 60 rows shows from `at`.
fn screen(text: &str, at: usize) -> std::ops::Range<usize> {
    let end = text[at..]
        .match_indices('\n')
        .nth(59)
        .map_or(text.len(), |(found, _)| at + found + 1);
    at..end
}

/// Highlights a new document of `text` in the worker's slices, the screen at `at` shown, and
/// prints how long until that screen had colour, in how many slices, and how its colours then
/// differ from those it has once the whole text is highlighted.
fn first_screen(language: Language, text: &str, at: usize) {
    let shown = screen(text, at);
    let mut queries = Queries::new();
    let mut document = Document::new(language, Rope::from(text));
    let coloured = |document: &Document| {
        document
            .highlights()
            .runs(shown.clone())
            .any(|(_, highlight)| highlight.is_some())
    };
    let start = Instant::now();
    let mut slices = 0;
    let mut first = None;
    loop {
        let done = document.highlight(&mut queries, std::slice::from_ref(&shown), SLICE, || None);
        slices += 1;
        if first.is_none() && coloured(&document) {
            let runs: Vec<_> = document.highlights().runs(shown.clone()).collect();
            first = Some((start.elapsed(), slices, runs));
        }
        if done != Highlighted::Paused {
            ended(done);
            break;
        }
    }
    let whole = start.elapsed();
    let Some((took, slices, runs)) = first else {
        return println!("first screen at {at}: no colour; done in {whole:.1?}");
    };
    // Bytes coloured otherwise than at the end, and bytes left plain that end coloured.
    let (mut wrong, mut plain) = (0, 0);
    for (range, early) in runs {
        for (part, late) in document.highlights().runs(range) {
            match (early, late) {
                (Some(early), late) if late != Some(early) => wrong += part.len(),
                (None, Some(_)) => plain += part.len(),
                _ => {}
            }
        }
    }
    println!(
        "first screen at {at}: coloured in {took:.1?}, slice {slices}, bytes coloured wrongly: \
         {wrong}, left plain: {plain}; done in {whole:.1?}"
    );
}

/// Types one key at the start of the middle line of `text`, which `document` holds highlighted,
/// and highlights it again in slices of `slice`, the shown lines first: how long it took in all,
/// in how many slices, and the longest.
fn after_one_key(
    document: &mut Document,
    queries: &mut Queries,
    text: &str,
    slice: Duration,
) -> (Duration, u32, Duration) {
    let middle = text[..text.len() / 2].rfind('\n').map_or(0, |at| at + 1);
    let mut after = Rope::from(text);
    after.insert(middle, "x");
    let shown = middle..middle + 4000;
    let start = Instant::now();
    let splice = Splice {
        start: middle,
        old_len: 0,
        new_len: 1,
    };
    document.edit(&[splice], &after);
    let (mut slices, mut longest) = (0, Duration::ZERO);
    loop {
        let begun = Instant::now();
        let done = document.highlight(queries, std::slice::from_ref(&shown), slice, || None);
        longest = longest.max(begun.elapsed());
        slices += 1;
        if done != Highlighted::Paused {
            ended(done);
            break;
        }
    }
    (start.elapsed(), slices, longest)
}

/// The grammar the first argument names, and whether its files go in Markdown's fences.
fn language(name: &str) -> Option<(Language, bool)> {
    Some(match name {
        "rust" => (Language::Rust, false),
        "markdown" => (Language::Markdown, false),
        "fenced" => (Language::Markdown, true),
        "toml" => (Language::Toml, false),
        "go" => (Language::Go, false),
        "javascript" => (Language::JavaScript, false),
        "typescript" => (Language::TypeScript, false),
        "tsx" => (Language::Tsx, false),
        "html" => (Language::Html, false),
        "css" => (Language::Css, false),
        "json" => (Language::Json, false),
        "yaml" => (Language::Yaml, false),
        "c" => (Language::C, false),
        "cpp" => (Language::Cpp, false),
        "ruby" => (Language::Ruby, false),
        "bash" => (Language::Bash, false),
        "elisp" => (Language::Elisp, false),
        "lua" => (Language::Lua, false),
        "dart" => (Language::Dart, false),
        "swift" => (Language::Swift, false),
        "python" => (Language::Python, false),
        "dockerfile" => (Language::Dockerfile, false),
        "make" => (Language::Make, false),
        "just" => (Language::Just, false),
        "java" => (Language::Java, false),
        "csharp" => (Language::CSharp, false),
        "kotlin" => (Language::Kotlin, false),
        "haskell" => (Language::Haskell, false),
        "ocaml" => (Language::Ocaml, false),
        "ocaml-interface" => (Language::OcamlInterface, false),
        "php" => (Language::Php, false),
        "org" => (Language::Org, false),
        "sql" => (Language::Sql, false),
        "xml" => (Language::Xml, false),
        "groovy" => (Language::Groovy, false),
        "cabal" => (Language::Cabal, false),
        "dune" => (Language::Dune, false),
        "opam" => (Language::Opam, false),
        "scss" => (Language::Scss, false),
        "terraform" => (Language::Terraform, false),
        "graphql" => (Language::Graphql, false),
        "perl" => (Language::Perl, false),
        "latex" => (Language::Latex, false),
        "mll" => (Language::Ocamllex, false),
        "mly" => (Language::Menhir, false),
        "vue" => (Language::Vue, false),
        "blade" => (Language::Blade, false),
        "objc" => (Language::ObjectiveC, false),
        "csv" => (Language::of(Mode::Csv)?, false),
        _ => return None,
    })
}

/// `rust` as Markdown: every 40 of its lines in a fence, after a paragraph.
fn in_fences(rust: &str) -> String {
    let lines: Vec<&str> = rust.lines().collect();
    lines
        .chunks(40)
        .map(|chunk| {
            format!(
                "Some *text* and `code`.\n\n```rust\n{}\n```\n\n",
                chunk.join("\n")
            )
        })
        .collect()
}
