//! Tests of the LaTeX reader (ADR 0389): commands, environments, math, text as it stands, what is being typed, and what
//! an outline lists.
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::Token::*;
use super::*;
use crate::test_time::costs_its_length;

/// Each piece of `text`, but braces, with what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let mut end = 0;
        state.read(line, |range, token| {
            assert!(end <= range.start && range.start < range.end, "{line:?}");
            end = range.end;
            out.push((&line[range], token));
        });
    }
    out.retain(|(_, token)| !matches!(token, Open | Close));
    out
}

fn listed(text: &str) -> Vec<(&str, &str)> {
    let (mut state, mut open, mut found, mut start) = (State::default(), Vec::new(), Vec::new(), 0);
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open);
    found.sort_by_key(|one| one.range.start);
    found
        .iter()
        .map(|one| (&text[one.name.clone()], &text[one.range.clone()]))
        .collect()
}

#[test]
fn commands_environments_and_what_they_name() {
    assert_eq!(
        pieces(
            "\\documentclass[a4paper]{article} % 50\\% of\n\\usepackage{amsmath,tikz}\n\\begin{document}\nOf 5\\% see~\\ref{fig:one} and \\citep[p.~2]{knuth}, \\emph{so}.\\\\[2pt]\n\\href{http://a.b/%20c}{it}\n\\end{document}\n"
        ),
        [
            ("\\documentclass", Command),
            ("article", Key),
            ("% 50\\% of", Comment),
            ("\\usepackage", Command),
            ("amsmath,tikz", Key),
            ("\\begin", Begin),
            ("document", Environment),
            ("\\%", Command),
            ("\\ref", Command),
            ("fig:one", Key),
            ("\\citep", Command),
            ("knuth", Key),
            ("\\emph", Command),
            ("\\\\", Command),
            ("\\href", Command),
            ("http://a.b/%20c", Key),
            ("\\end", End),
            ("document", Environment),
        ]
    );
}

#[test]
fn math() {
    assert_eq!(
        pieces(
            "a $x_1 \\le \\text{if $n$ is} y$ b \\(z\\) costs \\$5\n$$ a\nb $$ c\n\\[ d \\]\n\\begin{align*}\n  e &= f \\\\\n\n\\end{align*} g\n"
        ),
        [
            ("$", Math),
            ("x_1 ", Math),
            ("\\le", Command),
            (" ", Math),
            ("\\text", Command),
            (" y", Math),
            ("$", Math),
            ("\\(", Math),
            ("z", Math),
            ("\\)", Math),
            ("\\$", Command),
            ("$$", Math),
            (" a", Math),
            ("b ", Math),
            ("$$", Math),
            ("\\[", Math),
            (" d ", Math),
            ("\\]", Math),
            ("\\begin", Begin),
            ("align*", Environment),
            ("  e &= f ", Math),
            ("\\\\", Command),
            ("\\end", End),
            ("align*", Environment),
        ]
    );
}

#[test]
fn text_as_it_stands() {
    assert_eq!(
        pieces(
            "\\verb|$a%| b \\lstinline[x=y]{c{d}} \\mintinline{rust}+e+\n\\begin{lstlisting}[language=C]\nint $a; % \\end{verbatim}\n\\end{lstlisting} f\n\\begin{verbatim*}\n\\end{verbatim}\n\\end{verbatim*}\n"
        ),
        [
            ("\\verb", Command),
            ("|$a%|", Verbatim),
            ("\\lstinline", Command),
            ("{c{d}}", Verbatim),
            ("\\mintinline", Command),
            ("+e+", Verbatim),
            ("\\begin", Begin),
            ("lstlisting", Environment),
            ("[language=C]", Verbatim),
            ("int $a; % \\end{verbatim}", Verbatim),
            ("\\end", End),
            ("lstlisting", Environment),
            ("\\begin", Begin),
            ("verbatim*", Environment),
            ("\\end{verbatim}", Verbatim),
            ("\\end", End),
            ("verbatim*", Environment),
        ]
    );
}

#[test]
fn packages_and_their_names() {
    assert_eq!(
        pieces(
            "\\def\\@foo#1{\\bar@baz}\n\\tl_new:N \\l_my_tl\n\\ExplSyntaxOn\n\\tl_new:N\n\\ExplSyntaxOff\n\\renewcommand\\section{\\x}\n"
        ),
        [
            ("\\def", Command),
            ("\\@foo", Command),
            ("\\bar@baz", Command),
            ("\\tl", Command),
            ("\\l", Command),
            ("\\ExplSyntaxOn", Command),
            ("\\tl_new:N", Command),
            ("\\ExplSyntaxOff", Command),
            ("\\renewcommand", Command),
            ("\\section", Command),
            ("\\x", Command),
        ]
    );
}

/// An environment of text as it stands that the document defines is one from there on.
#[test]
fn a_document_may_define_text_as_it_stands() {
    let text = "\\begin{rust}\n$\n\\end{rust}\n\n\\lstnewenvironment{rust}[1][]{\\lstset{#1}}{}\n\\newminted{python}{x}\n\\newminted[c]{cpp}{}\n\\begin{rust}\n$%\n\\end{rust}\n\\begin{pythoncode}\n\\x\n\\end{pythoncode}\n\\begin{c}\n{\n\\end{c}\n";
    let found: Vec<_> = (pieces(text).into_iter())
        .filter(|(_, token)| matches!(token, Verbatim | Math))
        .collect();
    assert_eq!(
        found,
        [
            ("$", Math),
            ("$%", Verbatim),
            ("\\x", Verbatim),
            ("{", Verbatim)
        ]
    );
}

/// So are 32 of them; a further one is ordinary text.
#[test]
fn a_document_may_define_32_of_them() {
    let names: String = (0..33)
        .map(|at| format!("\\lstnewenvironment{{e{at}}}{{}}{{}}\n"))
        .collect();
    for (at, found) in [(0, Verbatim), (31, Verbatim), (32, Command)] {
        let text = format!("{names}\\begin{{e{at}}}\n\\x\n");
        assert_eq!(pieces(&text).last(), Some(&("\\x", found)), "{at}");
    }
}

/// The braces that math stands in end it, as where a macro holds half of it.
#[test]
fn math_ends_with_the_braces_it_stands_in() {
    assert_eq!(
        pieces("\\def\\a{\\b $\\c}\n\\emph{$x_{1}$ d}\n"),
        [
            ("\\def", Command),
            ("\\a", Command),
            ("\\b", Command),
            ("$", Math),
            ("\\c", Command),
            ("\\emph", Command),
            ("$", Math),
            ("x_", Math),
            ("{", Math),
            ("1", Math),
            ("}", Math),
            ("$", Math),
        ]
    );
}

/// One being typed spoils nothing past the next blank line.
#[test]
fn what_is_typed_ends_with_its_paragraph() {
    for typed in [
        "a $x",
        "$$ x",
        "\\( x",
        "\\[ x",
        "\\section{A",
        "$ \\text{ a",
        "\\verb|a",
        "\\begin{",
        "\\cite{a",
    ] {
        let text = format!("{typed}\n\nso \\emph{{b}}\n");
        assert_eq!(
            pieces(&text).last(),
            Some(&("\\emph", Command)),
            "{typed:?}"
        );
    }
}

#[test]
fn an_outline_has_the_sections() {
    let text = "\\begin{document}\n\\part{One}\n\\section*{Of \\LaTeX{} and\n  more}\na $b$\n\\subsection[c]{D}\ne\n\\section{F} g\n\\end{document}\nh\n";
    assert_eq!(
        listed(text),
        [
            (
                "One",
                "\\part{One}\n\\section*{Of \\LaTeX{} and\n  more}\na $b$\n\\subsection[c]{D}\ne\n\\section{F} g"
            ),
            (
                "Of \\LaTeX{} and\n  more",
                "\\section*{Of \\LaTeX{} and\n  more}\na $b$\n\\subsection[c]{D}\ne"
            ),
            ("D", "\\subsection[c]{D}\ne"),
            ("F", "\\section{F} g"),
        ]
    );
}

#[test]
fn sections_on_one_line_and_a_title_being_typed() {
    assert_eq!(
        listed("\\section{A}b\\section{C} d\\end{document}\n"),
        [("A", "\\section{A}b"), ("C", "\\section{C} d")]
    );
    // A title goes on to the blank line, whatever it holds.
    let typed = "\\section{A \\end{document}\n\n\\emph{b}\n\\section{C}\n";
    let names: Vec<_> = listed(typed).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["A \\end{document", "C"]);
}

/// Each opener that never closes, again and again, on one line and on many.
#[test]
fn a_text_costs_its_length() {
    for part in [
        "a ",
        "$",
        "$$",
        "{",
        "}",
        "[",
        "\\",
        "\\(",
        "\\[",
        "\\a",
        "\\a{",
        "\\cite[",
        "\\cite{",
        "\\section[",
        "\\section{",
        "\\begin",
        "\\begin{",
        "\\begin{verbatim}",
        "\\end{",
        "\\verb|",
        "\\lstinline{",
        "\\text{",
        "$\\text{",
        "%",
        "é",
    ] {
        for broken in ["", "\n"] {
            let text = |half: usize| format!("{part}{broken}").repeat(400_000 / part.len() / half);
            costs_its_length(
                Duration::from_secs(2),
                format!("{part:?} {broken:?}"),
                text,
                |text| listed(text).len(),
            );
        }
    }
}

proptest! {
    /// Whatever a text holds, its pieces ascend, are apart and end on characters.
    #[test]
    fn pieces_are_whole_and_in_order(
        parts in prop::collection::vec(prop::sample::select(vec![
            "a", "{", "}", "[", "]", "$", "$$", "%", "\\", "\\(", "\\)", "\\[", "\\]", "\\section", "\\part*", "\\begin", "\\end", "{align}",
            "{verbatim}", "{document}", "\\text", "\\verb", "|", "\\ref", "\\url", "*", " ", "\n", "\n\n", "é", "@", "\\ExplSyntaxOn", "_",
        ]), 0..40)
    ) {
        let text = parts.concat();
        prop_assert!(pieces(&text).len() <= text.len());
        for (name, whole) in listed(&text) {
            prop_assert!(whole.contains(name));
        }
    }
}
