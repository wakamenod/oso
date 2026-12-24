//! Tests of a Dockerfile's indentation rules (ADR 0349): the lines an instruction goes on over,
//! what `# escape=` names, heredocs, and what crafted text costs.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use crate::indent::tests::{new_lines, reindented};
use crate::indent::{Answer, Budget, LINE_LOOKBACK, Line, Settings, dockerfile};
use crate::rope::Rope;

/// The column a new line at the end of `text` goes to.
fn after(text: &str) -> usize {
    match new_lines(dockerfile, text, &[text.len()])[0] {
        Answer::Column(column) => column,
        Answer::Keep => panic!("{text:?}: kept"),
    }
}

#[test]
fn a_new_line_goes_in_once_and_then_follows_the_line_before() {
    for (text, column) in [
        ("FROM a", 0),
        ("RUN a \\", 4),
        ("RUN a \\  ", 4),
        ("RUN a \\\r", 4),
        ("RUN a \\\n  b \\", 2),
        ("RUN a \\\n    b \\\n        c \\", 8),
        ("RUN a \\\n    b", 0),
        // A backslash that another one escapes joins nothing.
        ("RUN a \\\\", 0),
        // Neither a comment nor a blank line ends an instruction that goes on.
        ("RUN a \\\n  # b", 4),
        ("RUN a \\\n  b \\\n# c \\", 2),
        ("RUN a \\\n\n", 4),
        ("# a \\", 0),
        ("\\", 4),
        ("", 0),
    ] {
        assert_eq!(after(text), column, "{text:?}");
    }
}

#[test]
fn escape_names_what_joins_lines() {
    for (text, column) in [
        ("# escape=`\nRUN a `", 4),
        ("# syntax=b\n#  Escape = `\nRUN a `", 4),
        ("# escape=`\nRUN a \\", 0),
        ("RUN a `", 0),
        // Only among the file's first lines, and only one of the two.
        ("# b\n# escape=`\nRUN a `", 0),
        ("\n# escape=`\nRUN a `", 0),
        ("FROM b\n# escape=`\nRUN a `", 0),
        ("# escape=x\nRUN a x", 0),
    ] {
        assert_eq!(after(text), column, "{text:?}");
    }
}

#[test]
fn an_existing_line_moves_only_to_the_margin_or_from_it() {
    let text = "  FROM a\nRUN a \\\nb \\\n  c \\\n# d\n         && e\n   COPY f g\n";
    assert_eq!(
        reindented(dockerfile, text),
        [
            Some(0),
            Some(0),
            Some(4),
            None,
            None,
            None,
            Some(0),
            Some(0)
        ]
    );
}

#[test]
fn a_heredoc_s_text_is_kept_and_what_follows_it_is_not() {
    for opened in [
        "RUN <<EOF",
        "run <<EOF",
        "ONBUILD RUN <<EOF",
        "RUN <<-EOF",
        "RUN <<'EOF'",
        "COPY <<\"EOF\" /a",
        "RUN 3<<EOF cat",
        "RUN a \\\n  <<EOF",
    ] {
        let rows = opened.lines().count();
        let answers = reindented(dockerfile, &format!("{opened}\n  a \\\nb\nEOF\n  RUN c\n"));
        assert_eq!(answers[rows..rows + 3], [None; 3], "{opened:?}");
        assert_eq!(answers[rows + 3], Some(0), "{opened:?}");
    }
    // `<<-` takes TABs before the name, and only it.
    let ended = |opened: &str| reindented(dockerfile, &format!("RUN {opened}\n\tEOF\n  a\n"))[2];
    assert_eq!((ended("<<-EOF"), ended("<<EOF")), (Some(0), None));
    // Two at once, one after the other.
    let two = reindented(dockerfile, "COPY <<A <<B /c\na\nA\nb\nB\n  d\n");
    assert_eq!(two[1..6], [None, None, None, None, Some(0)]);
}

#[test]
fn what_is_no_heredoc_opens_none() {
    for line in [
        "ENV a=<<EOF",
        "RUN a<<EOF",
        "RUN echo \"<<EOF\"",
        "RUN echo ' <<EOF '",
        "RUN cat <<<EOF",
        "RUN a << EOF",
        "# RUN <<EOF",
    ] {
        let answers = reindented(dockerfile, &format!("{line}\n  a\n"));
        assert_eq!(answers[1], Some(0), "{line:?}");
    }
    // A quote may go on over the lines of one instruction, and never into the next.
    assert_eq!(after("RUN echo \"a \\\n <<EOF\"\nRUN \"b\nENV c"), 0);
}

#[test]
fn a_new_line_in_a_heredoc_follows_the_line_before() {
    assert_eq!(after("RUN <<EOF\n"), 0);
    assert_eq!(after("RUN <<EOF\nif a; then\n    b"), 4);
    assert_eq!(after("RUN <<EOF\n    b\nEOF"), 0);
}

#[test]
fn a_heredoc_past_what_is_kept_leaves_every_line_after_it() {
    let many = (0..17).map(|n| format!("<<E{n} ")).collect::<String>();
    for text in [
        format!("RUN {many}\n  a\n"),
        format!("RUN <<{}\n  a\n", "E".repeat(65)),
    ] {
        assert_eq!(reindented(dockerfile, &text)[1], None);
    }
}

#[test]
fn a_line_far_down_is_kept_and_a_new_one_follows_the_line_before() {
    let text = format!(
        "{}RUN a \\\n  b \\\nc",
        "FROM a\n".repeat(LINE_LOOKBACK / 7 + 1)
    );
    let rope = Rope::from(text.as_str());
    let last = rope.line_count() - 1;
    let asked = [Line::Row(last), Line::New(text.len() - 2)];
    for (line, expected) in asked.into_iter().zip([Answer::Keep, Answer::Column(2)]) {
        let answers = dockerfile(&rope, Settings::default(), &[line], &mut Budget::new());
        assert_eq!(answers, [expected], "{line:?}");
    }
    // A pass from the start, as over a whole region, reads on to it.
    assert_eq!(reindented(dockerfile, &text)[last], Some(4));
}
