//! Tests of a buffer's highlights through edits, undo, loads and secrets (ADR 0111).
//!
//! Must not depend on: `window`, `editor` or `command`.

use std::path::PathBuf;

use crate::buffer::{Buffer, Mode, Replacement};
use crate::display_map::TabWidth;
use crate::load::Builder;
use crate::rope::Rope;
use crate::secret::Verdict;
use crate::syntax::{Highlight, Highlights, MAX_BYTES, MAX_MARKDOWN_BYTES, Splice};
use crate::undo::{Direction, Opening};

const S: Option<Highlight> = Some(Highlight::String);

fn edit(buffer: &mut Buffer, range: std::ops::Range<usize>, text: &str) {
    let staged = buffer
        .stage_edits(&[Replacement { range, text }])
        .unwrap()
        .unwrap();
    buffer.commit_edit(staged, Opening::New(None), None);
}

fn cross(buffer: &mut Buffer, direction: Direction) {
    buffer.cross_whole(direction).unwrap();
}

fn undo(buffer: &mut Buffer) {
    cross(buffer, Direction::Undo);
}

/// A buffer of Rust source holding `text`, which can be highlighted.
fn rust(text: &str) -> Buffer {
    let mut buffer = Buffer::from_text("t.rs", text);
    buffer.set_mode(Mode::Rust);
    buffer
}

/// `len` bytes, with a string over `string`.
fn string(len: usize, string: std::ops::Range<usize>) -> Highlights {
    let mut highlights = Highlights::new(len);
    highlights.replace(string.clone(), [(string.len(), S)]);
    highlights
}

fn runs(buffer: &Buffer) -> Vec<(std::ops::Range<usize>, Option<Highlight>)> {
    let highlights = buffer.highlights().unwrap();
    highlights.runs(0..highlights.len()).collect()
}

/// Applies `batch` to `text`, taking each splice's new text from `after`, as a parser sees it.
fn replay(text: &Rope, batch: &[Splice], after: &Rope) -> String {
    let mut out = String::new();
    let (mut old_at, mut new_at) = (0, 0);
    for splice in batch {
        let gap = splice.start - old_at;
        out.push_str(&text.slice(old_at..splice.start).to_string());
        let new_start = new_at + gap;
        out.push_str(
            &after
                .slice(new_start..new_start + splice.new_len)
                .to_string(),
        );
        old_at = splice.start + splice.old_len;
        new_at = new_start + splice.new_len;
    }
    out.push_str(&text.slice(old_at..text.len()).to_string());
    out
}

#[test]
fn a_report_for_an_older_revision_follows_the_edits_since() {
    let mut buffer = rust("let s = \"ab\";");
    let reported = buffer.revision();
    assert!(buffer.highlights().is_none());
    // Typed inside the string, and at the start, before the report comes.
    edit(&mut buffer, 10..10, "x");
    edit(&mut buffer, 0..0, "  ");
    assert!(buffer.take_highlights(reported, string(13, 8..12)));
    assert_eq!(runs(&buffer), [(0..10, None), (10..15, S), (15..16, None)]);
    // An edit after the report maps what is shown.
    edit(&mut buffer, 12..12, "y");
    assert_eq!(runs(&buffer), [(0..10, None), (10..16, S), (16..17, None)]);
}

#[test]
fn a_report_that_does_not_cover_the_text_is_dropped() {
    let mut buffer = rust("abc");
    let now = buffer.revision();
    assert!(!buffer.take_highlights(now, Highlights::new(2)));
    assert!(!buffer.take_highlights(now + 1, Highlights::new(3)));
    assert!(buffer.highlights().is_none());
    assert!(buffer.take_highlights(now, Highlights::new(3)));
}

#[test]
fn the_log_reaches_back_64_revisions() {
    let mut buffer = rust("");
    let start = buffer.revision();
    for _ in 0..64 {
        let end = buffer.text().len();
        edit(&mut buffer, end..end, "a");
    }
    assert_eq!(
        buffer.splices_since(start),
        Some(vec![Splice {
            start: 0,
            old_len: 0,
            new_len: 64
        }])
    );
    edit(&mut buffer, 0..0, "b");
    assert_eq!(buffer.splices_since(start), None);
    assert!(!buffer.take_highlights(start, Highlights::new(0)));
    assert_eq!(buffer.splices_since(start + 1).map(|b| b.len()), Some(2));
    assert_eq!(buffer.splices_since(buffer.revision()), Some(Vec::new()));
}

#[test]
fn splices_since_a_revision_take_its_text_to_the_text_now() {
    let mut buffer = rust("fn main() {}\n// note\n");
    let start = buffer.revision();
    let before = buffer.text().clone();
    edit(&mut buffer, 3..7, "start");
    edit(&mut buffer, 0..2, "pub fn");
    edit(&mut buffer, 20..22, "");
    undo(&mut buffer);
    edit(&mut buffer, 8..8, "日本");
    let batch = buffer.splices_since(start).unwrap();
    assert_eq!(
        replay(&before, &batch, buffer.text()),
        buffer.text().to_string()
    );
}

#[test]
fn undo_and_redo_map_highlights_and_a_load_drops_them() {
    let mut buffer = rust("\"abc\"");
    assert!(buffer.take_highlights(buffer.revision(), string(5, 0..5)));
    edit(&mut buffer, 2..4, "");
    assert_eq!(runs(&buffer), [(0..3, S)]);
    undo(&mut buffer);
    assert_eq!(runs(&buffer), [(0..5, S)]);
    cross(&mut buffer, Direction::Redo);
    assert_eq!(runs(&buffer), [(0..3, S)]);
    let before = buffer.revision();
    let mut builder = Builder::new(None, TabWidth::default());
    builder.push(b"new text");
    builder.finish();
    buffer.apply_load(builder.snapshot());
    assert!(
        buffer.highlights().is_none(),
        "a report from before a load is dropped"
    );
    assert_eq!(buffer.splices_since(before), None);
    assert!(!buffer.take_highlights(before, Highlights::new(3)));
}

#[test]
fn buffers_that_cannot_be_highlighted_keep_no_log() {
    let mut fundamental = Buffer::from_text("t", "abc");
    let start = fundamental.revision();
    edit(&mut fundamental, 0..0, "x");
    assert_eq!(fundamental.splices_since(start), None);
    assert!(!fundamental.take_highlights(fundamental.revision(), Highlights::new(4)));

    let mut internal = Buffer::internal("*m*");
    internal.set_mode(Mode::Rust);
    let start = internal.revision();
    let staged = internal
        .stage_internal(&[Replacement {
            range: 0..0,
            text: "x",
        }])
        .unwrap();
    internal.commit_internal(staged);
    assert_eq!(internal.splices_since(start), None);

    let mut large = rust(&"x".repeat(MAX_BYTES));
    let start = large.revision();
    assert_eq!(large.splices_since(start), Some(Vec::new()));
    edit(&mut large, 0..0, "y");
    assert_eq!(large.splices_since(start), None, "past the size limit");
}

/// Code is highlighted up to 12 MiB, as a generated Go file of 200,000 lines is; Markdown,
/// whose highlighting costs far more, up to 2 MiB (ADR 0111, as amended 2026-12-18).
#[test]
fn markdown_has_a_lower_size_limit_than_code() {
    let past_markdown = "x".repeat(MAX_MARKDOWN_BYTES + 1);
    for (mode, can) in [
        (Mode::Go, true),
        (Mode::Rust, true),
        (Mode::Markdown, false),
        (Mode::Plan, false),
    ] {
        let mut buffer = Buffer::from_text("t", &past_markdown);
        assert!(buffer.set_mode(mode), "{mode:?}");
        assert_eq!(buffer.can_highlight(), can, "{mode:?}");
    }
    let mut markdown = Buffer::from_text("t.md", &past_markdown[1..]);
    markdown.set_mode(Mode::Markdown);
    assert!(markdown.can_highlight(), "Markdown at its limit");

    let mut go = Buffer::from_text("t.go", &"x".repeat(MAX_BYTES));
    go.set_mode(Mode::Go);
    assert!(go.can_highlight(), "code at its limit");
    edit(&mut go, 0..0, "y");
    assert!(!go.can_highlight(), "code past it");
}

#[test]
fn the_log_holds_at_most_4096_splices() {
    let mut buffer = rust(&"ab".repeat(5000));
    let start = buffer.revision();
    let edits: Vec<_> = (0..5000)
        .map(|index| Replacement {
            range: index * 2..index * 2 + 1,
            text: "c",
        })
        .collect();
    assert!(buffer.take_highlights(start, string(10_000, 1..3)));
    let staged = buffer.stage_edits(&edits).unwrap().unwrap();
    assert!(staged.highlighting.batch.is_none(), "composed past the log");
    buffer.commit_edit(staged, Opening::New(None), None);
    assert_eq!(buffer.splices_since(start), None);
    assert_eq!(
        runs(&buffer)[1],
        (1..3, S),
        "the highlights follow a batch too large to log"
    );
    let middle = buffer.revision();
    edit(&mut buffer, 0..0, "z");
    assert_eq!(buffer.splices_since(middle).map(|b| b.len()), Some(1));
}

#[test]
fn a_new_mode_forgets_what_the_old_one_had() {
    let mut buffer = rust("abc");
    let start = buffer.revision();
    assert!(buffer.take_highlights(start, string(3, 0..3)));
    edit(&mut buffer, 0..0, "x");
    buffer.set_mode(Mode::Toml);
    assert!(!buffer.keeps_highlighting());
    assert_eq!(buffer.splices_since(start), None);
}

#[test]
fn a_buffer_that_may_hold_secrets_shows_and_takes_none() {
    let mut buffer = rust("abc");
    let start = buffer.revision();
    assert!(buffer.take_highlights(start, string(3, 0..3)));
    edit(&mut buffer, 0..0, "x");
    assert!(buffer.treat_as_secret());
    assert!(!buffer.keeps_highlighting());
    assert_eq!(
        buffer.splices_since(start),
        None,
        "no log of a secret buffer"
    );
    assert!(!buffer.take_highlights(buffer.revision(), string(4, 0..4)));
    edit(&mut buffer, 0..0, "y");
    assert!(!buffer.keeps_highlighting(), "nor of its edits");
}

/// Go, TypeScript, TSX and JavaScript have a grammar (ADR 0147), HTML, CSS, JSON and YAML
/// (ADR 0157), C, C++, Ruby and Bash (ADR 0192), Emacs Lisp and Lua (ADR 0228), Dart (ADR 0343) and
/// Swift (ADR 0346), Python (ADR 0347), and Dockerfiles and Makefiles (ADR 0349); LaTeX and
/// Justfiles have none yet. SQL has a reader of oso's own (ADR 0348).
/// A buffer of theirs that may hold secrets is never highlighted, as any other is not.
#[test]
fn modes_with_a_grammar_can_be_highlighted_unless_secret() {
    for (mode, can) in [
        (Mode::Go, true),
        (Mode::TypeScript, true),
        (Mode::Tsx, true),
        (Mode::JavaScript, true),
        (Mode::Html, true),
        (Mode::Xml, true),
        (Mode::Vue, true),
        (Mode::Php, true),
        (Mode::Blade, true),
        (Mode::Css, true),
        (Mode::Json, true),
        (Mode::Yaml, true),
        (Mode::Latex, true),
        (Mode::Haskell, true),
        (Mode::LiterateHaskell, true),
        (Mode::Ocaml, true),
        (Mode::Java, true),
        (Mode::CSharp, true),
        (Mode::Kotlin, true),
        (Mode::Groovy, true),
        (Mode::Cabal, true),
        (Mode::Dune, true),
        (Mode::Opam, true),
        (Mode::Dotenv, false),
        (Mode::Scss, true),
        (Mode::Terraform, true),
        (Mode::Graphql, true),
        (Mode::Perl, true),
        (Mode::Ocamllex, true),
        (Mode::Menhir, true),
        (Mode::ObjectiveC, true),
        (Mode::Makefile, true),
        (Mode::Dockerfile, true),
        (Mode::Just, true),
        (Mode::Sql, true),
        (Mode::Csv, true),
        (Mode::Swift, true),
        (Mode::Python, true),
        (Mode::Dart, true),
        (Mode::C, true),
        (Mode::Cpp, true),
        (Mode::Ruby, true),
        (Mode::Bash, true),
        (Mode::EmacsLisp, true),
        (Mode::Lua, true),
    ] {
        let mut buffer = Buffer::from_text("t", "package main\n");
        buffer.set_mode(mode);
        assert_eq!(buffer.can_highlight(), can, "{mode:?}");
    }
    for mode in [
        Mode::Go,
        Mode::TypeScript,
        Mode::Tsx,
        Mode::JavaScript,
        Mode::Html,
        Mode::Css,
        Mode::Json,
        Mode::Yaml,
        Mode::C,
        Mode::Cpp,
        Mode::Ruby,
        Mode::Bash,
        Mode::EmacsLisp,
        Mode::Lua,
    ] {
        let mut buffer = Buffer::from_text("t", "package main\n");
        buffer.set_mode(mode);
        assert!(buffer.treat_as_secret());
        assert!(!buffer.can_highlight(), "{mode:?}");
        assert!(!buffer.keeps_highlighting(), "{mode:?}");
    }
}

#[test]
fn a_judgement_that_withholds_drops_highlights_and_the_log() {
    let mut buffer = Buffer::visiting(PathBuf::from("/p/credentials.toml"));
    buffer.set_mode(Mode::Toml);
    assert!(buffer.is_secret(), "unjudged");
    assert!(!buffer.take_highlights(buffer.revision(), Highlights::new(0)));
    assert!(!buffer.take_defuns(buffer.revision(), defuns(&[])));
    buffer.judge_secret(Some(&[PathBuf::from("/p/credentials.toml")]));
    assert!(buffer.is_secret());
    assert!(buffer.highlights().is_none());
    let mut ordinary = Buffer::visiting(PathBuf::from("/p/Cargo.toml"));
    ordinary.set_mode(Mode::Toml);
    ordinary.judge_secret(Some(&[PathBuf::from("/p/Cargo.toml")]));
    assert!(!ordinary.is_secret());
}

/// A visited Rust file judged ordinary, with highlights and a log of one edit since `start`.
fn judged_with_highlighting() -> (Buffer, u64) {
    let path = PathBuf::from("/p/main.rs");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.set_mode(Mode::Rust);
    buffer.finish_empty();
    buffer.judge_secret(Some(&[path]));
    assert!(!buffer.is_secret());
    edit(&mut buffer, 0..0, "abc");
    let start = buffer.revision();
    assert!(buffer.take_highlights(start, string(3, 0..3)));
    assert!(buffer.take_defuns(start, defuns(&[(0, 3)])));
    edit(&mut buffer, 0..0, "x");
    assert!(buffer.highlights().is_some());
    assert!(buffer.defuns().is_some());
    assert!(buffer.splices_since(start).is_some());
    (buffer, start)
}

#[track_caller]
fn assert_dropped(buffer: &Buffer, start: u64) {
    assert!(buffer.is_secret());
    assert!(!buffer.keeps_highlighting(), "highlights or a log kept");
    assert_eq!(buffer.splices_since(start), None);
}

#[test]
fn a_path_judged_unresolved_drops_highlights_and_the_log() {
    let (mut buffer, start) = judged_with_highlighting();
    buffer.judge_unresolved(&[]);
    assert_dropped(&buffer, start);
}

#[test]
fn a_file_judged_again_drops_highlights_and_the_log() {
    let (mut buffer, start) = judged_with_highlighting();
    buffer.judge_again(Ok(&[PathBuf::from("/p/.env")]));
    assert_dropped(&buffer, start);
}

#[test]
fn a_copy_judged_secret_drops_highlights_and_the_log() {
    let (mut buffer, start) = judged_with_highlighting();
    buffer.judge_copy(&[PathBuf::from("/p/.env")], Verdict::Ordinary);
    assert_dropped(&buffer, start);
}

#[test]
fn a_recovery_and_its_redo_drop_highlights_and_the_log() {
    let (mut buffer, start) = judged_with_highlighting();
    let copy = Buffer::from_text("copy", "recovered");
    let staged = buffer.stage_replacement(&copy).unwrap();
    buffer.commit_recovery(staged, Opening::New(None), None, Verdict::SecretName);
    assert_dropped(&buffer, start);
    // Back past the recovery and the edit before it, the buffer is ordinary and logs again.
    undo(&mut buffer);
    assert!(!buffer.is_secret());
    undo(&mut buffer);
    let before = buffer.revision();
    assert!(buffer.take_highlights(before, string(3, 0..3)));
    cross(&mut buffer, Direction::Redo);
    assert!(buffer.highlights().is_some());
    assert!(buffer.splices_since(before).is_some());
    // Redoing the recovery crosses back to its verdict.
    cross(&mut buffer, Direction::Redo);
    assert_dropped(&buffer, before);
}

#[test]
fn a_followed_buffer_keeps_its_log_whatever_its_mode_or_size() {
    let mut buffer = Buffer::from_text("t", "abc");
    buffer.set_followed(true);
    let start = buffer.revision();
    edit(&mut buffer, 1..2, "XY");
    edit(&mut buffer, 0..0, "z");
    let batch = buffer.edits_since(start).unwrap();
    assert_eq!(
        replay(&Rope::from("abc"), &batch, buffer.text()),
        buffer.text().to_string()
    );
    assert_eq!(
        buffer.splices_since(start),
        None,
        "not for the syntax worker"
    );
    assert!(buffer.highlights().is_none(), "and no highlights");

    let mut large = rust(&"x".repeat(MAX_BYTES));
    large.set_followed(true);
    let start = large.revision();
    edit(&mut large, 0..0, "y");
    assert_eq!(
        large.splices_since(start),
        None,
        "past highlighting's limit"
    );
    assert_eq!(large.edits_since(start).map(|b| b.len()), Some(1));

    // Not followed any more: the log goes.
    buffer.set_followed(false);
    assert_eq!(buffer.edits_since(start), None);
    let now = buffer.revision();
    edit(&mut buffer, 0..0, "w");
    assert_eq!(buffer.edits_since(now), None);
}

#[test]
fn a_followed_buffer_that_may_hold_secrets_keeps_no_log() {
    let mut buffer = rust("abc");
    buffer.set_followed(true);
    let start = buffer.revision();
    edit(&mut buffer, 0..0, "x");
    assert_eq!(buffer.edits_since(start).map(|b| b.len()), Some(1));
    assert!(buffer.treat_as_secret());
    assert_eq!(buffer.edits_since(start), None);
    let now = buffer.revision();
    edit(&mut buffer, 0..0, "y");
    assert_eq!(buffer.edits_since(now), None, "nor of its edits");
}

/// Defuns of `ranges`, each a function from its start to its end, named by its first byte.
fn defuns(ranges: &[(usize, usize)]) -> crate::syntax::Defuns {
    let mut defuns = crate::syntax::Defuns::new();
    let found = ranges
        .iter()
        .map(|&(start, end)| crate::syntax::Defun {
            range: start..end,
            name: start..start + 1,
            kind: crate::syntax::DefunKind::Function,
        })
        .collect();
    defuns.replace(0..usize::MAX, found);
    defuns
}

fn defun_ranges(buffer: &Buffer) -> Option<Vec<std::ops::Range<usize>>> {
    buffer
        .defuns()
        .map(|defuns| defuns.iter().map(|defun| defun.range.clone()).collect())
}

#[test]
fn defuns_follow_the_edits_since_their_report_and_go_with_the_highlights() {
    let mut buffer = rust("fn a() {}\nfn b() {}\n");
    let reported = buffer.revision();
    edit(&mut buffer, 0..0, "// x\n");
    assert!(buffer.take_highlights(reported, Highlights::new(20)));
    assert!(buffer.take_defuns(reported, defuns(&[(0, 9), (10, 19)])));
    assert_eq!(defun_ranges(&buffer), Some(vec![5..14, 15..24]));
    // An edit after maps them, and undo maps them back.
    edit(&mut buffer, 15..15, "  ");
    assert_eq!(defun_ranges(&buffer), Some(vec![5..14, 17..26]));
    undo(&mut buffer);
    assert_eq!(defun_ranges(&buffer), Some(vec![5..14, 15..24]));
    buffer.drop_highlights();
    assert_eq!(defun_ranges(&buffer), None);
}

#[test]
fn a_buffer_that_may_hold_secrets_shows_and_takes_no_defuns() {
    let mut buffer = rust("fn a() {}");
    let start = buffer.revision();
    assert!(buffer.take_highlights(start, Highlights::new(9)));
    assert!(buffer.take_defuns(start, defuns(&[(0, 9)])));
    assert!(buffer.defuns().is_some());
    assert!(buffer.treat_as_secret());
    assert_eq!(defun_ranges(&buffer), None);
    assert!(
        !buffer.keeps_highlighting(),
        "the defuns are dropped, not only hidden"
    );
    assert!(!buffer.take_defuns(buffer.revision(), defuns(&[(0, 9)])));
    assert_eq!(defun_ranges(&buffer), None);
}
