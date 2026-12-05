//! Tests that planning a tangle is bounded on crafted and random text: noweb references that
//! double, nest, loop or fan out, and outlines that inherit from a large drawer. The work is
//! counted, not timed, so a loaded machine cannot fail them.
//!
//! Must not depend on: the clock.

use std::path::Path;

use proptest::prelude::*;

use super::{MAX_NOWEB_DEPTH, MAX_OUTPUT, MAX_TARGETS, Reason, Refusal, Scope, counted};
use crate::rope::Rope;

/// The plan for `text` and the work done.
fn run(text: &str, scope: Scope) -> (Result<super::Plan, Refusal>, usize) {
    counted(
        &Rope::from(text),
        Path::new("/w/c.org"),
        Path::new("/h"),
        scope,
    )
}

/// A block named `name` with `:noweb yes` and `body`, tangled when `tangle` is given.
fn named(name: &str, tangle: Option<&str>, body: &str) -> String {
    let tangle = tangle.map_or(String::new(), |t| format!(" :tangle {t}"));
    format!("#+NAME: {name}\n#+begin_src sh :noweb yes{tangle}\n{body}\n#+end_src\n")
}

#[test]
fn references_that_double_stop_at_the_output_bound() {
    // Each block puts in the one before it twice: 2^40 times the leaf, were it all built.
    let mut text = named("b0", None, &"x".repeat(64));
    for i in 1..40 {
        let body = format!("<<b{}>>\n<<b{}>>", i - 1, i - 1);
        let tangle = (i == 39).then_some("out.txt");
        text.push_str(&named(&format!("b{i}"), tangle, &body));
    }
    let (plan, work) = run(&text, Scope::File);
    assert_eq!(plan.map_err(|r| r.reason), Err(Reason::Output));
    assert!(work <= 2 * MAX_OUTPUT, "{work}");
}

#[test]
fn references_nested_too_deep_are_refused() {
    let depth = MAX_NOWEB_DEPTH + 10;
    let mut text = String::new();
    for i in 0..depth {
        let tangle = (i == 0).then_some("out.txt");
        text.push_str(&named(&format!("b{i}"), tangle, &format!("<<b{}>>", i + 1)));
    }
    text.push_str(&named(&format!("b{depth}"), None, "leaf"));
    let (plan, work) = run(&text, Scope::File);
    assert_eq!(plan.map_err(|r| r.reason), Err(Reason::NowebDepth));
    assert!(work <= 8 * text.len(), "{work} for {}", text.len());

    // One less than the bound is planned.
    let mut text = String::new();
    for i in 0..MAX_NOWEB_DEPTH {
        let tangle = (i == 0).then_some("out.txt");
        text.push_str(&named(&format!("b{i}"), tangle, &format!("<<b{}>>", i + 1)));
    }
    text.push_str(&named(&format!("b{MAX_NOWEB_DEPTH}"), None, "leaf"));
    let (plan, _) = run(&text, Scope::File);
    assert_eq!(plan.expect("a plan").targets()[0].bytes, b"leaf\n");
}

#[test]
fn a_long_cycle_is_refused_in_its_length() {
    let n = 50;
    let text: String = (0..n)
        .map(|i| {
            let tangle = (i == 0).then_some("out.txt");
            named(&format!("b{i}"), tangle, &format!("<<b{}>>", (i + 1) % n))
        })
        .collect();
    let (plan, work) = run(&text, Scope::File);
    assert_eq!(plan.map_err(|r| r.reason), Err(Reason::NowebCycle));
    assert!(work <= 8 * text.len(), "{work} for {}", text.len());
}

#[test]
fn many_references_to_many_blocks_cost_the_text() {
    // Each reference names every one of the blocks, which add nothing: without memoizing,
    // references times blocks.
    let n = 3000;
    let mut text = String::new();
    for _ in 0..n {
        text.push_str("#+begin_src sh :noweb-ref x :noweb-sep \"\"\n#+end_src\n");
    }
    text.push_str("#+begin_src sh :tangle out.txt :noweb yes\nhead\n");
    for _ in 0..n {
        text.push_str("<<x>>\n");
    }
    text.push_str("#+end_src\n");
    let (plan, work) = run(&text, Scope::File);
    assert_eq!(plan.expect("a plan").targets()[0].bytes, b"head\n");
    assert!(work <= 8 * text.len(), "{work} for {}", text.len());
}

#[test]
fn many_headings_under_a_large_drawer_cost_the_text() {
    // Each block inherits through the file's drawer: without memoizing, headings times
    // properties.
    let n = 3000;
    let mut text = String::from(":PROPERTIES:\n");
    for i in 0..n {
        text.push_str(&format!(":P{i}: v\n"));
    }
    text.push_str(":header-args: :tangle out.txt\n:END:\n");
    for i in 0..n {
        text.push_str(&format!("* H{i}\n#+begin_src sh\nx\n#+end_src\n"));
    }
    let (plan, work) = run(&text, Scope::File);
    assert_eq!(plan.expect("a plan").targets()[0].blocks, n);
    assert!(work <= 8 * text.len(), "{work} for {}", text.len());
}

#[test]
fn a_deep_outline_inherits_in_its_length() {
    // Levels 1 to 400, each adding to the arguments, a block at the deepest.
    let n = 400;
    let mut text = String::from("#+PROPERTY: header-args :tangle out.txt\n");
    for level in 1..=n {
        text.push_str(&"*".repeat(level));
        text.push_str(" h\n:PROPERTIES:\n:header-args+: :padline no\n:END:\n");
    }
    text.push_str("#+begin_src sh\nx\n#+end_src\n");
    let (plan, work) = run(&text, Scope::File);
    assert_eq!(plan.expect("a plan").targets()[0].bytes, b"x\n");
    assert!(work <= 8 * text.len(), "{work} for {}", text.len());
}

/// Pieces of Org that tangling reads, for random documents.
const PIECES: &[&str] = &[
    "* H\n",
    "** COMMENT h\n",
    "*** TODO h :ARCHIVE:\n",
    ":PROPERTIES:\n:header-args: :tangle a.txt\n:END:\n",
    ":PROPERTIES:\n:header-args+: :noweb yes\n:ID: n1\n:END:\n",
    "#+PROPERTY: header-args :tangle b.txt\n",
    "#+PROPERTY: header-args+ :mkdirp yes\n",
    "#+NAME: n1\n",
    "#+NAME: n2\n",
    "#+HEADER: :tangle ~/c.txt\n",
    "#+begin_src sh :tangle a.txt\n",
    "#+begin_src sh :noweb yes :noweb-ref n2\n",
    "#+begin_src sh :tangle-mode o755 :shebang #!/bin/sh\n",
    "#+begin_src emacs-lisp :tangle (x)\n",
    "#+begin_src sh -i :padline no :tangle a.txt\n",
    "#+end_src\n",
    "<<n1>>\n",
    "  // <<n2>> tail\n",
    ",* escaped\n",
    "\tindented\n",
    "text é 日本\n",
    "\n",
    "  \n",
    "\r\n",
    "-*- coding: latin-1 -*-\n",
];

proptest! {
    #[test]
    fn random_documents_never_panic_and_cost_their_length(
        pieces in proptest::collection::vec(prop::sample::select(PIECES), 0..60),
        at in any::<prop::sample::Index>(),
        scope in 0..3u8,
    ) {
        let text: String = pieces.concat();
        let offset = at.index(text.len() + 1);
        let scope = match scope {
            0 => Scope::File,
            1 => Scope::Block(offset),
            _ => Scope::TargetOf(offset),
        };
        let (plan, work) = run(&text, scope);
        prop_assert!(work <= 64 * text.len() + 4096 + 2 * MAX_OUTPUT, "{work}");
        let lines = text.split('\n').count();
        match plan {
            Ok(plan) => {
                let set = plan.target_set();
                prop_assert!(set.len() <= MAX_TARGETS);
                for target in plan.targets() {
                    prop_assert!(target.path.is_absolute() || target.path.has_root());
                    prop_assert!(set.contains(&target.path));
                    prop_assert!(target.bytes.ends_with(b"\n"));
                }
            }
            Err(refusal) => prop_assert!((1..=lines.max(1)).contains(&refusal.line)),
        }
    }

    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let (_, work) = run(&text, Scope::File);
        prop_assert!(work <= 64 * text.len() + 4096);
    }
}
