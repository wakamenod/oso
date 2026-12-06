//! Tangle planning: each refusal, the target set's normalization, CRLF files, and the readers
//! of header values, modes and paths. The bytes Emacs writes are checked by `golden_tests`.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::path::{Path, PathBuf};

use super::header::{Value, is_number};
use super::path::{PathError, target};
use super::{Plan, Reason, Refusal, Scope, TargetSet, plan};
use crate::rope::Rope;

/// Where the tests' Org file is.
const SOURCE: &str = "/w/d/c.org";
/// The tests' home directory.
const HOME: &str = "/h";

fn plan_in(text: &str, scope: Scope) -> Result<Plan, Refusal> {
    plan(&Rope::from(text), Path::new(SOURCE), Path::new(HOME), scope)
}

fn planned(text: &str) -> Plan {
    plan_in(text, Scope::File).expect("a plan")
}

/// The refusal for `text`, tangled whole.
fn refusal(text: &str) -> Refusal {
    plan_in(text, Scope::File).expect_err("a refusal")
}

/// A block tangled to `a.txt` with `args` and `body`.
fn block(args: &str, body: &str) -> String {
    format!("#+begin_src sh :tangle a.txt {args}\n{body}\n#+end_src\n")
}

/// The byte offset where line `line`, counted from 1, starts.
fn line_start(text: &str, line: usize) -> usize {
    Rope::from(text).line_start(line - 1)
}

#[test]
fn header_values_refused() {
    let cases = [
        (":comments link", Reason::Comments),
        (":comments noweb", Reason::Comments),
        (":var x=1", Reason::Var),
        (":prologue x", Reason::Prologue),
        (":epilogue x", Reason::Epilogue),
        (":padline (if t \"no\")", Reason::Lisp),
        (":dir 'attach", Reason::Lisp),
        (":mkdirp 1", Reason::Number),
        (":shebang \"#!/bin/sh\\q\"", Reason::Escape),
        (":tangle-mode o999", Reason::Mode),
        (":tangle-mode u+s", Reason::Mode),
        (":tangle-mode +x", Reason::Mode),
        (":tangle-mode (identity 493)", Reason::Lisp),
    ];
    for (args, reason) in cases {
        let got = refusal(&block(args, "x"));
        assert_eq!(got, Refusal { line: 1, reason }, "{args}");
    }
}

#[test]
fn tangle_values_refused() {
    let cases = [
        (":tangle yes", Reason::TangleYes),
        (":tangle (concat \"a\" \".txt\")", Reason::Lisp),
        (":tangle 12", Reason::Number),
        (":tangle \"a\\qb\"", Reason::Escape),
        (":tangle c.org", Reason::TargetIsSource),
        (":tangle ../d/c.org", Reason::TargetIsSource),
        (":tangle sub/", Reason::Directory),
        (":tangle ~", Reason::Directory),
        (":tangle sub/..", Reason::Directory),
        (":tangle ~nobody/x", Reason::Path),
        (":tangle //host/x", Reason::Path),
        (":tangle /../x", Reason::Path),
    ];
    for (args, reason) in cases {
        let text = format!("text\n#+begin_src sh {args}\nx\n#+end_src\n");
        assert_eq!(refusal(&text), Refusal { line: 2, reason }, "{args}");
    }
}

#[test]
fn a_language_less_yes_is_left_out_as_org_leaves_it() {
    let plan = planned("#+begin_src :tangle yes\nx\n#+end_src\n");
    assert!(plan.targets().is_empty());
}

#[test]
fn code_references_refused() {
    let text = "#+begin_src sh -r :tangle a.txt\nx (ref:a)\n#+end_src\n";
    assert_eq!(refusal(text).reason, Reason::CodeReferences);
}

#[test]
fn noweb_refusals() {
    let unresolved = block(":noweb yes", "<<missing>>");
    assert_eq!(
        refusal(&unresolved),
        Refusal {
            line: 1,
            reason: Reason::Unresolved
        }
    );

    let call = block(":noweb yes", "<<f(x=1)>>");
    assert_eq!(refusal(&call).reason, Reason::NowebCall);

    let ambiguous = format!(
        "#+NAME: n\n#+begin_src sh\nA\n#+end_src\n\
         #+begin_src sh :noweb-ref n\nB\n#+end_src\n{}",
        block(":noweb yes", "<<n>>")
    );
    assert_eq!(
        refusal(&ambiguous),
        Refusal {
            line: 8,
            reason: Reason::Ambiguous
        }
    );

    let heading = format!(
        "* H\n:PROPERTIES:\n:ID: Ref\n:END:\n{}",
        block(":noweb yes", "<<ref>>")
    );
    assert_eq!(refusal(&heading).reason, Reason::HeadingReference);

    let cycle = "#+NAME: a\n#+begin_src sh :tangle a.txt :noweb yes\n<<b>>\n#+end_src\n\
                 #+NAME: b\n#+begin_src sh :noweb yes\n<<a>>\n#+end_src\n";
    assert_eq!(refusal(cycle).reason, Reason::NowebCycle);

    let own = "#+NAME: a\n#+begin_src sh :tangle a.txt :noweb yes\n<<a>>\n#+end_src\n";
    assert_eq!(
        refusal(own),
        Refusal {
            line: 2,
            reason: Reason::NowebCycle
        }
    );
}

#[test]
fn file_refusals() {
    let tangled = block("", "x");
    let cases = [
        (
            format!("#+SETUPFILE: other.org\n{tangled}"),
            1,
            Reason::SetupFile,
        ),
        (
            format!("#+TODO: A | B\n{tangled}* COMMENT h\n"),
            1,
            Reason::TodoKeywords,
        ),
        (
            format!("-*- eval: (x) -*-\n{tangled}"),
            1,
            Reason::LocalVariables,
        ),
        (
            format!("{tangled}# Local Variables:\n# fill-column: 70\n# End:\n"),
            4,
            Reason::LocalVariables,
        ),
        (
            format!("-*- coding: latin-1 -*-\n{tangled}"),
            1,
            Reason::Coding,
        ),
        (
            format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n{tangled}"),
            1,
            Reason::Coding,
        ),
        (format!("{tangled}x\ry\n"), 4, Reason::CarriageReturn),
        (
            format!("{tangled}#+begin_src sh\nnever ended\n"),
            4,
            Reason::StrayBlockLine,
        ),
    ];
    for (text, line, reason) in cases {
        assert_eq!(refusal(&text), Refusal { line, reason }, "{text:?}");
    }
}

#[test]
fn file_checks_wait_for_something_to_tangle() {
    let plan = planned("#+SETUPFILE: other.org\n#+begin_src sh\nx\n#+end_src\n");
    assert!(plan.targets().is_empty());
}

#[test]
fn harmless_cookies_are_read() {
    let tangled = block("", "x");
    for head in [
        "-*- mode: org -*-",
        "-*- org -*-",
        "-*- mode: org; coding: utf-8 -*-",
    ] {
        let plan = planned(&format!("{head}\n{tangled}"));
        assert_eq!(plan.targets().len(), 1, "{head}");
    }
}

#[test]
fn a_target_is_written_in_the_coding_it_names() {
    // Text after the block, so the Org file's own last 3,000 characters hold no Local
    // Variables block.
    let filler = "filler\n".repeat(500);
    let cases: [(&str, &[u8]); 3] = [
        (
            "# -*- coding: euc-jp -*-\nあ",
            b"# -*- coding: euc-jp -*-\n\xa4\xa2\n",
        ),
        (
            "# -*- coding: utf-8-dos -*-\nx",
            b"# -*- coding: utf-8-dos -*-\r\nx\r\n",
        ),
        (
            "x\n# Local Variables:\n# coding: latin-1\n# End:\né",
            b"x\n# Local Variables:\n# coding: latin-1\n# End:\n\xe9\n",
        ),
    ];
    for (body, bytes) in cases {
        let plan = planned(&format!("text\n{}{filler}", block("", body)));
        assert_eq!(plan.targets()[0].bytes, bytes, "{body:?}");
    }
    for body in [
        "# -*- coding: windows-1252 -*-\nx",
        "# -*- coding: EUC-JP -*-\nx",
        "# -*- coding: euc-jp -*-\n😀",
        "<html><meta charset=\"shift_jis\"></html>",
        "x\n# Local Variables:\n# coding: utf-16\n# End:",
    ] {
        let text = format!("text\n{}{filler}", block("", body));
        assert_eq!(
            refusal(&text),
            Refusal {
                line: 2,
                reason: Reason::Coding
            },
            "{body:?}"
        );
    }
}

#[test]
fn a_scoped_target_is_written_in_the_coding_its_text_names() {
    // Whole, the cookie is on the target's third line, which Emacs does not read for it.
    let text = format!(
        "{}{}",
        block("", "first"),
        block("", "# -*- coding: latin-1-dos -*-\né")
    );
    assert_eq!(
        planned(&text).targets()[0].bytes,
        "first\n\n# -*- coding: latin-1-dos -*-\né\n".as_bytes()
    );
    let scoped = plan_in(&text, Scope::Block(line_start(&text, 5))).expect("a plan");
    assert_eq!(
        scoped.targets()[0].bytes,
        b"# -*- coding: latin-1-dos -*-\r\n\xe9\r\n"
    );
    // A character the coding cannot hold is refused at the scoped block.
    let text = format!(
        "{}{}",
        block("", "first"),
        block("", "# -*- coding: latin-1 -*-\nあ")
    );
    assert_eq!(
        plan_in(&text, Scope::Block(line_start(&text, 5))),
        Err(Refusal {
            line: 4,
            reason: Reason::Coding
        })
    );
}

#[test]
fn targets_emacs_hands_to_a_file_handler_are_refused() {
    for name in [
        "a.gz",
        "a.Z",
        "a.tgz",
        "a.bz2",
        "a.xz",
        "a.zst",
        "a.gpg",
        "a.gz~",
        "a.gpg.~2~",
        "/ssh:host:/a",
        "/-:a",
        "/:a",
    ] {
        let text = format!("#+begin_src sh :tangle {name}\nx\n#+end_src\n");
        assert_eq!(
            refusal(&text),
            Refusal {
                line: 1,
                reason: Reason::Path
            },
            "{name}"
        );
    }
    for name in ["a.gzip", "a.zip.txt"] {
        let text = format!("#+begin_src sh :tangle {name}\nx\n#+end_src\n");
        assert_eq!(planned(&text).targets().len(), 1, "{name}");
    }
    // A `:` in a name is a file's on Unix, and a drive or an NTFS stream on Windows.
    for name in ["/a:b", "/a/b:c", "a:b"] {
        let text = format!("#+begin_src sh :tangle {name}\nx\n#+end_src\n");
        if cfg!(windows) {
            assert_eq!(refusal(&text).reason, Reason::Path, "{name}");
        } else {
            assert_eq!(planned(&text).targets().len(), 1, "{name}");
        }
    }
}

#[test]
fn scope_refusals() {
    let text = "text\n* COMMENT h\n#+begin_src sh :tangle a.txt\nx\n#+end_src\n";
    assert_eq!(
        plan_in(text, Scope::Block(0)),
        Err(Refusal {
            line: 1,
            reason: Reason::NotInBlock
        })
    );
    assert_eq!(
        plan_in(text, Scope::Block(line_start(text, 4))),
        Err(Refusal {
            line: 3,
            reason: Reason::Skipped
        })
    );
    let yes = "#+begin_src sh :tangle yes\nx\n#+end_src\n";
    assert_eq!(
        plan_in(yes, Scope::Block(0)).map_err(|r| r.reason),
        Err(Reason::TangleYes)
    );
    // `C-u C-u` on a block that is not tangled writes the blocks whose `:tangle` is `no`:
    // none, as in Emacs.
    let untangled = "#+begin_src sh\nx\n#+end_src\n";
    let plan = plan_in(untangled, Scope::TargetOf(0)).expect("a plan");
    assert!(plan.targets().is_empty());
    assert_eq!(
        plan_in(&format!("text\n{untangled}"), Scope::TargetOf(0)).map_err(|r| r.reason),
        Err(Reason::NotInBlock)
    );
}

#[test]
fn a_scope_tangles_alone_when_only_the_rest_of_the_file_is_refused() {
    let text = concat!(
        "#+begin_src sh :tangle a.txt :var x=1\nrefused\n#+end_src\n",
        "#+begin_src sh :tangle b.txt\nb one\n#+end_src\n",
        "#+begin_src sh :tangle b.txt\nb two\n#+end_src\n",
        "#+begin_src sh :tangle c.txt\nc\n#+end_src\n",
    );
    let rest = Refusal {
        line: 1,
        reason: Reason::Var,
    };
    assert_eq!(plan_in(text, Scope::File), Err(rest.clone()));
    let b = Path::new("/w/d/b.txt");
    let one = plan_in(text, Scope::Block(line_start(text, 5))).expect("a plan");
    assert_eq!(one.rest_refused(), Some(&rest));
    assert_eq!(one.target_set().paths(), [b]);
    assert_eq!(one.targets()[0].bytes, b"b one\n");
    let both = plan_in(text, Scope::TargetOf(line_start(text, 8))).expect("a plan");
    assert_eq!(both.rest_refused(), Some(&rest));
    assert_eq!(both.target_set().paths(), [b]);
    assert_eq!(both.targets()[0].bytes, b"b one\n\nb two\n");
    // A refusal in the scope itself still refuses.
    assert_eq!(plan_in(text, Scope::Block(line_start(text, 2))), Err(rest));
    // So does what the scope's noweb references reach.
    let noweb = concat!(
        "#+begin_src sh :tangle a.txt :var y=2\na\n#+end_src\n",
        "#+begin_src sh :tangle b.txt :noweb yes\n<<missing>>\n#+end_src\n",
    );
    assert_eq!(
        plan_in(noweb, Scope::Block(line_start(noweb, 5))).map_err(|r| r.reason),
        Err(Reason::Unresolved)
    );
    // And the checks on the whole file.
    let local = format!("{text}# Local Variables:\n# End:\n");
    assert_eq!(
        plan_in(&local, Scope::Block(line_start(&local, 5))).map_err(|r| r.reason),
        Err(Reason::LocalVariables)
    );
    // Each target's own checks still run on the scope alone: its path, the Org file itself and
    // its coding.
    let refused = "#+begin_src sh :tangle a.txt :var x=1\nrefused\n#+end_src\n";
    for (scoped, reason) in [
        (":tangle b.txt.gz", Reason::Path),
        (":tangle /ssh:host:/b.txt", Reason::Path),
        (":tangle b.txt.gpg", Reason::Path),
        (":tangle sub/", Reason::Directory),
        (":tangle c.org", Reason::TargetIsSource),
    ] {
        let text = format!("{refused}#+begin_src sh {scoped}\nb\n#+end_src\n");
        assert_eq!(
            plan_in(&text, Scope::Block(line_start(&text, 5))).map_err(|r| r.reason),
            Err(reason),
            "{scoped}"
        );
    }
    let coding = format!(
        "{refused}#+begin_src sh :tangle b.txt\n# -*- coding: latin-1 -*-\nあ\n#+end_src\n"
    );
    assert_eq!(
        plan_in(&coding, Scope::Block(line_start(&coding, 5))).map_err(|r| r.reason),
        Err(Reason::Coding)
    );
    // A file that tangles whole says nothing of a rest.
    let fine = &text[text.find("#+begin_src sh :tangle b").unwrap()..];
    let scoped = plan_in(fine, Scope::Block(0)).expect("a plan");
    assert_eq!(scoped.rest_refused(), None);
    assert_eq!(scoped.target_set().len(), 2);
}

#[test]
fn too_many_targets_are_refused() {
    let text: String = (0..=super::MAX_TARGETS)
        .map(|i| format!("#+begin_src sh :tangle t{i}\nx\n#+end_src\n"))
        .collect();
    let last = super::MAX_TARGETS * 3 + 1;
    assert_eq!(
        refusal(&text),
        Refusal {
            line: last,
            reason: Reason::Targets
        }
    );

    let most: String = (0..super::MAX_TARGETS)
        .map(|i| format!("#+begin_src sh :tangle t{i}\nx\n#+end_src\n"))
        .collect();
    assert_eq!(planned(&most).targets().len(), super::MAX_TARGETS);
}

#[test]
fn the_target_set_is_normalized_sorted_and_whole() {
    let text = [
        ":tangle z.txt",
        ":tangle ./a.txt",
        ":tangle ~/m.txt",
        ":tangle ../up/x.txt",
        ":tangle sub/../a.txt",
        ":tangle \"a b.txt\"",
        ":tangle /abs//y.txt",
        ":tangle ~/./n/../m.txt",
    ]
    .iter()
    .map(|args| format!("#+begin_src sh {args}\nx\n#+end_src\n"))
    .collect::<String>();
    let plan = planned(&text);
    let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(
        plan.target_set().paths(),
        paths(&[
            "/abs/y.txt",
            "/h/m.txt",
            "/w/d/a b.txt",
            "/w/d/a.txt",
            "/w/d/z.txt",
            "/w/up/x.txt",
        ])
    );
    let order: Vec<PathBuf> = plan.targets().iter().map(|t| t.path.clone()).collect();
    assert_eq!(
        order,
        paths(&[
            "/w/d/z.txt",
            "/w/d/a.txt",
            "/h/m.txt",
            "/w/up/x.txt",
            "/w/d/a b.txt",
            "/abs/y.txt",
        ])
    );
    let a = &plan.targets()[1];
    assert_eq!((a.blocks, a.bytes.as_slice()), (2, b"x\n\nx\n".as_slice()));

    // A scope writes fewer targets but the set stays the whole file's.
    let scoped = plan_in(&text, Scope::Block(line_start(&text, 2))).expect("a plan");
    assert_eq!(scoped.targets().len(), 1);
    assert_eq!(scoped.target_set(), plan.target_set());
}

#[test]
fn a_target_set_sorts_and_holds_each_path_once() {
    let set: TargetSet = ["/b", "/a/z", "/b", "/a"]
        .iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(set.len(), 3);
    assert_eq!(set.paths()[0], PathBuf::from("/a"));
    assert!(set.contains(Path::new("/a/z")));
    assert!(!set.contains(Path::new("/c")));
    assert!(TargetSet::default().is_empty());
}

#[test]
fn a_crlf_file_is_read_with_lf_line_breaks() {
    let text = "#+begin_src sh :tangle a.txt\r\nx\r\n  y\r\n#+end_src\r\n\
                #+begin_src sh :tangle b.txt\r\nz\r\n#+end_src\r\n";
    let plan = planned(text);
    assert_eq!(plan.targets()[0].bytes, b"x\n  y\n");
    let scoped = plan_in(text, Scope::Block(line_start(text, 6))).expect("a plan");
    assert_eq!(scoped.targets().len(), 1);
    assert_eq!(scoped.targets()[0].bytes, b"z\n");
}

#[test]
fn the_plan_is_pure() {
    // Targets that cannot exist here are planned all the same: nothing is read or written.
    let text = block(":mkdirp yes", "x").replace("a.txt", "/nonexistent/dir/a.txt");
    let plan = planned(&text);
    assert_eq!(
        plan.targets()[0].path,
        PathBuf::from("/nonexistent/dir/a.txt")
    );
    assert!(plan.targets()[0].mkdirp);
    assert!(!Path::new("/nonexistent/dir").exists());
}

#[test]
fn numbers_are_read_as_lisp_reads_them() {
    for yes in [
        "1", "-1", "+1", "1.", "1.5", ".5", "-.5", "1e3", "1.5e-3", "1.e3",
    ] {
        assert!(is_number(yes), "{yes}");
    }
    for no in [
        "", "e", "1e", "e1", "1-2", "+", "-", ".", "1.2.3", "0x1", "1a",
    ] {
        assert!(!is_number(no), "{no}");
    }
}

#[test]
fn modes_are_read_as_org_reads_them() {
    let text = |t: &str| super::mode::mode(&Value::Text(t.to_owned()));
    assert_eq!(text("o755"), Some(0o755));
    assert_eq!(text("O0750"), Some(0o750));
    assert_eq!(text("rwxr-x---"), Some(0o750));
    assert_eq!(text("u+x"), Some(0o744));
    assert_eq!(text("a=r"), Some(0o444));
    assert_eq!(text("go-r,u+x"), Some(0o700));
    assert_eq!(text("---------"), None);
    assert_eq!(text("o75"), None);
    assert_eq!(text("755"), None);
    let number = |t: &str| super::mode::mode(&Value::Number(t.to_owned()));
    assert_eq!(number("420"), Some(0o644));
    assert_eq!(number("7"), None);
    assert_eq!(number("512"), None);
    let lisp = |t: &str| super::mode::mode(&Value::Lisp(t.to_owned()));
    assert_eq!(lisp("(identity #o700)"), Some(0o700));
    assert_eq!(lisp("(identity #o7000)"), None);
    assert_eq!(lisp("#o700"), None);
}

#[test]
fn paths_are_made_as_org_makes_them() {
    let dir = Path::new("/w/d");
    let home = Path::new(HOME);
    // Compared as paths, which on Windows take either slash.
    let ok = |v: &str| target(v, dir, home);
    assert_eq!(ok("a"), Ok("/w/d/a".into()));
    assert_eq!(ok("~/a"), Ok("/h/a".into()));
    assert_eq!(ok("../../a"), Ok("/a".into()));
    assert_eq!(ok("x//y"), Ok("/w/d/x/y".into()));
    assert_eq!(ok("/x/./y"), Ok("/x/y".into()));
    assert_eq!(ok("../../../a"), Err(PathError::Unusual));
    assert_eq!(ok("a\0b"), Err(PathError::Unusual));
    assert_eq!(ok("~root/a"), Err(PathError::Unusual));
    assert_eq!(ok("a/."), Err(PathError::Directory));
    assert_eq!(ok("."), Err(PathError::Directory));
}
