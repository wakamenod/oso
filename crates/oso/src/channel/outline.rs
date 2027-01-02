//! The agent channel's `outline` (ADR 0350): the definitions of a file's text, as oso's
//! definitions queries find them (ADR 0190), written as rows for an agent.
//!
//! Must not depend on: sockets, `app` or the file system; the caller reads the file, judges it
//! and hands over its bytes. It parses, so it never runs on the UI thread.
//!
//! - The first line is oso's own. Each row after it is `first-last kind name`, two spaces
//!   deeper for each definition around it, at most [`MAX_DEPTH`].
//! - At most [`MAX_DEFINITIONS`] rows and [`TEXT_BYTES`] of text; the last line counts the rest.
//! - A name is the file's text: at most [`NAME_BYTES`], on one line, its control, bidi and
//!   invisible characters written as `\u{…}`, as a language server's text is.

use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use oso_core::buffer::Mode;
use oso_core::display_map::TabWidth;
use oso_core::dune;
use oso_core::load::decode_all;
use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind, Defuns};
use oso_syntax::{Document, Highlighted, Language, Queries};

use super::diagnostics::server_text;

/// The largest file outlined, in bytes: its tree costs 15 to 45 times that (ADR 0111).
pub const FILE_BYTES: u64 = 2 << 20;

/// The most definitions given.
const MAX_DEFINITIONS: usize = 500;

/// The most text given, in bytes: an agent program may cut a longer answer, or put it in a file.
const TEXT_BYTES: usize = 32 << 10;

/// What is left of [`TEXT_BYTES`] for the line that counts the rest.
const REST_BYTES: usize = 64;

/// The most bytes of a name read and shown.
const NAME_BYTES: usize = 200;

/// The deepest a row is indented.
const MAX_DEPTH: usize = 8;

/// How long one step of the parse runs before the deadline is looked at again.
const SLICE: Duration = Duration::from_millis(20);

/// Why a text over the parser's limits gives no outline (ADR 0111, ADR 0147).
const NOT_PARSED: &str = "the file could not be parsed within oso's limits";

/// Whether the worker finds the definitions of `language` (ADR 0190, step 7).
fn has_definitions(language: Language) -> bool {
    matches!(
        language,
        Language::Rust
            | Language::Go
            | Language::JavaScript
            | Language::TypeScript
            | Language::Tsx
            | Language::C
            | Language::Cpp
            | Language::Ruby
            | Language::Bash
            | Language::Elisp
            | Language::Lua
            | Language::Dart
            | Language::Swift
            | Language::Python
            | Language::Dockerfile
            | Language::Make
            | Language::Just
            | Language::Java
            | Language::CSharp
            | Language::Kotlin
            | Language::Php
            | Language::Haskell
            | Language::Ocaml
            | Language::OcamlInterface
            | Language::Literate
            | Language::Sql
            | Language::Xml
            | Language::Groovy
            | Language::Cabal
            | Language::Dune
            | Language::Opam
            | Language::Scss
            | Language::Terraform
            | Language::Graphql
            | Language::Perl
            | Language::Latex
            | Language::Ocamllex
            | Language::Menhir
            | Language::Vue
            | Language::Blade
            | Language::ObjectiveC
    )
}

/// The language of the file at `path` whose text starts with `bytes`: by its name, or where
/// that says nothing, by the interpreter its first line names, as a buffer's mode is.
///
/// # Errors
///
/// What the agent is told of a file oso finds no definitions in.
fn language_of(path: &Path, bytes: &[u8]) -> Result<Language, String> {
    let mode = match Mode::for_path(path) {
        Mode::Fundamental => {
            let first = bytes.split(|&byte| byte == b'\n').next().unwrap_or(bytes);
            Mode::for_interpreter(first).unwrap_or(Mode::Fundamental)
        }
        mode => mode,
    };
    Language::for_file(mode, Some(path))
        .filter(|&language| has_definitions(language))
        .ok_or_else(|| {
            format!(
                "no outline for {} files: search it with your own tools",
                mode.name()
            )
        })
}

/// The outline of the file at `path`, which holds `bytes`; `unsaved` if a buffer holds edits of
/// it that are not on disk. `None` once `until` has passed, when nobody waits for it any more.
///
/// # Errors
///
/// What the agent is told of a file with no outline.
pub fn outline(
    (path, bytes): (&Path, &[u8]),
    unsaved: bool,
    queries: &mut Queries,
    until: Instant,
) -> Option<Result<String, String>> {
    let language = match language_of(path, bytes) {
        Ok(language) => language,
        Err(why) => return Some(Err(why)),
    };
    let text = decode_all(bytes, TabWidth::default()).text().clone();
    let mut document = Document::new(language, text.clone());
    loop {
        if Instant::now() >= until {
            return None;
        }
        match document.highlight(queries, &[], SLICE, oso_platform::thread_time::now) {
            Highlighted::Done => break,
            Highlighted::Paused => {}
            Highlighted::Failed(_) => return Some(Err(NOT_PARSED.into())),
        }
    }
    let defuns = document.defuns();
    if too_many(defuns) {
        return Some(Err(NOT_PARSED.into()));
    }
    Some(Ok(written((path, language), &text, defuns, unsaved)))
}

/// Whether `defuns` holds none because the text has more than it keeps, not because it has
/// none: past its bound it takes no more, so one put into a copy does not stay.
fn too_many(defuns: &Defuns) -> bool {
    if defuns.iter().next().is_some() {
        return false;
    }
    let mut copy = defuns.clone();
    copy.replace(
        0..1,
        vec![Defun {
            range: 0..1,
            name: 0..0,
            kind: DefunKind::Function,
        }],
    );
    copy.iter().next().is_none()
}

/// How many lines `text` has, a line break at its end ending the last one.
fn lines(text: &Rope) -> usize {
    let end = text.max_point();
    end.row + usize::from(end.column > 0)
}

/// The rows of `defuns` under oso's own first line.
fn written(
    (path, language): (&Path, Language),
    text: &Rope,
    defuns: &Defuns,
    unsaved: bool,
) -> String {
    let total = defuns.iter().count();
    let mut out = format!(
        "{}: {}, {}, {}\n",
        server_text(&path.to_string_lossy(), false),
        language.name(),
        counted(lines(text), "line"),
        counted(total, "definition"),
    );
    if unsaved {
        out.push_str("a buffer has unsaved edits of this file, which are not in this outline\n");
    }
    // Where each definition around the next one ends.
    let mut around: Vec<usize> = Vec::new();
    let mut shown = 0;
    for defun in defuns.iter().take(MAX_DEFINITIONS) {
        while around.last().is_some_and(|&end| end <= defun.range.start) {
            around.pop();
        }
        let row = row((text, language), defun, around.len().min(MAX_DEPTH));
        if out.len() + row.len() > TEXT_BYTES - REST_BYTES {
            break;
        }
        out.push_str(&row);
        around.push(defun.range.end);
        shown += 1;
    }
    if shown < total {
        let _ = writeln!(out, "… {}", counted(total - shown, "more definition"));
    }
    out
}

/// `count` of `what`, in words: `1 line`, `3 lines`.
fn counted(count: usize, what: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {what}{s}")
}

/// One definition's row, `depth` levels in.
fn row((text, language): (&Rope, Language), defun: &Defun, depth: usize) -> String {
    let first = text.offset_to_point(defun.range.start).row;
    let end = text.offset_to_point(defun.range.end);
    // One that ends with its last line's break ends on that line, not on the next.
    let last = (end.row - usize::from(end.column == 0 && end.row > first)).max(first);
    let name = defun.name.start..defun.name.end.min(defun.name.start + NAME_BYTES);
    let mut name = text.slice(name).to_string();
    if language == Language::Dune {
        name = dune::without_comments(&name);
    }
    // A name may be a whole type, over several lines.
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let row = format!(
        "{:indent$}{}-{} {} {}",
        "",
        first + 1,
        last + 1,
        defun.kind.label(),
        server_text(&name, false),
        indent = depth * 2,
    );
    // A preview may have no name (ADR 0360).
    format!("{}\n", row.trim_end())
}

#[cfg(test)]
mod tests;
