//! Where a line's indentation goes, by the rules of its mode (ADR 0115): a buffer's
//! indentation setting, and for each mode a pure function over the rope that answers a
//! column, or "keep", for each line it is asked about. It reads no tree, so the answer is
//! the same whenever it is asked, in any buffer.
//!
//! Must not depend on: `buffer`, `motion`, `search`, `editor` or `command`; it reads a rope
//! and does no I/O. The editor chooses the rules by the buffer's mode.
//!
//! Each answer is bounded. The rules lex forward from an anchor, a line known to start
//! outside any string or comment, at most [`LINE_LOOKBACK`] back from the line; the lines of one
//! command share one pass, in order, and at most [`COMMAND_READ`] across all of them. Past
//! either, a new line takes the indentation of the nearest non-blank line before it (in the
//! languages of brackets and tags, and in Blade, Ruby, C, C++, Bash, Dart, Swift, Python, Haskell, OCaml, SQL, Java, Kotlin, Groovy, Objective-C and XML, a level more
//! after an opener and one less before a closer, ADR 0164, ADR 0215, ADR 0343, ADR 0346, ADR 0347,
//! ADR 0348, ADR 0356, ADR 0359, ADR 0362, ADR 0363, ADR 0364, ADR 0372 and ADR 0378), and an existing line keeps its own.

mod bash;
mod blade;
mod c;
mod dart;
mod dockerfile;
mod dune;
mod fundamental;
mod groovy;
mod haskell;
mod java;
mod just;
mod kotlin;
mod literate;
mod makefile;
mod markdown;
mod nesting;
mod ocaml;
mod opam;
mod org;
mod org_src;
mod origin;
mod pass;
mod php;
mod places;
mod python;
mod ruby;
mod rust;
mod sql;
mod swift;
mod toml;
mod xml;
mod yaml;

use std::ops::Range;

use crate::display_map::TabWidth;
use crate::rope::Rope;

pub use origin::{Origin, Origins, with_editorconfig};

/// How far back from a line its rules may start reading, in bytes: an anchor farther away
/// is not looked for (ADR 0115, as built).
pub const LINE_LOOKBACK: usize = 64 << 10;

/// What every line read costs at least, in bytes of the budget: reading a line costs about
/// as much as lexing this many bytes, so a run of short lines is bounded in time too. A
/// region of `lines` lines and `bytes` bytes needs at most `bytes + lines * LINE_COST`, and
/// what its first line's anchor is back.
pub const LINE_COST: usize = 32;

/// What one command may read across all its lines, in bytes: anchor searches, lexing and
/// the start of each line asked about (ADR 0115, as built).
pub const COMMAND_READ: usize = 1 << 20;

/// What the fallbacks of one command may read back, apart from the budget: past it, a new
/// line gets no indentation.
const FALLBACK_RESERVE: usize = 64 << 10;

/// Whether indentation is made of spaces, or of tabs then spaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Style {
    /// Spaces only, as ADR 0030 has it.
    #[default]
    Spaces,
    /// As many tabs as fit, then spaces (EditorConfig's `indent_style = tab`).
    Tabs,
}

/// A buffer's indentation setting: how deep a level is, what it is made of, and how wide
/// a tab is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Settings {
    indent_size: u8,
    style: Style,
    tab_width: TabWidth,
}

impl Settings {
    /// The largest `indent_size` and `tab_width` taken; larger values are refused, as
    /// EditorConfig's are (ADR 0115).
    pub const MAX: u32 = 32;

    /// A setting of `indent_size` columns a level and tabs `tab_width` columns wide, or
    /// none if either is not from 1 to [`Settings::MAX`].
    pub fn new(indent_size: u32, style: Style, tab_width: u32) -> Option<Self> {
        let valid = 1..=Self::MAX;
        if !valid.contains(&indent_size) || !valid.contains(&tab_width) {
            return None;
        }
        Some(Self {
            indent_size: u8::try_from(indent_size).ok()?,
            style,
            tab_width: TabWidth::new(tab_width),
        })
    }

    /// The columns of one level.
    pub fn indent_size(self) -> usize {
        usize::from(self.indent_size)
    }

    /// What indentation is made of.
    pub fn style(self) -> Style {
        self.style
    }

    /// The width of a tab.
    pub fn tab_width(self) -> TabWidth {
        self.tab_width
    }

    /// The text that indents a line to `column`: spaces, or with [`Style::Tabs`] as many
    /// tabs as fit, then spaces.
    pub fn indentation(self, column: usize) -> String {
        match self.style {
            Style::Spaces => " ".repeat(column),
            Style::Tabs => {
                let width = self.tab_width.get() as usize;
                let mut text = "\t".repeat(column / width);
                text.push_str(&" ".repeat(column % width));
                text
            }
        }
    }
}

impl Default for Settings {
    /// Four spaces a level, and tabs eight columns wide.
    fn default() -> Self {
        Self {
            indent_size: 4,
            style: Style::Spaces,
            tab_width: TabWidth::default(),
        }
    }
}

/// A line the rules are asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Line {
    /// An existing line, by its row, as `TAB` and `indent-region` reindent it. Its
    /// indentation as it stands is not counted.
    Row(usize),
    /// The new line that a line break inserted at this offset would start, as `RET`
    /// makes: the text before the offset is the line it leaves, the text after it,
    /// past spaces and tabs, the new line's.
    New(usize),
    /// The empty line a break at this offset would leave between the text before it and a
    /// new line holding the text after it, as `RET` between brackets opens (`{|}`): the text
    /// before the offset is the line it leaves, and nothing follows on it. Asked before
    /// `New` at the same offset, it is the line that `New`'s line leaves.
    Empty(usize),
}

/// Where a line's indentation goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answer {
    /// Indent the line to this display column.
    Column(usize),
    /// Leave the line as it is: it starts inside a multi-line string, where spaces would
    /// change the string's value, or an existing line is past the budget. For a new line,
    /// insert no indentation and delete no space around the break.
    Keep,
}

/// What one command may still read across its lines. A command makes one and passes it
/// to each call; a line it runs out on gets the fallback answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    left: usize,
    ran_out: bool,
    /// What fallbacks may still read, apart from `left`.
    reserve: usize,
}

impl Budget {
    /// The budget of one command: [`COMMAND_READ`] bytes.
    pub const fn new() -> Self {
        Self::with_limit(COMMAND_READ)
    }

    /// A budget of `bytes`, as `indent-region` takes for a region it has checked the size of.
    pub const fn with_limit(bytes: usize) -> Self {
        Self {
            left: bytes,
            ran_out: false,
            reserve: FALLBACK_RESERVE,
        }
    }

    /// Takes `bytes`, or empties the budget and returns false if it holds fewer.
    fn spend(&mut self, bytes: usize) -> bool {
        let enough = bytes <= self.left;
        self.left = if enough { self.left - bytes } else { 0 };
        self.ran_out |= !enough;
        enough
    }

    /// Takes `bytes` from the fallbacks' reserve, or returns false if it holds fewer.
    fn spend_reserve(&mut self, bytes: usize) -> bool {
        let enough = bytes <= self.reserve;
        if enough {
            self.reserve -= bytes;
        }
        enough
    }

    /// Whether a line got the fallback answer because the budget ran out.
    pub const fn is_spent(self) -> bool {
        self.ran_out
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::new()
    }
}

/// The answers of Rust's rules for `lines`, in order (ADR 0115): by the innermost bracket
/// open at the line's start, block indent as rustfmt writes, and one level more for a line
/// that goes on with a statement. `lines` are in the order of where they start; one out
/// of order gets the fallback answer.
pub fn rust(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<rust::Rust>(rope, settings, lines, budget)
}

/// The answers of TOML's rules for `lines`, as [`rust`]: inside a multi-line array or
/// inline table one level past its opener's line, and elsewhere the indentation of the
/// last line outside any bracket.
pub fn toml(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<toml::Toml>(rope, settings, lines, budget)
}

/// The answers of CSS's rules for `lines`, as [`rust`] (ADR 0164): one level past the line of
/// the bracket open at the line's start, and a closer back to it.
pub fn css(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Css>>(rope, settings, lines, budget)
}

/// The answers of JSON's rules for `lines`, as [`css`], comments allowed.
pub fn json(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Json>>(rope, settings, lines, budget)
}

/// The answers of HTML's rules for `lines`, as [`rust`] (ADR 0164): one level past the line
/// of the element open at the line's start, and an end tag back to it; a `<script>`'s text by
/// [`javascript`]'s rules and a `<style>`'s by [`css`]'s, one level in from their tag's line.
pub fn html(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Html>>(rope, settings, lines, budget)
}

/// The answers of PHP's rules for `lines`, as [`rust`] (ADR 0366), by PSR-12 and its successor PER: the
/// code of a `<?php` from its line's column on; the HTML around it keeps its indentation.
pub fn php(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<php::Php>(rope, settings, lines, budget)
}

/// The answers of a Blade template's rules for `lines`, as [`html`] (ADR 0372): one level for what a directive
/// holds, and [`php`]'s rules in what is PHP.
pub fn blade(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<blade::Blade>(rope, settings, lines, budget)
}

/// The answers of a Vue component's rules for `lines`, as [`html`] (ADR 0367): its scripts and styles
/// start at their tag's column, and a directive's value and a `{{ }}` go by [`typescript`]'s rules.
pub fn vue(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Vue>>(rope, settings, lines, budget)
}

/// The answers of XML's rules for `lines`, as [`html`] (ADR 0362): an attribute's line lined up with
/// the first one on its tag's line, and a line of text kept, as its blanks may be data.
pub fn xml(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<xml::Xml>(rope, settings, lines, budget)
}

/// The answers of JavaScript's rules for `lines`, JSX among it, as [`rust`] (ADR 0164): by
/// the bracket or element open at the line's start, one level more for a line that goes on
/// with a statement, and a `switch`'s labels as Prettier writes them.
pub fn javascript(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::JavaScript>>(rope, settings, lines, budget)
}

/// The answers of TypeScript's rules for `lines`, as [`javascript`] with no JSX.
pub fn typescript(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::TypeScript>>(rope, settings, lines, budget)
}

/// The answers of Go's rules for `lines`, as [`javascript`] with no JSX, and a `switch`'s
/// labels with the `switch`, as gofmt writes them.
pub fn go(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Go>>(rope, settings, lines, budget)
}

/// The answers of C's rules for `lines`, as [`rust`] (ADR 0215), as Emacs's cc-mode indents
/// in the Stroustrup style: a block's body one level past its statement, a body without braces
/// one level past its header, a bracket's elements lined up with the first, and a statement
/// that goes on one level past its start.
pub fn c(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<c::C<false>>(rope, settings, lines, budget)
}

/// The answers of C++'s rules for `lines`, as [`c`] with C++'s raw strings, classes' access
/// labels, namespaces, templates and lambdas.
pub fn cpp(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<c::C<true>>(rope, settings, lines, budget)
}

/// The answers of Objective-C's rules for `lines`, as [`rust`] (ADR 0364): C++'s, but for a `case`, one
/// level in from its `switch`, with messages and methods' heads lined up by their colons and a block's
/// body one level past its line.
pub fn objc(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<c::C<true, true>>(rope, settings, lines, budget)
}

/// The answers of Ruby's rules for `lines`, as [`rust`] (ADR 0215), as Emacs's ruby-mode
/// indents: a block's body one level past where it starts and its `end` back there, a
/// bracket's elements by the bracket or lined up with the first, and a line that goes on with
/// a statement lined up with its value.
pub fn ruby(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<ruby::Ruby>(rope, settings, lines, budget)
}

/// The answers of Bash's rules for `lines`, as [`rust`] (ADR 0215), as Emacs's sh-mode
/// indents: a block's body one level past its first word's line and its closing word back
/// there, a case's patterns and their commands, a line after `&&`, `||` or `|` one level
/// in, and one after `\` lined up with the command's first argument.
pub fn bash(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<bash::Bash>(rope, settings, lines, budget)
}

/// The answers of Dart's rules for `lines`, as [`rust`] (ADR 0343), as `dart format` writes: a
/// bracket's contents one level past its line, a statement that goes on two, by how tightly its
/// operators bind, a cascade one, and a line inside a string kept.
pub fn dart(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<dart::Dart>(rope, settings, lines, budget)
}

/// The answers of Java's rules for `lines`, as [`rust`] (ADR 0356), as the language server's
/// formatter writes: a block's contents one level past its statement, what goes on two, a `case`
/// one level in from its `switch`, and a line in a text block kept.
pub fn java(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<java::Java>(rope, settings, lines, budget)
}

/// The answers of Kotlin's rules for `lines`, as [`rust`] (ADR 0359), as its official conventions
/// write it: all one level in, a block's contents, what a bracket holds and what goes on with a
/// statement, and a line in a raw string kept.
pub fn kotlin(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<kotlin::Kotlin>(rope, settings, lines, budget)
}

/// The answers of Groovy's rules for `lines`, as [`rust`] (ADR 0363), as Gradle's own examples are
/// written: all one level in, a block's contents, what a bracket holds and what goes on with a
/// statement, a `case` one level in from its `switch`, and a line in a string over lines kept.
pub fn groovy(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<groovy::Groovy>(rope, settings, lines, budget)
}

/// The answers of Swift's rules for `lines`, as [`rust`] (ADR 0346): a bracket's contents one
/// level past its line, a statement that goes on one, a chain's line under the closer or the
/// chain's line before it, `case` at its `switch`'s column, and a line inside a string kept.
pub fn swift(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<swift::Swift>(rope, settings, lines, budget)
}

/// The answers of Python's rules for `lines`, as [`rust`] (ADR 0347): a new line goes where the
/// statement before leaves it, and an existing one moves only if it goes on with a statement.
pub fn python(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<python::Python>(rope, settings, lines, budget)
}

/// The answers of Haskell's rules for `lines`, as [`rust`] (ADR 0375): no line with text moves.
pub fn haskell(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<haskell::Haskell>(rope, settings, lines, budget)
}

/// The answers of OCaml's rules for `lines`, as [`rust`] (ADR 0378), as `ocamlformat` writes: one level in for what
/// a word opens, a `match` arm's body two, or as the arms before it, and a line in a string kept.
pub fn ocaml(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<ocaml::Ocaml>(rope, settings, lines, budget)
}

/// The answers for `lines` of a literate Haskell file, as [`rust`] (ADR 0375, step 7): Haskell's in its code, in columns
/// counted from where a line's code starts, and [`fundamental`]'s for a new line in its prose.
pub fn literate(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    literate::answers(rope, settings, lines, budget)
}

/// The columns each of `rows`, ascending, of a literate file could take, counted as [`literate()`] counts them: none for
/// prose.
pub(crate) fn literate_places(
    rope: &Rope,
    settings: Settings,
    rows: &[usize],
    budget: &mut Budget,
) -> Vec<Option<places::Places>> {
    literate::places(rope, settings, rows, budget)
}

/// Whether each of `rows`, ascending, of a literate file is code: no past the budget.
pub(crate) fn literate_is_code(rope: &Rope, rows: &[usize], budget: &mut Budget) -> Vec<bool> {
    literate::is_code(rope, rows, budget)
}

/// The answers of SQL's rules for `lines`, as [`rust`] (ADR 0348): clause words at their statement's
/// column, what follows them and what a block holds one level in, and strings and data kept.
pub fn sql(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<sql::Sql>(rope, settings, lines, budget)
}

/// The answers for `lines` of a dune file, as [`rust`] (ADR 0378): one column in from the innermost bracket.
pub fn dune(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<dune::Dune>(rope, settings, lines, budget)
}

/// The answers for `lines` of an opam file, as [`rust`] (ADR 0378): one size in from the line of the innermost bracket.
pub fn opam(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<opam::Opam>(rope, settings, lines, budget)
}

/// The answers of a Dockerfile's rules for `lines`, as [`rust`] (ADR 0349): an instruction at
/// column 0, the first line it goes on over one level in and each new one after it as the line
/// before; an existing one moves only from column 0, and a heredoc's text is kept.
pub fn dockerfile(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<dockerfile::Dockerfile>(rope, settings, lines, budget)
}

/// The answers of a Justfile's rules for `lines`, as [`rust`] (ADR 0349): a line in brackets one
/// level in, a new one after a recipe's header too, and every other existing line kept.
pub fn just(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    just::answers(rope, settings, lines, budget)
}

/// What the text before each of `ats`, ascending, in a Justfile makes of a line that starts
/// there, in one pass; none past the reach or the budget.
pub(crate) fn just_places(
    rope: &Rope,
    settings: Settings,
    ats: &[usize],
    budget: &mut Budget,
) -> Vec<Option<JustPlace>> {
    just::places(rope, settings, ats, budget)
}

/// The answers of Org's rules for `lines` (ADR 0228): the column Org's `org-indent-line`
/// gives each line from the elements around it, with `org-adapt-indentation` nil; headings,
/// an item's first line and a src block's code keep theirs. Each section asked about is read
/// once, within the budget; past it a line keeps its indentation.
pub fn org(rope: &Rope, _settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    org::answers(rope, lines, budget)
}

/// The new column of each line Org's `C-M-\\` changes over `region` of `rope` (ADR 0228), as
/// `org-indent-region` leaves them, in order, as (row, column); `None` past the budget.
pub(crate) fn org_region(
    rope: &Rope,
    region: Range<usize>,
    budget: &mut Budget,
) -> Option<Vec<(usize, usize)>> {
    org::region(rope, region, budget)
}

/// The answers of YAML's rules for `lines` (ADR 0164): an existing line keeps its
/// indentation, as YAML's structure is in it; a new one follows the line before, one level
/// deeper after a line that opens a block. `TAB` cycles through [`yaml_stops`].
pub fn yaml(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    yaml::answers(rope, settings, lines, budget)
}

/// The columns `TAB` cycles line `row` of a YAML buffer through: the deepest it could go
/// after the code line before, then each level out to 0. Empty past the reach or the budget,
/// where the line keeps its indentation.
pub fn yaml_stops(rope: &Rope, settings: Settings, row: usize, budget: &mut Budget) -> Vec<usize> {
    yaml::stops(rope, settings, row, budget)
}

/// The answers of Markdown's rules for `lines`, as [`rust`]: a new line goes to the content
/// column of the list item it leaves, or copies the indentation of the line it leaves. An
/// existing line keeps its indentation: `TAB` cycles through [`markdown_stops`] instead.
pub fn markdown(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<markdown::Markdown>(rope, settings, lines, budget)
}

/// The columns `TAB` cycles line `row` of a Markdown buffer through: the content columns of
/// the list items it could belong to, from the innermost out, then 0. Past the budget,
/// only 0.
pub fn markdown_stops(
    rope: &Rope,
    settings: Settings,
    row: usize,
    budget: &mut Budget,
) -> Vec<usize> {
    markdown::stops(rope, settings, row, budget)
}

/// The answers of Fundamental mode's rules for `lines`: the indentation of the line before,
/// or 0 if that line is blank.
pub fn fundamental(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<fundamental::Fundamental>(rope, settings, lines, budget)
}

#[cfg(test)]
mod bash_tests;
#[cfg(test)]
mod blade_tests;
#[cfg(test)]
mod c_tests;
#[cfg(test)]
mod dart_tests;
#[cfg(test)]
mod dune_tests;
#[cfg(test)]
mod every_mode;
#[cfg(test)]
mod fixed_point;
#[cfg(test)]
mod nesting_tests;
#[cfg(test)]
mod ocaml_tests;
#[cfg(test)]
mod opam_tests;
#[cfg(test)]
mod php_tests;
#[cfg(test)]
mod python_tests;
#[cfg(test)]
mod ruby_tests;
#[cfg(test)]
mod rust_tests;
#[cfg(test)]
mod sql_tests;
#[cfg(test)]
mod vue_tests;
#[cfg(test)]
mod xml_tests;
pub(crate) use bash::starts_with_closing_word as bash_starts_with_closing_word;
pub(crate) use blade::starts_with_closing_word as blade_starts_with_closing_word;
pub(crate) use just::Place as JustPlace;
pub(crate) use makefile::{
    MakeLine, MakePlace, is_rule as is_make_rule, places as makefile_places,
    untabbed as untabbed_recipe_lines,
};
pub(crate) use nesting::{is_void, tag_name_of};
pub(crate) use ocaml::starts_with_closing_word as ocaml_starts_with_closing_word;
pub(crate) use org_src::{CodeLine, Native, code_line, region_blocks};
pub(crate) use pass::MAX_COLUMN;
pub(crate) use places::{PlacesOf, haskell_places, python_places};
pub(crate) use python::may_start_with_clause as python_may_start_with_clause;
#[cfg(test)]
pub(crate) use ruby::ENDS_SCAN_READ as ruby_ends_scan_read;
pub(crate) use ruby::ends as ruby_ends;
pub(crate) use ruby::may_open as ruby_may_open;
pub(crate) use ruby::starts_with_closing_word as ruby_starts_with_closing_word;
pub(crate) use sql::starts_with_closing_word as sql_starts_with_closing_word;

/// Whether each of `offsets`, ascending, of a Markdown buffer is inside a fenced code block,
/// within the budget: false past it.
pub(crate) fn markdown_fenced(rope: &Rope, settings: Settings, offsets: &[usize]) -> Vec<bool> {
    markdown::fenced(rope, settings, offsets, &mut Budget::new())
}

pub(crate) use markdown::{Item, Lists, Marker};

/// The list items open at each of `offsets`, ascending line starts of a Markdown buffer, and
/// whether each is inside a fenced code block, in one pass; none past the budget.
pub(crate) fn markdown_lists(
    rope: &Rope,
    settings: Settings,
    offsets: &[usize],
    budget: &mut Budget,
) -> Vec<Option<Lists>> {
    markdown::lists(rope, settings, offsets, budget)
}

/// The indentation that `pieces`, a line's text from its start in order, starts with: its
/// length in bytes and the display column it reaches. Spaces and tabs only, never U+3000, a
/// tab reaching the next stop of `tab_width`; the rules count indentation the same way.
pub(crate) fn indentation<'a>(
    pieces: impl IntoIterator<Item = &'a str>,
    tab_width: TabWidth,
) -> (usize, usize) {
    pass::lead(pieces, tab_width)
}

#[cfg(test)]
mod comment_tests;
#[cfg(test)]
mod groovy_tests;
#[cfg(test)]
mod haskell_tests;
#[cfg(test)]
mod java_tests;
#[cfg(test)]
mod kotlin_tests;
#[cfg(test)]
mod more_tests;
#[cfg(test)]
mod objc_tests;
#[cfg(test)]
mod swift_tests;
#[cfg(test)]
mod tests;
