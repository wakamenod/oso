//! Tests of LaTeX's indentation rules (ADR 0389): what an environment holds, one whose lines stand flush, what never
//! moves, new lines, that a second time moves nothing, and a long text in time.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use proptest::prelude::*;

use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, latex};
use crate::rope::Rope;
use crate::test_time::within;

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The answers for every line of `text`, asked in one pass.
fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = latex(&rope, two(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` as a save leaves it.
fn moved(text: &str) -> String {
    let lines = text.split('\n').zip(answers(text));
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !line.trim().is_empty() => " ".repeat(column) + line.trim_start(),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Reindents `before` to `after`, and that to itself.
#[track_caller]
fn goes(before: &str, after: &str) {
    assert_eq!(moved(before), after);
    assert_eq!(moved(after), after, "a second time");
}

/// Text outside every environment, and so in `document`, stays where it is written.
#[test]
fn what_an_environment_holds_goes_one_level_in_and_document_s_none() {
    goes(
        "\\documentclass{a}\n  \\begin{document}\n\\section{A}\n   Text\n\\begin{figure}\n    \\centering\n\\begin{tabular}{ll}\n a & b \\\\\nc & d\n\\end{tabular}\n  \\end{figure}\n\\end{document}\n",
        "\\documentclass{a}\n  \\begin{document}\n\\section{A}\n   Text\n\\begin{figure}\n  \\centering\n  \\begin{tabular}{ll}\n    a & b \\\\\n    c & d\n  \\end{tabular}\n\\end{figure}\n\\end{document}\n",
    );
}

/// A line deeper than the first keeps its distance, whichever way the first one goes; an `\item` stands with the first.
#[test]
fn the_shape_of_what_an_environment_holds_stays() {
    goes(
        "\\begin{a}\n    \\b\n        {c}\n          {d}\n  e\n    \\end{a}\n",
        "\\begin{a}\n  \\b\n      {c}\n        {d}\n  e\n\\end{a}\n",
    );
    goes(
        "\\begin{a}\n \\b\n   {c}\n\\end{a}\n",
        "\\begin{a}\n  \\b\n    {c}\n\\end{a}\n",
    );
    goes(
        "\\begin{enumerate}\n\\item a\n  b\n    \\item c\n   d\n\\end{enumerate}\n",
        "\\begin{enumerate}\n\\item a\n  b\n\\item c\n   d\n\\end{enumerate}\n",
    );
}

/// By the first line that is neither blank nor a comment, whatever it starts with.
#[test]
fn an_environment_whose_first_line_stands_flush_keeps_its_lines_flush() {
    for first in [
        "text",
        "\\label{a}",
        "\\item b",
        "\\begin{c}\\end{c}",
        "{d}",
    ] {
        let before = format!("\\begin{{x}}\n\n  % e\n{first}\n  f\ng\n\\end{{x}}\n");
        let after = format!("\\begin{{x}}\n\n  % e\n{first}\n  f\ng\n\\end{{x}}\n");
        goes(&before, &after);
        let before = format!("\\begin{{x}}\n\n% e\n {first}\nf\n    g\n  \\end{{x}}\n");
        let after = format!("\\begin{{x}}\n\n% e\n  {first}\n  f\n     g\n\\end{{x}}\n");
        goes(&before, &after);
    }
}

/// Each environment goes by its own first line, wherever its `\begin` goes.
#[test]
fn a_mixed_file_moves_once() {
    goes(
        "\\begin{a}\n   b\n\\begin{c}\nd\n   e\n\\begin{f}\n      g\nh\n\\end{f}\n\\end{c}\n i\n\\end{a}\n   \\begin{j}\n k\n\\end{j}\n",
        "\\begin{a}\n  b\n  \\begin{c}\n  d\n     e\n  \\begin{f}\n    g\n    h\n  \\end{f}\n  \\end{c}\n  i\n\\end{a}\n   \\begin{j}\n   k\n   \\end{j}\n",
    );
}

/// What never moves, whatever stands around it.
#[test]
fn text_as_it_stands_math_and_what_is_laid_out_by_hand_stay() {
    for kept in [
        "\\begin{verbatim}\n a\n\n      b % \\end{x}\n   \\end{verbatim}",
        "\\begin{lstlisting}[language=C]\nint a;\n        {\n \\end{lstlisting}",
        "\\begin{minted}{python}\ndef f():\n    return 1\n\\end{minted}",
        "\\begin{comment}\n   \\begin{q}\n r\n  \\end{comment}",
        "\\begin{alltt}\n  a \\emph{b}\n c\n\\end{alltt}",
        "\\begin{rust}\nfn f() {\n    1\n\\end{rust}",
        "$$\n   a\n b\n     $$",
        "\\newcommand{\\q}[1]{%\nr\n       s #1",
        "\\emph{\n t\n      u",
    ] {
        let first = kept.split('\n').next().unwrap();
        let rest = &kept[first.len()..];
        let head = "\\lstnewenvironment{rust}{}{}\n\\begin{x}\n  y\n";
        let before = format!("{head}{kept}");
        assert_eq!(moved(&before), format!("{head}  {first}{rest}"), "{kept:?}");
    }
    // Lines in math stay, and the line of its end goes with its start.
    goes(
        "\\begin{x}\n  a\n\\begin{align*}\n      b &= c \\\\\n  &= d\n     \\begin{cases}\n e\n     \\end{cases}\n\\end{align*}\n\\[\n f\n\\]\n\\end{x}\n",
        "\\begin{x}\n  a\n  \\begin{align*}\n      b &= c \\\\\n  &= d\n     \\begin{cases}\n e\n     \\end{cases}\n  \\end{align*}\n  \\[\n f\n  \\]\n\\end{x}\n",
    );
    // `\verb` opens nothing, and an `\item`'s further lines may hang.
    goes(
        "\\begin{itemize}\n    \\item \\verb|\\begin{a}{| b\n          c\n \\item d\ne\n\\end{itemize}\n",
        "\\begin{itemize}\n  \\item \\verb|\\begin{a}{| b\n        c\n  \\item d\n  e\n\\end{itemize}\n",
    );
    // An `\end` with no `\begin`, and a group's own.
    goes("   \\end{a}\n", "   \\end{a}\n");
    goes(
        "\\newenvironment{a}{\\begin{b}}{\\end{b}}\nc\n",
        "\\newenvironment{a}{\\begin{b}}{\\end{b}}\nc\n",
    );
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    for (text, at) in [
        ("\\begin{a}|", 2),
        ("\\begin{document}|", 0),
        ("\\begin{a}\n  b|", 2),
        ("\\begin{a}\nb|", 0),
        ("\\begin{a}\n  \\begin{b}|", 4),
        ("\\begin{a}\n  b\n\\end{a}|", 0),
        ("\\begin{align}|", 2),
        ("\\begin{align}\n    a|", 4),
        ("\\[|", 2),
        ("\\begin{verbatim}\n      a|", 6),
        ("\\newcommand{\\a}{%|", 2),
        ("\\newcommand{\\a}{%\n   b|", 3),
        ("\\begin{itemize}\n  \\item a|", 2),
        ("a|", 0),
        ("   a|", 3),
        ("  \\begin{a}\n  \\end{a}|", 2),
    ] {
        let at_text = text.find('|').unwrap();
        let rope = Rope::from(text.replace('|', "").as_str());
        let answer = latex(&rope, two(), &[Line::New(at_text)], &mut Budget::new())[0];
        assert_eq!(answer, Answer::Column(at), "{text:?}");
    }
}

/// The answer for the line that holds `mark`, asked alone, as `TAB` does.
fn alone(text: &str, mark: &str) -> Answer {
    let rope = Rope::from(text);
    let row = text[..text.find(mark).unwrap()].matches('\n').count();
    latex(&rope, two(), &[Line::Row(row)], &mut Budget::new())[0]
}

/// A pass for one line starts at a section, and knows what the text before it defined and left open.
#[test]
fn a_line_past_a_section_is_told_as_from_the_text_s_start() {
    let filler = "a long line of text that no environment holds\n".repeat(200);
    for section in [
        "\\section{A}\n",
        "\\section{A}\n\\begin{q}\n  r\n\\end{q}\n\\section*{B}\n",
    ] {
        // What the document defined, before the section and far before it.
        for filler in ["", filler.as_str()] {
            let text = format!(
                "\\lstnewenvironment{{rust}}{{}}{{}}\n{filler}{section}\\begin{{rust}}\nfn f() {{\n      x\n{filler}   y\n   \\end{{rust}}\n"
            );
            for mark in ["fn f", "      x", "   y", "   \\end{rust}"] {
                assert_eq!(alone(&text, mark), Answer::Keep, "{mark}");
            }
        }
        // A section inside text as it stands is that text, and so is what follows it.
        let text = format!(
            "\\begin{{verbatim}}\n{section}\\begin{{a}}\n      x\n y\n  \\end{{a}}\n  \\end{{verbatim}}\n\\begin{{a}}\n z\n"
        );
        for mark in ["      x", " y\n", "  \\end{a}", "  \\end{verbatim}"] {
            assert_eq!(alone(&text, mark), Answer::Keep, "{mark}");
        }
        assert_eq!(alone(&text, " z"), Answer::Column(2));
        // And one in an environment leaves it open.
        let text = format!("\\begin{{a}}\n  b\n{section}c\n\\end{{a}}\n");
        assert_eq!(alone(&text, "c\n"), Answer::Column(2));
    }
}

/// Past what it reads of the text's start, a pass still knows what was defined there, as do those after it.
#[test]
fn what_a_preamble_defines_is_known_to_the_text_s_end() {
    let far = "a long line of text that no environment holds\n".repeat(LINE_LOOKBACK / 40);
    let code = "\\section{A}\n\\begin{rust}\nfn f() {\n      x\n   \\end{rust}\n";
    let text =
        format!("\\lstnewenvironment{{rust}}{{}}{{}}\n{code}{far}{code}{far}\\begin{{a}}\n{code}");
    let rope = Rope::from(text.as_str());
    let rows: Vec<_> = (text.split('\n').enumerate())
        .filter(|(_, line)| ["fn f() {", "      x", "   \\end{rust}"].contains(line))
        .map(|(row, _)| Line::Row(row))
        .collect();
    assert_eq!(rows.len(), 9);
    for &row in &rows {
        assert_eq!(
            latex(&rope, two(), &[row], &mut Budget::new()),
            [Answer::Keep]
        );
    }
    assert_eq!(
        latex(&rope, two(), &rows, &mut Budget::new()),
        [Answer::Keep; 9]
    );
}

#[test]
fn a_long_text_is_read_in_time() {
    for (case, text) in [
        ("blocks", "\\begin{a}\n  b\n\\end{a}\n".repeat(20_000)),
        ("steps", "\\begin{a}\n".repeat(40_000)),
        ("braces", "{".repeat(1 << 20)),
        ("ends", "\\end{a}\n".repeat(40_000)),
        (
            "text",
            "\\begin{verbatim}\n".to_owned() + &"b\n".repeat(80_000),
        ),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}

proptest! {
    /// Whatever a file holds, a second save moves nothing, and a save changes blanks at lines' starts alone.
    #[test]
    fn a_second_time_moves_nothing(
        lines in prop::collection::vec((0..5usize, prop::sample::select(vec![
            "\\begin{a}", "\\end{a}", "\\begin{itemize}", "\\end{itemize}", "\\item b", "c", "", "% d", "\\begin{align}", "\\end{align}", "\\[", "\\]",
            "$$", "{", "}", "\\e{", "f}", "[", "]", "\\g[", "\\begin{verbatim}", "\\end{verbatim}", "\\begin{document}", "\\end{document}", "\\section{h}",
            "\\begin{a}\\begin{a}", "\\end{a}\\begin{a}", "$i", "\\begin{a}{", "} \\end{a}", "\\section{j",
        ])), 0..30)
    ) {
        let text: Vec<_> = lines.iter().map(|(blanks, line)| " ".repeat(*blanks) + line).collect();
        let text = text.join("\n");
        let once = moved(&text);
        prop_assert_eq!(moved(&once), once.clone());
        prop_assert!(once.split('\n').map(str::trim_start).eq(text.split('\n').map(str::trim_start)));
        // In a file that a save leaves as it is, a line asked alone or with a few others stays too.
        let rope = Rope::from(once.as_str());
        let rows: Vec<_> = (0..rope.line_count()).step_by(3).map(Line::Row).collect();
        let few = latex(&rope, two(), &rows, &mut Budget::new());
        for (&row, few) in rows.iter().zip(few) {
            let Line::Row(at) = row else { continue };
            let all = answers(&once)[at];
            prop_assert_eq!(few, all, "{}", at);
            prop_assert_eq!(latex(&rope, two(), &[row], &mut Budget::new()), [all], "{}", at);
        }
    }
}
