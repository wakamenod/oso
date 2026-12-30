//! Tests of defuns found by the worker's ranges: they answer as the lines do where both find
//! the same defuns, and find what the lines cannot (ADR 0190, step 7).
//!
//! Must not depend on: `window` or `word`.

use crate::display_map::{DisplayMap, DisplaySnapshot, TabWidth};
use crate::motion::{Edge, WalkBudget};
use crate::rope::Rope;
use crate::selection::Selection;
use crate::sexp::defun::{beginning_of_defun, defun_bounds, end_of_defun};
use crate::sexp::{Syntax, Table};
use crate::syntax::{Defun, DefunKind, Defuns, Highlight, Highlights};

fn display(text: &str) -> DisplaySnapshot {
    DisplayMap::new(&Rope::from(text), TabWidth::default()).snapshot()
}

/// Defuns over each of `parts` of `text`, found where it first is.
fn defuns(text: &str, parts: &[(&str, DefunKind)]) -> Defuns {
    let found = parts
        .iter()
        .map(|(part, kind)| {
            let at = text.find(part).expect("a part of the text");
            Defun {
                range: at..at + part.len(),
                name: at..at,
                kind: *kind,
            }
        })
        .collect();
    let mut defuns = Defuns::new();
    defuns.replace(0..text.len(), found);
    defuns
}

type Motion = fn(&Syntax<'_>, &mut Selection, isize, &mut WalkBudget) -> Result<(), Edge>;

fn go(syntax: &Syntax<'_>, from: usize, motion: Motion, n: isize) -> (usize, Result<(), Edge>) {
    let mut selection = Selection::at(from);
    let result = motion(syntax, &mut selection, n, &mut WalkBudget::new());
    (selection.cursor, result)
}

const RUST: &str = concat!(
    "use a;\n",
    "\n",
    "/// S.\n",
    "#[derive(Debug)]\n",
    "pub struct S {\n",
    "    x: u32,\n",
    "}\n",
    "\n",
    "// The impl.\n",
    "impl S {\n",
    "    /// New.\n",
    "    pub fn new() -> Self {\n",
    "        S { x: 0 }\n",
    "    }\n",
    "\n",
    "    fn get(&self) -> u32 {\n",
    "        self.x\n",
    "    }\n",
    "}\n",
    "\n",
    "fn main() {}\n",
);

#[test]
fn ranges_answer_as_the_lines_do_where_both_find_the_same_defuns() {
    let defuns = defuns(
        RUST,
        &[
            ("pub struct S {\n    x: u32,\n}", DefunKind::Type),
            ("impl S {\n", DefunKind::Implementation),
            (
                "pub fn new() -> Self {\n        S { x: 0 }\n    }",
                DefunKind::Method,
            ),
            (
                "fn get(&self) -> u32 {\n        self.x\n    }",
                DefunKind::Method,
            ),
            ("fn main() {}", DefunKind::Function),
        ],
    );
    // The impl's range runs to its closer.
    let mut defuns = defuns;
    let impl_start = RUST.find("impl S {").unwrap();
    let impl_end = RUST.find("}\n\nfn main").unwrap() + 1;
    defuns.replace(
        impl_start..impl_start + 1,
        vec![Defun {
            range: impl_start..impl_end,
            name: impl_start..impl_start,
            kind: DefunKind::Implementation,
        }],
    );
    let display = display(RUST);
    let lines = Syntax::new(&display, None, Table::Rust);
    let ranges = lines.with_defuns(Some(&defuns));
    assert_same(RUST, &ranges, &lines);
}

/// OCaml's, with the comment above an item and the one just below it (ADR 0378).
#[test]
fn ocamls_ranges_answer_as_the_lines_do() {
    const TEXT: &str = concat!(
        "(* The file. *)\n\n",
        "val a : int\n(** A,\n    in two lines. *)\n\n",
        "(** B. *)\nval b : int\n(** C. *)\nval c : int\n\n",
        "module M : sig\n",
        "  val d : int\n  (** D. *)\n\n",
        "  val e : int\n  (* f *)\nend\n(** M. *)\n\n",
        "(* Alone. *)\n\n",
        "type g =\n  | H (** H. *)\n  | I\n(** G. *)",
    );
    let defuns = defuns(
        TEXT,
        &[
            ("val a : int", DefunKind::Constant),
            ("val b : int", DefunKind::Constant),
            ("val c : int", DefunKind::Constant),
            (
                "module M : sig\n  val d : int\n  (** D. *)\n\n  val e : int\n  (* f *)\nend",
                DefunKind::Module,
            ),
            ("val d : int", DefunKind::Constant),
            ("val e : int", DefunKind::Constant),
            ("type g =\n  | H (** H. *)\n  | I", DefunKind::Type),
        ],
    );
    let display = display(TEXT);
    let highlights = comments(TEXT);
    let lines = Syntax::new(&display, Some(&highlights), Table::Ocaml);
    assert_same(TEXT, &lines.with_defuns(Some(&defuns)), &lines);
}

/// Highlights of `text`'s comments, none of which holds another.
fn comments(text: &str) -> Highlights {
    let mut highlights = Highlights::new(text.len());
    for (at, _) in text.match_indices("(*") {
        let len = text[at..].find("*)").unwrap() + 2;
        highlights.replace(at..at + len, [(len, Some(Highlight::Comment))]);
    }
    highlights
}

/// From every place in `text`, `ranges` and `lines` answer the same.
fn assert_same(text: &str, ranges: &Syntax<'_>, lines: &Syntax<'_>) {
    for from in (0..=text.len()).filter(|&at| text.is_char_boundary(at)) {
        for (motion, name) in [
            (beginning_of_defun as Motion, "beginning"),
            (end_of_defun as Motion, "end"),
        ] {
            for n in [1, 2, -1] {
                assert_eq!(
                    go(ranges, from, motion, n),
                    go(lines, from, motion, n),
                    "{name} {n} from {from}"
                );
            }
        }
        let mut budget = WalkBudget::new();
        assert_eq!(
            defun_bounds(ranges, from, &mut budget),
            defun_bounds(lines, from, &mut WalkBudget::new()),
            "bounds at {from}"
        );
    }
}

/// A comment with a blank line below it is no defun's.
#[test]
fn a_comment_alone_is_not_marked_with_the_defun_after_it() {
    let text = "// The file.\n\nfn a() {}\n";
    let display = display(text);
    let defuns = defuns(text, &[("fn a() {}", DefunKind::Function)]);
    let lines = Syntax::new(&display, None, Table::Rust);
    let ranges = lines.with_defuns(Some(&defuns));
    assert_same(text, &ranges, &lines);
    let bounds = defun_bounds(&ranges, 0, &mut WalkBudget::new());
    assert_eq!(bounds, Some(text.find("fn").unwrap()..text.len()));
}

#[test]
fn ranges_find_a_method_that_no_line_tells() {
    let text = "class A {\n  run() {\n    go();\n  }\n}\n";
    let display = display(text);
    let defuns = defuns(
        text,
        &[
            ("class A {\n  run() {\n    go();\n  }\n}", DefunKind::Type),
            ("run() {\n    go();\n  }", DefunKind::Method),
        ],
    );
    let lines = Syntax::new(&display, None, Table::Script);
    let ranges = lines.with_defuns(Some(&defuns));
    let inside = text.find("go()").unwrap();
    let run = text.find("run").unwrap();
    assert_eq!(go(&ranges, inside, beginning_of_defun, 1), (run, Ok(())));
    assert_eq!(go(&lines, inside, beginning_of_defun, 1), (0, Ok(())));
    let after_run = text.find("  }\n}").unwrap() + 4;
    assert_eq!(go(&ranges, inside, end_of_defun, 1), (after_run, Ok(())));
    let bounds = defun_bounds(&ranges, inside, &mut WalkBudget::new());
    assert_eq!(bounds, Some(text.find("  run").unwrap()..after_run));
}

#[test]
fn no_defuns_or_none_at_all_leave_it_to_the_lines() {
    let text = "fn a() {}\n";
    let display = display(text);
    let empty = Defuns::new();
    let lines = Syntax::new(&display, None, Table::Rust);
    for syntax in [lines.with_defuns(None), lines.with_defuns(Some(&empty))] {
        assert_eq!(go(&syntax, 5, beginning_of_defun, 1), (0, Ok(())));
    }
}
