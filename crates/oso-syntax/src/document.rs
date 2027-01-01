//! One buffer's parse state on the worker: its parser, its tree, the text the tree is for and
//! its highlights, followed through the buffer's edits, parsed and highlighted in bounded
//! slices (ADR 0111).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - A parse reads the rope's chunks through a callback, with no copy of the text.
//! - A slice stops it through tree-sitter's progress callback, and the next call resumes it
//!   where it stopped. Edits that come meanwhile wait, and do not cancel it: cancelling on every
//!   key would never finish a large file while someone types.
//! - A first parse may take [`FIRST_LIMIT`] of the worker's time, and a later one
//!   [`LATER_LIMIT`]. Past that, or past [`MAX_BYTES`] (a smaller cap for Markdown, and the
//!   inline cap for Markdown's inline grammar), the document stops for good.
//! - The worker's time is the thread's CPU time, from the clock its caller passes (ADR 0172),
//!   and never more than the wall clock's: a thread the system holds back on a loaded machine
//!   is not judged too slow. A slice still ends on the wall clock.
//! - The highlights follow each edit at once, and the lines it touched are highlighted again,
//!   with what the next parse changes (`highlight`).
//! - A text with a line longer than 16 KiB is not parsed (`long_line`, ADR 0147).
//! - Org has no tree-sitter grammar: its parse is a pass of `oso_core::org`'s line parser over
//!   the whole text, which edits do not wait for (`org`, ADR 0228); nor has a unified diff:
//!   its parse is a pass of `oso_core::diff`'s line reader (`diff`, ADR 0334); nor has SQL: its
//!   parse reads on from the last state kept before an edit (`line_reader`, ADR 0348); a Vue
//!   component has a tree for each language of its parts (`vue`, ADR 0367), and PHP one more for
//!   the HTML around it (`php`, ADR 0366).

use std::cell::Cell;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::syntax::{Defuns, Highlights, MAX_CSV_BYTES, MAX_MARKDOWN_BYTES, Splice, compose};
use tree_sitter::{ParseOptions, ParseState, Parser, Tree};

pub(crate) use self::clock::Clock;
#[cfg(test)]
pub(crate) use self::clock::wall;
use self::clock::{Spent, Stopwatch};
use crate::edit::input_edits;
use crate::language::Language;
use crate::pending::Pending;

/// The largest text parsed: a larger buffer stays plain. A tree and its highlights cost 15 to 45
/// times the text in code, and about 55 in Markdown, which stops sooner
/// ([`oso_core::syntax::MAX_MARKDOWN_BYTES`]; ADR 0111, as amended 2026-12-18). The buffer keeps
/// no log of edits past it either.
pub const MAX_BYTES: usize = oso_core::syntax::MAX_BYTES;

/// How much of the worker's time a parse from nothing may take.
const FIRST_LIMIT: Duration = Duration::from_secs(5);

/// How much a parse from an earlier tree may take.
const LATER_LIMIT: Duration = Duration::from_secs(1);

/// The most splices that wait for a stopped parse as one batch. Past it, the next parse starts
/// from nothing, which costs a parse and keeps no more.
pub(crate) const MAX_WAITING: usize = 4096;

/// What a call to [`Document::parse`] came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parsed {
    /// The tree is for the newest text.
    Done,
    /// The slice ran out; call again to go on.
    Paused,
    /// The document stopped for good.
    Failed(Failure),
}

/// Why a document stopped for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The text grew past [`MAX_BYTES`], or past the smaller cap of Markdown or of Markdown's
    /// inline grammar.
    TooLarge,
    /// A parse, or highlighting, passed its time limits (ADR 0111).
    TooSlow,
    /// The grammar, or oso's query for it, does not fit the tree-sitter runtime oso was built
    /// with.
    Incompatible,
    /// A line is longer than 16 KiB: minified or generated text, whose tree would cost far more
    /// than source's (ADR 0147).
    LongLine,
}

/// One buffer's parse state. It lives on the worker, never on the UI thread.
pub struct Document {
    language: Language,
    parser: Parser,
    /// The newest tree, edited to match `text`, or none before the first parse ends.
    tree: Option<Tree>,
    /// For Org, its lines as the newest pass read them, mapped through the edits since; none
    /// before the first pass ends, and for every other language.
    org: Option<org::Table>,
    /// For a diff, its lines as the newest pass read them, as `org` holds Org's.
    diff: Option<diff::Table>,
    /// For ocamllex's and menhir's files, what they are made of, as `org` holds Org's lines.
    lexyacc: Option<lexyacc::Table>,
    /// For a language read line by line, as SQL, the states its reader left along the text, and its
    /// definitions.
    lines: Option<Box<dyn line_reader::Kept>>,
    /// The trees of its parts in other languages: all a Vue component has (ADR 0367), or a Blade
    /// template (ADR 0372), and the HTML
    /// around PHP (ADR 0366).
    parts: Option<parts::Trees>,
    /// The text the tree is for once it is current, and the text a parse reads.
    text: Rope,
    /// Whether the tree is for `text` as it is.
    current: bool,
    /// Edits that came while a parse was stopped part way, joined into one batch, with the text
    /// after them; no batch if they could not be joined, so that the next parse starts afresh.
    waiting: Option<(Option<Vec<Splice>>, Rope)>,
    /// A parse that a slice stopped part way: what it may take in all, and what it took.
    running: Option<(Duration, Spent)>,
    failed: Option<Failure>,
    /// [`FIRST_LIMIT`], [`LATER_LIMIT`] and [`highlight::HIGHLIGHT_LIMIT`], shorter in tests.
    limits: (Duration, Duration, Duration),
    /// The longest line it parses ([`long_line::MAX_LINE_BYTES`]); tests of crafted text on one
    /// line lift it, to reach the grammar.
    max_line: usize,
    /// Whether every line of `text` is known to be within `max_line`: the whole text is read
    /// once, and a trusted edit checks the lines it touched.
    lines_checked: bool,
    /// The worker's time highlighting took since it was last done.
    spent: Spent,
    /// How many pieces fitted in a row since pieces last shrank or grew.
    fits: u32,
    /// How many times the highlights changed, so that the worker reports only a change.
    changes: u64,
    /// What the newest text is, as far as it is highlighted: it covers the text after every
    /// edit, waiting ones too.
    highlights: Highlights,
    /// Its defuns, as far as it is highlighted, for a language a query finds them in (ADR 0190,
    /// step 7): they follow edits as the highlights do.
    defuns: Defuns,
    /// A Dockerfile's stages, each to where the next starts, as of the last time all was
    /// highlighted; `defuns` holds their `FROM` lines, which are all the tree has of them.
    stages: Defuns,
    /// What of the newest text is still to highlight.
    pending: Pending,
    /// The parsers of nested text, each made at its grammar's first text: Markdown's inline
    /// grammar's and fenced code's, HTML's embedded code's and Org's src blocks'.
    nested: Vec<(Language, Parser)>,
    /// The blocks of code another grammar painted last, fences, HTML's `<script>` and `<style>`
    /// elements or Org's src blocks, mapped through edits since; blocks that follow each other
    /// stay apart.
    code_blocks: Pending,
    /// Those of them too slow for a slice, which stay plain.
    slow: slow::Slow,
    /// How many bytes a piece of highlighting may take; less after a piece outlasted a slice.
    max_piece: usize,
    /// What it tried to colour from small trees before its first parse was done (ADR 0278).
    first_screen: first_screen::Tried,
    /// Every how many askings its parses pause too, in tests.
    #[cfg(test)]
    pause_every: Option<u32>,
}

impl Document {
    /// A document for `text`, which [`Self::parse`] parses from nothing.
    pub fn new(language: Language, text: Rope) -> Self {
        let mut parser = Parser::new();
        // Org has no grammar: its parse is `org`'s pass.
        let failed = language.grammar().and_then(|grammar| {
            parser
                .set_language(&grammar)
                .err()
                .map(|_| Failure::Incompatible)
        });
        Self {
            language,
            parser,
            tree: None,
            org: None,
            diff: None,
            lexyacc: None,
            lines: None,
            parts: None,
            highlights: Highlights::new(text.len()),
            defuns: Defuns::new(),
            stages: Defuns::new(),
            text,
            current: false,
            waiting: None,
            running: None,
            failed,
            limits: (FIRST_LIMIT, LATER_LIMIT, highlight::HIGHLIGHT_LIMIT),
            max_line: long_line::MAX_LINE_BYTES,
            lines_checked: false,
            spent: Spent::default(),
            fits: 0,
            changes: 0,
            pending: Pending::default(),
            nested: Vec::new(),
            code_blocks: Pending::apart(),
            slow: slow::Slow::default(),
            max_piece: highlight::PIECE,
            first_screen: first_screen::Tried::default(),
            #[cfg(test)]
            pause_every: None,
        }
    }

    /// A document that parses lines of any length, for tests of crafted text on one line.
    #[cfg(test)]
    pub(crate) fn with_long_lines(language: Language, text: Rope) -> Self {
        let mut document = Self::new(language, text);
        document.max_line = usize::MAX;
        document
    }

    /// The grammar it parses with.
    pub fn language(&self) -> Language {
        self.language
    }

    /// Follows one batch of the buffer's edits: `splices`, as [`Splice`] says, which made
    /// `after`. Splices that do not take the document's text to `after` are not trusted: the
    /// next parse starts from nothing.
    ///
    /// The highlights follow at once, and the lines the splices touched are to highlight again.
    pub fn edit(&mut self, splices: &[Splice], after: &Rope) {
        self.changes += 1;
        if self.failed.is_some() {
            // Plain, but still the newest text's length.
            self.highlights = Highlights::new(after.len());
            self.defuns = Defuns::new();
            return;
        }
        if long_line::touched(after, splices, self.max_line) {
            self.highlights = Highlights::new(after.len());
            self.text = after.clone();
            self.fail(Failure::LongLine);
            return;
        }
        self.highlights.splice(splices);
        self.defuns.splice(splices);
        if self.highlights.len() == after.len() {
            self.pending.map(splices);
            self.code_blocks.map(splices);
            self.slow.edit(splices);
            self.pending
                .add(highlight::edited(after, splices, self.max_piece));
        } else {
            self.highlights = Highlights::new(after.len());
            self.defuns = Defuns::new();
            self.pending.all(after.len());
            self.code_blocks.clear();
            self.slow.clear();
            // Splices that do not map say nothing of which lines changed.
            self.lines_checked = false;
        }
        self.follow(splices, after);
    }

    /// Follows a batch in the tree: at once, or after the parse a slice stopped.
    fn follow(&mut self, splices: &[Splice], after: &Rope) {
        if self.running.is_some() {
            let joined = match self.waiting.take() {
                None => Some(splices.to_vec()),
                Some((batch, _)) => batch.and_then(|batch| compose(&batch, splices)),
            }
            .filter(|batch| batch.len() <= MAX_WAITING);
            self.waiting = Some((joined, after.clone()));
            return;
        }
        match input_edits(&self.text, after, splices) {
            Some(edits) => {
                if let Some(tree) = &mut self.tree {
                    edits.iter().for_each(|edit| tree.edit(edit));
                }
                if let Some(table) = &mut self.org {
                    table.map(splices);
                }
                if let Some(table) = &mut self.diff {
                    table.map(splices);
                }
                if let Some(table) = &mut self.lexyacc {
                    table.map(splices);
                }
                if let Some(table) = &mut self.lines {
                    table.map(splices);
                }
                if let Some(trees) = &mut self.parts {
                    trees.edit(&edits, splices);
                }
            }
            None if self.is_read() => {
                self.tree = None;
                self.org = None;
                self.diff = None;
                self.lexyacc = None;
                self.lines = None;
                self.parts = None;
                self.lines_checked = false;
            }
            None => {}
        }
        self.text = after.clone();
        self.current = false;
    }

    /// Parses for at most about `slice`, going on from where the last call stopped. Its time
    /// limits count the worker's time as `clock` reads it (ADR 0172).
    pub fn parse(&mut self, slice: Duration, clock: fn() -> Option<Duration>) -> Parsed {
        // A slice past the first parse's limit gains nothing, and an `Instant` cannot overflow.
        let deadline = Instant::now() + slice.min(self.limits.0);
        loop {
            if let Some(failure) = self.failed {
                return Parsed::Failed(failure);
            }
            if self.current {
                let Some((batch, after)) = self.waiting.take() else {
                    return Parsed::Done;
                };
                match batch {
                    Some(batch) => self.follow(&batch, &after),
                    None => {
                        self.tree = None;
                        self.lines = None;
                        self.parts = None;
                        self.text = after;
                        self.current = false;
                    }
                }
                continue;
            }
            if self.text.len() > self.most_bytes() {
                return self.fail(Failure::TooLarge);
            }
            // Once, before the first parse; a trusted edit checks the lines it touched.
            if !self.lines_checked {
                if long_line::any(&self.text, self.max_line) {
                    return self.fail(Failure::LongLine);
                }
                self.lines_checked = true;
            }
            let watch = Stopwatch::start(clock);
            if watch.started() >= deadline {
                return Parsed::Paused;
            }
            let parsed = if self.language == Language::Org {
                self.read_org(&watch)
            } else if self.language == Language::Diff {
                self.read_diff(&watch)
            } else if matches!(self.language, Language::Ocamllex | Language::Menhir) {
                self.read_lexyacc(&watch)
            } else if line_reader::of(self.language).is_some() {
                self.read_lines(deadline, &watch)
            } else if self.language == Language::Vue {
                self.read_vue(deadline, watch)
            } else if self.language == Language::Literate {
                self.read_literate(deadline, watch)
            } else if self.language == Language::Blade {
                self.read_blade(deadline, watch)
            } else if self.language == Language::Php {
                self.read_php(deadline, watch)
            } else {
                self.parse_until(deadline, &watch)
            };
            if let Some(parsed) = parsed {
                return parsed;
            }
        }
    }

    /// Runs the parse in progress, or starts one, until `deadline`, timed by `watch`, started
    /// now; it fails once it has passed its limit. `None` when the tree is current, so that
    /// edits waiting can follow.
    fn parse_until(&mut self, deadline: Instant, watch: &Stopwatch) -> Option<Parsed> {
        let (limit, mut spent) = self.running.unwrap_or(match self.tree {
            None => (self.limits.0, Spent::default()),
            Some(_) => (self.limits.1, Spent::default()),
        });
        // The slice's end alone: a parse may pass its limit by one slice, which spares a thread
        // the system holds back a run of ever shorter calls as the limit nears (ADR 0172).
        let stopped = Cell::new(false);
        let progress = until::<ParseState>(deadline, &stopped);
        #[cfg(test)]
        let progress = pause_tests::or_every(self.pause_every, progress);
        let mut progress = progress;
        let mut read = reader(&self.text, self.language.tail());
        let options = ParseOptions::new().progress_callback(&mut progress);
        let tree = self
            .parser
            .parse_with_options(&mut read, self.tree.as_ref(), Some(options));
        drop(read);
        spent.add(watch);
        match tree {
            Some(tree) => {
                self.take_changes(&tree);
                self.tree = Some(tree);
                self.current = true;
                self.running = None;
                None
            }
            None if spent.total() >= limit => Some(self.fail(Failure::TooSlow)),
            None => {
                self.running = Some((limit, spent));
                Some(Parsed::Paused)
            }
        }
    }

    /// Reads an Org text in one pass, timed by `watch`, started now, and marks the lines whose
    /// kind it changed as to highlight again; it fails once it has passed its limit. `None` once
    /// the table is current, as for a parse.
    fn read_org(&mut self, watch: &Stopwatch) -> Option<Parsed> {
        let limit = match self.org {
            None => self.limits.0,
            Some(_) => self.limits.1,
        };
        let (table, _) = org::Table::read(&self.text);
        let mut spent = Spent::default();
        spent.add(watch);
        if spent.total() >= limit {
            return Some(self.fail(Failure::TooSlow));
        }
        match &self.org {
            Some(old) => {
                let changed = table
                    .changed(old)
                    .into_iter()
                    .map(|range| highlight::lines(&self.text, range, self.max_piece));
                self.pending.add(changed.collect::<Vec<_>>());
            }
            None => self.pending.all(self.highlights.len()),
        }
        self.org = Some(table);
        self.current = true;
        None
    }

    /// Marks what a finished parse changed as to highlight again: the ranges `tree` differs in
    /// from the tree it was parsed from, or all of the text after a parse from nothing. Edits
    /// waiting for the parse came after it, and move those ranges.
    fn take_changes(&mut self, tree: &Tree) {
        let (Some(old), Some((Some(_), _)) | None) = (&self.tree, &self.waiting) else {
            self.pending.all(self.highlights.len());
            return;
        };
        let mut changed = Pending::default();
        changed.add(old.changed_ranges(tree).map(|range| {
            highlight::lines(&self.text, range.start_byte..range.end_byte, self.max_piece)
        }));
        if let Some((Some(batch), _)) = &self.waiting {
            changed.map(batch);
        }
        self.pending.add(changed.ranges().iter().cloned());
    }

    /// The largest text it parses: [`MAX_BYTES`]; for Markdown, whose highlighting costs far more,
    /// [`MAX_MARKDOWN_BYTES`] (ADR 0111, as amended 2026-12-18); and for a document of Markdown's inline grammar the
    /// inline cap, as that grammar overflows a stack on deeply nested inline links.
    fn most_bytes(&self) -> usize {
        match self.language {
            Language::MarkdownInline => inline::MAX_INLINE_BYTES,
            Language::Markdown => MAX_MARKDOWN_BYTES,
            Language::Rust
            | Language::Toml
            | Language::Go
            | Language::JavaScript
            | Language::TypeScript
            | Language::Tsx
            | Language::Html
            | Language::Css
            | Language::Json
            | Language::Yaml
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
            | Language::Kotlin
            | Language::Php
            | Language::PhpOnly
            | Language::Haskell
            | Language::Ocaml
            | Language::OcamlInterface
            | Language::Org
            | Language::Diff
            | Language::Sql
            | Language::Xml
            | Language::Groovy
            | Language::Cabal
            | Language::Dune
            | Language::Opam
            | Language::Scss
            | Language::Ocamllex
            | Language::Menhir
            | Language::Vue
            | Language::Blade
            | Language::Literate
            | Language::ObjectiveC => MAX_BYTES,
            Language::Csv(_) => MAX_CSV_BYTES,
        }
    }

    /// Stops for good, and frees the tree; the text is plain.
    fn fail(&mut self, failure: Failure) -> Parsed {
        self.failed = Some(failure);
        self.tree = None;
        self.org = None;
        self.diff = None;
        self.lexyacc = None;
        self.lines = None;
        self.parts = None;
        self.waiting = None;
        self.running = None;
        self.parser.reset();
        self.nested.clear();
        self.code_blocks.clear();
        self.slow.clear();
        self.highlights = Highlights::new(self.highlights.len());
        self.defuns = Defuns::new();
        self.stages = Defuns::new();
        self.changes += 1;
        self.pending.clear();
        Parsed::Failed(failure)
    }

    /// The tree, once the newest parse is done.
    #[cfg(test)]
    pub(crate) fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref().filter(|_| self.current)
    }
}

/// A progress callback that stops tree-sitter at `deadline`, and notes in `stopped` that it did.
/// It runs under tree-sitter's C, so it never panics.
pub(super) fn until<State>(
    deadline: Instant,
    stopped: &Cell<bool>,
) -> impl FnMut(&State) -> ControlFlow<()> + '_ {
    move |_: &State| {
        if Instant::now() >= deadline {
            stopped.set(true);
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// A parser's read callback over `text`, then `tail`: the chunk from a byte to its end. It runs
/// under tree-sitter's C, so it never panics; a byte past the end reads nothing.
pub(super) fn reader<'text>(
    text: &'text Rope,
    tail: &'static str,
) -> impl FnMut(usize, tree_sitter::Point) -> &'text [u8] + 'text {
    move |byte, _| {
        text.chunks_in_range(byte..text.len())
            .next()
            .or_else(|| tail.get(byte - text.len().min(byte)..))
            .unwrap_or("")
            .as_bytes()
    }
}

mod blade;
mod cabal;
mod clock;
mod csv;
mod declared;
mod defuns;
mod diff;
mod dune;
mod embedded;
mod expressions;
mod fence;
mod first_screen;
mod groovy;
mod heredoc;
mod highlight;
mod inline;
mod lexyacc;
mod line_reader;
mod literate;
mod long_line;
mod nested;
mod objc;
mod opam;
mod org;
mod parts;
mod php;
mod scss;
mod shell;
mod slow;
mod sql;
mod vue;
mod xml;

pub use highlight::Highlighted;
#[cfg(test)]
mod bash_tests;
#[cfg(test)]
mod blade_tests;
#[cfg(test)]
mod c_tests;
#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod crafted;
#[cfg(test)]
mod dart_tests;
#[cfg(test)]
mod dockerfile_tests;
#[cfg(test)]
mod expressions_tests;
#[cfg(test)]
mod fence_tests;
#[cfg(test)]
mod first_screen_tests;
#[cfg(test)]
mod haskell_tests;
#[cfg(test)]
mod highlight_properties;
#[cfg(test)]
mod highlight_tests;
#[cfg(test)]
mod java_tests;
#[cfg(test)]
mod just_tests;
#[cfg(test)]
mod kotlin_tests;
#[cfg(test)]
mod last_child_tests;
#[cfg(test)]
mod lisp_lua_tests;
#[cfg(test)]
mod literate_tests;
#[cfg(test)]
mod make_tests;
#[cfg(test)]
mod markdown_tests;
#[cfg(test)]
mod ocaml_tests;
#[cfg(test)]
mod pause_tests;
#[cfg(test)]
mod php_tests;
#[cfg(test)]
mod properties;
#[cfg(test)]
mod python_tests;
#[cfg(test)]
mod ruby_tests;
#[cfg(test)]
mod swift_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vue_tests;
#[cfg(test)]
mod web_tests;
