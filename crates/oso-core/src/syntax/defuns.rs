//! A buffer's defuns as its grammar's definitions query finds them (ADR 0190, step 7): each a
//! range, the range of its name and what it defines, sorted by start, and mapped through edits
//! until the next report.
//!
//! Must not depend on: `compose` or `highlights`; it sees only offsets.
//!
//! - What names a preview without being a definition, Kotlin's `@Preview`, is kept apart, in
//!   [`Defuns::marks`] (ADR 0360), and so is what says that a function is a test (ADR 0361): the
//!   motions, `imenu` and an agent's outline never see them.
//! - Defuns nest: a method inside an `impl`, a class's methods. Two never share a range.
//! - It holds at most [`MAX_DEFUNS`]; past them, it holds none for good, and the buffer finds
//!   defuns by their lines.
//! - O(1) to clone: the worker's copy and a report share the list until one is changed.
//! - `Debug` gives the count only: offsets tell how long the text of a buffer is.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::Splice;

/// The most defuns kept. Each edit maps them all, on a copy as edits are staged: about 0.16 ms
/// at one cursor and 1 ms at 1,000 at this many, in a release build.
const MAX_DEFUNS: usize = 1 << 14;

/// What a defun defines, as its capture names it: `@definition.function` and so on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DefunKind {
    Function,
    Method,
    /// A struct, an enum, a class, a type alias.
    Type,
    /// A trait or an interface.
    Interface,
    Module,
    /// A Rust `impl` block.
    Implementation,
    Macro,
    Constant,
    /// One that can be given another value, as Kotlin's `var` (ADR 0359), Rust's
    /// `static mut` and Emacs Lisp's `defvar`.
    Variable,
    /// SQL's (ADR 0348).
    Table,
    View,
    Index,
    Trigger,
    /// An XML element that names itself (ADR 0362).
    Element,
    /// A Groovy call with a closure: a build file's block or task, a Jenkinsfile's stage (ADR 0363). A section of
    /// a `.cabal` file (ADR 0375), a stanza of a `dune` file and a section of an opam file (ADR 0378).
    Block,
    /// A top field of an opam file (ADR 0378).
    Field,
    /// A part, a chapter or a section of a LaTeX document, by its title (ADR 0389).
    Section,
    /// A view's named preview, SwiftUI's `#Preview` (ADR 0360).
    Preview,
    /// One of the previews that a function stands for, Kotlin's `@Preview` (ADR 0360): no
    /// definition, and only among [`Defuns::marks`].
    Mark,
    /// Another annotation of a Kotlin function or annotation class, which can stand for previews if
    /// the project says so (ADR 0360): no definition either, and only among [`Defuns::marks`].
    Annotation,
    /// What says that a function is a test (ADR 0361): no definition either, and only among
    /// [`Defuns::marks`]. In Rust the attribute before the function, else the function itself.
    Test,
    /// A call that is a test, as `it("adds", …)`, named by what it says; with no name where that is
    /// made as it runs (ADR 0361). Only among [`Defuns::marks`], as the next.
    Case,
    /// A call that holds such tests, as `describe("sums", …)`.
    Suite,
}

impl DefunKind {
    /// How a list of defuns labels it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Method => "method",
            Self::Type => "type",
            Self::Interface => "interface",
            Self::Module => "module",
            Self::Implementation => "impl",
            Self::Macro => "macro",
            Self::Constant => "const",
            Self::Variable => "var",
            Self::Table => "table",
            Self::View => "view",
            Self::Index => "index",
            Self::Trigger => "trigger",
            Self::Element => "element",
            Self::Block => "block",
            Self::Field => "field",
            Self::Section => "section",
            Self::Preview | Self::Mark | Self::Annotation => "preview",
            Self::Test | Self::Case => "test",
            Self::Suite => "suite",
        }
    }
}

/// One defun.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Defun {
    /// The whole definition, from its first byte to its last.
    pub range: Range<usize>,
    /// Its name, inside `range`; empty where it has none.
    pub name: Range<usize>,
    pub kind: DefunKind,
}

/// A buffer's defuns, sorted by start, the outer first of two that start together.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Defuns {
    defuns: Arc<Vec<Defun>>,
    marks: Arc<Vec<Defun>>,
    overflowed: bool,
}

impl fmt::Debug for Defuns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Defuns")
            .field("len", &self.defuns.len())
            .field("overflowed", &self.overflowed)
            .finish()
    }
}

fn order(a: &Defun, b: &Defun) -> std::cmp::Ordering {
    a.range
        .start
        .cmp(&b.range.start)
        .then(b.range.end.cmp(&a.range.end))
}

impl Defuns {
    /// None.
    pub fn new() -> Self {
        Self::default()
    }

    /// The defuns, by start.
    pub fn iter(&self) -> impl Iterator<Item = &Defun> + '_ {
        self.defuns.iter()
    }

    /// The marks, by start: each before the definition it belongs to, or on it. None is inside
    /// another but a [`DefunKind::Case`] and a [`DefunKind::Suite`], the outer first.
    pub fn marks(&self) -> impl Iterator<Item = &Defun> + '_ {
        self.marks.iter()
    }

    /// The defuns, by start, to search.
    pub(crate) fn as_slice(&self) -> &[Defun] {
        &self.defuns
    }

    /// The innermost defun that holds `offset`: from its first byte to before its end.
    pub fn around(&self, offset: usize) -> Option<&Defun> {
        let before = self.defuns.partition_point(|d| d.range.start <= offset);
        self.defuns[..before]
            .iter()
            .rev()
            .find(|d| offset < d.range.end)
    }

    /// The defun that starts nearest before `offset`.
    pub fn before(&self, offset: usize) -> Option<&Defun> {
        let before = self.defuns.partition_point(|d| d.range.start < offset);
        before.checked_sub(1).map(|at| &self.defuns[at])
    }

    /// The defun that starts nearest after `offset`; of two that start together, the outer.
    pub fn after(&self, offset: usize) -> Option<&Defun> {
        let at = self.defuns.partition_point(|d| d.range.start <= offset);
        self.defuns.get(at)
    }

    /// Puts `found` in place of the defuns that meet `piece`: the worker's answer for one piece
    /// of text, in which an outer defun that meets it is found again with its new extent. Of
    /// two found with the same range, the first stays. Past [`MAX_DEFUNS`], it holds none for
    /// good. The marks among `found` go to theirs in the same way.
    pub fn replace(&mut self, piece: Range<usize>, found: Vec<Defun>) {
        if self.overflowed {
            return;
        }
        let (marks, defuns) = found.into_iter().partition(|d| {
            use DefunKind::{Annotation, Case, Mark, Suite, Test};
            matches!(d.kind, Mark | Annotation | Test | Case | Suite)
        });
        put(&mut self.defuns, &piece, defuns);
        put(&mut self.marks, &piece, marks);
        if self.defuns.len().max(self.marks.len()) > MAX_DEFUNS {
            *self = Self {
                overflowed: true,
                ..Self::default()
            };
        }
    }

    /// Follows a batch of edits, as [`Splice`] says. A start stays after text put in at it, and
    /// an end before; a defun whose text all went goes.
    pub fn splice(&mut self, splices: &[Splice]) {
        if splices.is_empty() || (self.defuns.is_empty() && self.marks.is_empty()) {
            return;
        }
        let mut deltas = Vec::with_capacity(splices.len() + 1);
        let mut delta = 0isize;
        deltas.push(0);
        for splice in splices {
            delta += splice.new_len as isize - splice.old_len as isize;
            deltas.push(delta);
        }
        let map = |offset: usize, after: bool| follow(splices, &deltas, offset, after);
        for list in [&mut self.defuns, &mut self.marks] {
            if list.is_empty() {
                continue;
            }
            let defuns = Arc::make_mut(list);
            for defun in defuns.iter_mut() {
                let start = map(defun.range.start, true);
                let end = map(defun.range.end, false).max(start);
                let name_start = map(defun.name.start, true).clamp(start, end);
                let name_end = map(defun.name.end, false).clamp(name_start, end);
                defun.range = start..end;
                defun.name = name_start..name_end;
            }
            defuns.retain(|d| !d.range.is_empty());
            defuns.sort_by(order);
            defuns.dedup_by(|a, b| a.range == b.range);
        }
    }
}

/// Puts `found` in `list` in place of what meets `piece`, as [`Defuns::replace`] says.
fn put(list: &mut Arc<Vec<Defun>>, piece: &Range<usize>, mut found: Vec<Defun>) {
    if list.is_empty() && found.is_empty() {
        return;
    }
    let meets = |d: &Defun| d.range.start < piece.end && piece.start < d.range.end;
    found.retain(|d| !d.range.is_empty());
    // Stable: of two with one range, the first found stays.
    found.sort_by(order);
    found.dedup_by(|later, first| later.range == first.range);
    let kept = Arc::make_mut(list);
    let old = std::mem::take(kept);
    let mut merged = Vec::with_capacity(old.len() + found.len());
    let mut found = found.into_iter().peekable();
    for defun in old.into_iter().filter(|d| !meets(d)) {
        while let Some(new) = found.next_if(|new| order(new, &defun).is_lt()) {
            merged.push(new);
        }
        if found.peek().is_some_and(|new| new.range == defun.range) {
            continue;
        }
        merged.push(defun);
    }
    merged.extend(found);
    *kept = merged;
}

/// Where `offset` goes through `splices`, whose cumulative change before each is in `deltas`.
/// Text put in at `offset` comes before it if `after`; an offset in replaced text goes to the
/// new text's start, or past it if `after`, and the end of replaced text past it.
fn follow(splices: &[Splice], deltas: &[isize], offset: usize, after: bool) -> usize {
    let at = splices.partition_point(|s| s.start + s.old_len < offset);
    let shifted = |base: usize, delta: isize| base.saturating_add_signed(delta);
    let Some(splice) = splices.get(at).filter(|s| s.start <= offset) else {
        return shifted(offset, deltas[at]);
    };
    let delta = deltas[at];
    let end = splice.start + splice.old_len;
    if offset == splice.start && (splice.old_len > 0 || !after) {
        shifted(offset, delta)
    } else if offset == end || after {
        shifted(splice.start + splice.new_len, delta)
    } else {
        shifted(splice.start, delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defun(range: Range<usize>, kind: DefunKind) -> Defun {
        Defun {
            name: range.start..range.start,
            range,
            kind,
        }
    }

    /// `impl` 0..100 holding methods 10..40 and 50..90, and a function 120..150.
    fn nested() -> Defuns {
        let mut defuns = Defuns::new();
        defuns.replace(
            0..200,
            vec![
                defun(10..40, DefunKind::Method),
                defun(0..100, DefunKind::Implementation),
                defun(50..90, DefunKind::Method),
                defun(120..150, DefunKind::Function),
                defun(10..40, DefunKind::Function),
            ],
        );
        defuns
    }

    fn ranges(defuns: &Defuns) -> Vec<Range<usize>> {
        defuns.iter().map(|d| d.range.clone()).collect()
    }

    #[test]
    fn defuns_are_kept_by_start_the_outer_first_and_once_each_range() {
        let defuns = nested();
        assert_eq!(ranges(&defuns), [0..100, 10..40, 50..90, 120..150]);
        assert_eq!(defuns.around(20).map(|d| d.kind), Some(DefunKind::Method));
        assert_eq!(defuns.around(45).map(|d| d.range.clone()), Some(0..100));
        assert_eq!(defuns.around(100), None);
        assert_eq!(defuns.before(50).map(|d| d.range.clone()), Some(10..40));
        assert_eq!(defuns.before(0), None);
        assert_eq!(defuns.after(0).map(|d| d.range.clone()), Some(10..40));
        assert_eq!(defuns.after(95).map(|d| d.range.clone()), Some(120..150));
        assert_eq!(defuns.after(120), None);
        assert_eq!(
            format!("{defuns:?}"),
            "Defuns { len: 4, overflowed: false }"
        );
    }

    #[test]
    fn a_piece_puts_its_own_in_place_of_those_that_meet_it() {
        let mut defuns = nested();
        // The second method went, and the impl now ends at 80.
        defuns.replace(45..60, vec![defun(0..80, DefunKind::Implementation)]);
        assert_eq!(ranges(&defuns), [0..80, 10..40, 120..150]);
    }

    #[test]
    fn edits_move_the_defuns_after_them() {
        let mut defuns = nested();
        defuns.splice(&[
            // Typed at the first method's start: it starts after it.
            Splice {
                start: 10,
                old_len: 0,
                new_len: 2,
            },
            // The second method's text all went.
            Splice {
                start: 50,
                old_len: 40,
                new_len: 0,
            },
            // Typed right after the impl's end: it ends before it.
            Splice {
                start: 100,
                old_len: 0,
                new_len: 3,
            },
        ]);
        assert_eq!(ranges(&defuns), [0..62, 12..42, 85..115]);
    }

    #[test]
    fn past_the_most_it_holds_none() {
        let mut defuns = Defuns::new();
        let many = (0..=MAX_DEFUNS)
            .map(|at| defun(at * 2..at * 2 + 1, DefunKind::Function))
            .collect();
        defuns.replace(0..usize::MAX, many);
        assert_eq!(defuns.iter().count(), 0);
        defuns.replace(0..10, vec![defun(0..5, DefunKind::Function)]);
        assert_eq!(defuns.iter().count(), 0);
    }

    #[test]
    fn a_kind_has_a_label() {
        assert_eq!(DefunKind::Implementation.label(), "impl");
        assert_eq!(DefunKind::Function.label(), "fn");
        assert_eq!(DefunKind::Variable.label(), "var");
    }

    #[test]
    fn marks_are_kept_apart_and_follow_edits() {
        let mut defuns = Defuns::new();
        let (mark, head) = (DefunKind::Mark, DefunKind::Preview);
        let found = vec![defun(0..8, mark), defun(9..17, mark), defun(18..30, head)];
        defuns.replace(0..40, found);
        assert_eq!((defuns.iter().count(), defuns.marks().count()), (1, 2));
        assert_eq!(defuns.around(3), None);
        assert_eq!(defuns.after(0).unwrap().range, 18..30);
        defuns.splice(&[Splice {
            start: 9,
            old_len: 0,
            new_len: 5,
        }]);
        let at: Vec<_> = defuns.marks().map(|mark| mark.range.clone()).collect();
        assert_eq!(at, [0..8, 14..22]);
        assert_eq!(defuns.iter().next().unwrap().range, 23..35);
        // A piece in the function finds its marks again, and each stays one.
        let found = vec![defun(0..8, mark), defun(14..22, mark), defun(23..35, head)];
        defuns.replace(24..30, found);
        assert_eq!((defuns.iter().count(), defuns.marks().count()), (1, 2));
        defuns.replace(0..10, Vec::new());
        assert_eq!((defuns.iter().count(), defuns.marks().count()), (1, 1));
    }
}
