//! Tests of Dockerfiles (ADR 0349): their captures, the commands Bash's grammar paints, heredocs,
//! edits that change what a heredoc is, stages, fences, and crafted text.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Property, String, Type,
};
use oso_core::syntax::{DefunKind, Splice};

use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use super::tests::{LONG, apply};
use super::{Document, Failure, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Every byte of the first `part` of `text` is `highlight`, or plain.
#[track_caller]
fn assert_all(document: &Document, text: &str, part: &str, highlight: Option<Highlight>) {
    let at = text.find(part).expect("a part of the text");
    let classes: Vec<_> = (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect();
    assert!(
        classes.iter().all(|class| *class == highlight),
        "{part:?} as {highlight:?}: {classes:?}"
    );
}

/// `text` as a Dockerfile, each part as said.
#[track_caller]
fn check(text: &str, parts: &[(&str, Option<Highlight>)]) {
    let document = highlighted(Language::Dockerfile, text);
    for (part, highlight) in parts {
        assert_all(&document, text, part, *highlight);
    }
}

#[test]
fn dockerfile_captures() {
    let text = "# syntax=docker/dockerfile:1\n\
        ARG VERSION=1.2 EMPTY=\n\
        from --platform=$OS rust:${VERSION} AS build\n\
        ENV A=\"b $C\" D=e\n\
        LABEL \"f.g\"='h'\n\
        COPY --from=build /i /j\n\
        EXPOSE 80/tcp\n\
        USER k:l\n\
        CMD [\"m\", \"n\"]\n";
    let document = highlighted(Language::Dockerfile, text);
    assert_runs(
        &runs(&document),
        &[
            ("# syntax=docker/dockerfile:1", Comment),
            ("ARG", Keyword),
            ("VERSION", Property),
            ("EMPTY", Property),
            ("from", Keyword),
            ("OS", Property),
            ("rust", Type),
            (":${", Constant),
            ("VERSION", Property),
            ("}", Constant),
            ("AS", Keyword),
            ("build", Function),
            ("ENV", Keyword),
            ("A", Property),
            ("\"b $", String),
            ("C", Property),
            ("\"", String),
            ("D", Property),
            ("LABEL", Keyword),
            ("\"f.g\"", Property),
            ("'h'", String),
            ("COPY", Keyword),
            ("EXPOSE", Keyword),
            ("80/tcp", Constant),
            ("USER", Keyword),
            ("CMD", Keyword),
            ("\"m\"", String),
            ("\"n\"", String),
        ],
    );
}

#[test]
fn a_command_in_shell_form_is_bash() {
    for instruction in [
        "RUN",
        "RUN --mount=type=cache,target=/x",
        "CMD",
        "ENTRYPOINT",
        "ONBUILD RUN",
        "HEALTHCHECK --interval=5s CMD",
    ] {
        let text = format!("FROM a\n{instruction} if [ $Q ]; then make c; fi\n");
        check(
            &text,
            &[
                ("if", Some(Keyword)),
                ("Q", Some(Property)),
                ("make", Some(Function)),
                ("fi", Some(Keyword)),
            ],
        );
    }
}

/// What Docker leaves out between joined lines is left out of what Bash reads: the words after it
/// are the same command's.
#[test]
fn joined_lines_are_one_command() {
    let text = "FROM a\nRUN apk add \\\n    # why\n    curl \\\n\n    wget \\\n  && make \"b \\\n  c\" \\\n    for\n";
    check(
        text,
        &[
            ("apk", Some(Function)),
            ("add", None),
            ("# why", Some(Comment)),
            ("curl", None),
            ("wget", None),
            ("make", Some(Function)),
            ("\"b ", Some(String)),
            ("  c\"", Some(String)),
            ("for", None),
        ],
    );
    let text = "# escape=`\nFROM a\nRUN dir `\n    b && make\n";
    check(
        text,
        &[
            ("dir", Some(Function)),
            ("b &", None),
            ("make", Some(Function)),
        ],
    );
}

/// An open quote in one command does not spoil the next.
#[test]
fn each_command_is_read_alone() {
    let text = "FROM a\nRUN echo $(b\nRUN make c\nCMD exec d\n";
    check(
        text,
        &[
            ("make", Some(Function)),
            ("CMD", Some(Keyword)),
            ("exec", Some(Function)),
        ],
    );
}

#[test]
fn a_heredoc_that_is_the_whole_command_is_a_script() {
    let script = |run: &str, body: &str| format!("FROM a\n{run}\n{body}EOF\nUSER z\n");
    let text = script("RUN <<EOF", "set -e # b\nmake c\n");
    check(
        &text,
        &[
            ("<<EOF", Some(String)),
            ("set", Some(Function)),
            ("# b", Some(Comment)),
            ("make", Some(Function)),
            (" c\n", None),
            ("USER", Some(Keyword)),
        ],
    );
    let text = script("RUN --network=none <<-\"EOF\"", "\tmake c\n\t");
    check(&text, &[("make", Some(Function))]);
    // In its interpreter's language, or plain.
    let text = script("RUN <<EOF", "#!/usr/bin/env python3\ndef f(): pass\n");
    check(&text, &[("def", Some(Keyword)), ("pass", Some(Keyword))]);
    let text = script("RUN <<EOF", "#!/usr/bin/perl\nif (/a/) {}\n");
    check(&text, &[("if", Some(Keyword)), ("/a/", Some(String))]);
    let text = script("RUN <<EOF", "#!/usr/bin/awk -f\nif (1) {}\n");
    check(&text, &[("if (1) {}", None)]);
}

#[test]
fn any_other_heredoc_is_a_string() {
    for run in [
        "RUN cat <<EOF > /b",
        "RUN bash <<EOF",
        "COPY <<EOF /b",
        "ADD <<EOF /b",
    ] {
        let text = format!("FROM a\n{run}\nif x; then\nEOF\nUSER z\n");
        check(
            &text,
            &[("if x; then", Some(String)), ("USER", Some(Keyword))],
        );
    }
    // The command around the marker is Bash's still.
    check(
        "FROM a\nRUN cat <<EOF > /b && make c\nd\nEOF\n",
        &[
            ("cat", Some(Function)),
            ("make", Some(Function)),
            ("d", Some(String)),
        ],
    );
}

/// An edit of the command's line changes its heredoc's highlights, lines below.
#[test]
fn an_edit_above_a_heredoc_paints_it_again() {
    let text = "FROM a\nRUN <<EOF\nx\nmake b\nEOF\n";
    let mut document = highlighted(Language::Dockerfile, text);
    assert_all(&document, text, "make", Some(Function));
    let at = text.find("<<").unwrap();
    let splice = Splice {
        start: at,
        old_len: 0,
        new_len: 4,
    };
    let after = apply(&Rope::from(text), &[(splice, "cat ".to_owned())]);
    document.edit(&[splice], &after);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    assert_all(&document, &after.to_string(), "make b", Some(String));
}

/// An instruction past the limit keeps its own colours, and its command is plain.
#[test]
fn a_long_commands_text_is_plain() {
    for (words, class) in [(100, Some(Function)), (3000, None)] {
        let text = format!(
            "FROM a\nRUN make b{}\nUSER c\n",
            " \\\n  dddd".repeat(words)
        );
        check(
            &text,
            &[
                ("RUN", Some(Keyword)),
                ("make", class),
                ("USER", Some(Keyword)),
            ],
        );
    }
}

#[test]
fn dockerfile_fences_take_its_grammar() {
    for tag in ["dockerfile", "Docker", "containerfile"] {
        let text = format!("Text.\n\n```{tag}\nFROM a\nRUN make b\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        // The command is plain: code in a fence's code is not parsed again.
        assert_runs(&runs, &[("FROM", Keyword), ("a", Type), ("RUN", Keyword)]);
    }
}

/// Crafted texts on which the scanner reads on from many places: a byte is read a bounded number
/// of times, however long the text is.
#[test]
fn crafted_dockerfiles_are_read_a_bounded_number_of_times() {
    let name = "N".repeat(600);
    for atom in [
        "RUN <<A \n",
        "RUN <<\"",
        "RUN a <<A <<B <<C\n",
        "RUN a \\\n",
        "RUN a \\\n# b\n",
        "# b\n",
        "\\\n",
        "RUN [\"a\",\n",
        "ENV A=\"$",
        "ENV A=${B:-",
        name.as_str(),
    ] {
        let read = |bytes: usize| {
            let text = format!("FROM a\n{}", atom.repeat(bytes / atom.len()));
            bytes_read(Language::Dockerfile, &text)
        };
        let (short, long) = (read(8 << 10), read(16 << 10));
        assert!(long <= 3 * short, "{atom:?}: {short}, then {long}");
    }
}

/// A stage lasts to the next, less the blank lines and the comment above that one, and is named by
/// its `AS` or its image.
#[test]
fn a_dockerfiles_stages_end_before_the_next() {
    let text =
        "ARG A\n# B.\nFROM b:1 AS c\nRUN d\n# e\n\n# F.\n# G.\nfrom $A\n\nRUN <<H\nFROM i\nH\n\n";
    let mut document = highlighted(Language::Dockerfile, text);
    let stages = |document: &Document| -> Vec<_> {
        let text = document.text.to_string();
        document
            .defuns()
            .iter()
            .map(|defun| {
                (
                    defun.kind,
                    text[defun.name.clone()].to_owned(),
                    text[defun.range.clone()].to_owned(),
                )
            })
            .collect()
    };
    let stage = |name: &str, text: &str| (DefunKind::Module, name.to_owned(), text.to_owned());
    let last = stage("$A", "from $A\n\nRUN <<H\nFROM i\nH");
    assert_eq!(
        stages(&document),
        [stage("c", "FROM b:1 AS c\nRUN d\n# e"), last.clone()]
    );
    // An edit inside a stage, away from its `FROM`.
    let splice = Splice {
        start: text.find("# e").unwrap(),
        old_len: 0,
        new_len: 6,
    };
    let after = apply(&document.text, &[(splice, "RUN j\n".to_owned())]);
    document.edit(&[splice], &after);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    assert_eq!(
        stages(&document),
        [stage("c", "FROM b:1 AS c\nRUN d\nRUN j\n# e"), last]
    );
}

/// The one crafted text found whose cost grows with the square of its length: a heredoc's name
/// with an escaped line break, on every line, is read to the end from each. The parse limits stop
/// it (ADR 0111), and the file stays plain.
#[test]
fn heredoc_names_over_lines_are_stopped_by_the_limits() {
    let text = "<<\\\n".repeat(1 << 18);
    let mut document = Document::new(Language::Dockerfile, Rope::from(text.as_str()));
    let limit = Duration::from_millis(100);
    document.limits = (limit, limit, limit);
    let mut queries = Queries::new();
    let mut slices = 0;
    let done = loop {
        slices += 1;
        match document.highlight(&mut queries, &[], Duration::from_millis(20), wall) {
            Highlighted::Paused if slices < 100 => {}
            done => break done,
        }
    };
    assert_eq!(done, Highlighted::Failed(Failure::TooSlow));
    assert!(runs(&document).is_empty());
}
