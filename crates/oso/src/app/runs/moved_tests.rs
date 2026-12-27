//! Tests of where a run's line is after edits (ADR 0361, step 2b).
//!
//! Must not depend on: the editor or threads; one looks at a file of its own.

use proptest::prelude::*;

use super::*;

/// The line `line` of `then` in `now`.
fn went(then: &str, now: &str, line: usize) -> usize {
    let ops = compared(&then.into(), &now.into(), Duration::from_secs(10)).unwrap();
    moved(&ops, line)
}

#[test]
fn a_line_goes_where_it_moved_and_one_being_mended_stays_the_place() {
    let then = "fn a() {\n}\nfn b() {\n    bad()\n}\n";
    assert_eq!(went(then, then, 4), 4);
    assert_eq!(went(then, &format!("one\ntwo\n{then}"), 4), 6);
    let above_gone = "fn b() {\n    bad()\n}\n";
    assert_eq!(went(then, above_gone, 4), 2, "lines above deleted");
    let edited = then.replace("bad()", "good(1)");
    assert_eq!(went(then, &edited, 4), 4, "edited in place");
    let split = then.replace(
        "    bad()",
        "    let x = 1;\n    let y = 2;\n    good(x, y)",
    );
    assert_eq!(went(then, &split, 4), 4, "split into three");
    assert_eq!(went(then, &split, 5), 7, "and the one after it");
    let deleted = then.replace("    bad()\n", "");
    assert_eq!(went(then, &deleted, 4), 4, "what stands there now");
    let both = split.replace("fn a", "// new\nfn a");
    assert_eq!(went(then, &both, 4), 5, "with an edit above");
}

#[test]
fn a_line_that_was_only_indented_is_the_same_line() {
    let then = "fn a() {\n    one();\n    bad();\n}\n";
    let wrapped = "fn a() {\n    // Why.\n    if x {\n        one();\n        bad();\n    }\n}\n";
    assert_eq!(went(then, wrapped, 3), 5);
    assert_eq!(went("bad\n", "y\ny\ny\n\tbad\n", 1), 4);
}

#[test]
fn a_line_of_a_part_that_got_shorter_is_at_most_its_last() {
    assert_eq!(went("a\n1\n2\n3\nb\n", "a\nx\nb\n", 4), 2);
    assert_eq!(went("a\nb", "", 2), 1, "all gone");
    assert_eq!(went("a\nb\n", "x\na\nb\n", 99), 99, "past the end");
    assert_eq!(went("a\r\nb\r\n", "x\r\na\r\nb\r\n", 2), 3);
}

#[test]
fn a_comparison_past_its_deadline_tells_nothing() {
    let text = |of: &str| (0..5000).map(|n| format!("{of}{n}\n")).collect::<String>();
    let (then, now) = (text("a"), text("b"));
    assert_eq!(
        compared(&then[..].into(), &now[..].into(), Duration::ZERO),
        None
    );
}

#[test]
fn a_file_is_said_to_have_changed_by_its_buffer_or_by_its_stamp() {
    let file = std::env::temp_dir().canonicalize().unwrap();
    let file = file.join(format!("oso-run-moved-{}", std::process::id()));
    std::fs::write(&file, "x\n").unwrap();
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
    let settle = |open: Vec<RunOpen>, at| {
        let told = HashMap::from([(0, Told { line: 1, at })]);
        Settler::new(open, told).settle(0, &file)
    };
    let open = |then: Option<&str>| {
        vec![RunOpen {
            location: file.clone(),
            then: then.map(Into::into),
            now: "new\nx\n".into(),
        }]
    };
    let hour = Duration::from_secs(3600);
    let is = |line, changed| At { line, changed };
    assert_eq!(settle(Vec::new(), Some(modified + hour)), is(1, false));
    assert_eq!(settle(Vec::new(), Some(modified - hour)), is(1, true));
    assert_eq!(settle(Vec::new(), None), is(1, false));
    assert_eq!(
        settle(open(Some("x\n")), Some(modified - hour)),
        is(2, false)
    );
    assert_eq!(settle(open(None), Some(modified + hour)), is(1, true));
    std::fs::remove_file(&file).unwrap();
}

proptest! {
    /// A line that is the only one of its kind is never lost to lines put in around it.
    #[test]
    fn a_line_is_found_again_after_any_insertions(
        lines in proptest::collection::vec("[ab}]{0,2}", 1..30),
        puts in proptest::collection::vec((0usize..40, "[ab}]{0,2}"), 0..20),
        at in 0usize..30,
    ) {
        let mut then = lines;
        let at = at % then.len();
        "the place".clone_into(&mut then[at]);
        let mut now = then.clone();
        for (row, line) in puts {
            now.insert(row % (now.len() + 1), line);
        }
        let row = now.iter().position(|line| line == "the place").unwrap();
        prop_assert_eq!(went(&then.join("\n"), &now.join("\n"), at + 1), row + 1);
    }
}
