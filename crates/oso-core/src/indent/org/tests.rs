//! Tests that Org's indentation rule gives each line the column Org 9.8 gives it: every
//! `indent` and `ret` record of `corpus.txt`, which `corpus.el` printed from
//! `emacs -Q --batch` for generated documents.
//!
//! Must not depend on: `buffer`, `editor` or anything that runs.

use super::*;

const CORPUS: &str = include_str!("corpus.txt");

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A document of the corpus with what Emacs did on it.
struct Doc {
    text: String,
    /// The element at each row's start.
    kinds: Vec<String>,
    indent: Vec<(usize, usize)>,
    ret: Vec<(usize, usize)>,
    /// Each row's column after `C-M-\` over all of it.
    region: Vec<usize>,
}

fn docs() -> Vec<Doc> {
    let mut docs: Vec<Doc> = Vec::new();
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "doc" => docs.push(Doc {
                text: unescape(&line[4..]),
                kinds: Vec::new(),
                indent: Vec::new(),
                ret: Vec::new(),
                region: Vec::new(),
            }),
            "region" => {
                if let Some(doc) = docs.last_mut() {
                    doc.region = words[1..]
                        .iter()
                        .map(|word| word.parse().unwrap())
                        .collect();
                }
            }
            "elem" if words[2] == "bol" => {
                if let Some(doc) = docs.last_mut() {
                    doc.kinds.push(words[3].to_owned());
                }
            }
            "indent" | "ret" => {
                let pair = (words[1].parse().unwrap(), words[2].parse().unwrap());
                if let Some(doc) = docs.last_mut() {
                    if words[0] == "indent" {
                        doc.indent.push(pair)
                    } else {
                        doc.ret.push(pair)
                    }
                }
            }
            _ => {}
        }
    }
    docs
}

fn report(what: &str, cases: usize, wrong: &[String]) {
    assert!(cases > 1000, "only {cases} {what} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} {what} cases differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Whether row `row` is a code line of a src block, which Org indents by the block's language.
fn in_src_code(doc: &Doc, row: usize) -> bool {
    let lines: Vec<&str> = doc.text.split('\n').collect();
    doc.kinds[row] == "src-block"
        && !lines[row]
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("#+begin_src")
        && !lines[row]
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("#+end_src")
}

#[test]
fn every_line_takes_the_column_org_indent_line_gave_it() {
    let (mut cases, mut wrong) = (0, Vec::new());
    for doc in docs() {
        let rope = Rope::from(doc.text.as_str());
        let lines: Vec<&str> = doc.text.split('\n').collect();
        for &(row, want) in &doc.indent {
            if in_src_code(&doc, row) {
                continue;
            }
            let answer = answers(&rope, &[Line::Row(row)], &mut Budget::new())[0];
            let got = match answer {
                Answer::Column(column) => column,
                Answer::Keep => indentation(lines[row]),
            };
            cases += 1;
            if got != want {
                wrong.push(format!(
                    "{:?} row {row} ({}): want {want}, got {got}",
                    doc.text, doc.kinds[row]
                ));
            }
        }
    }
    report("indent", cases, &wrong);
}

#[test]
fn every_new_line_takes_the_column_org_gave_it_after_ret() {
    let (mut cases, mut wrong) = (0, Vec::new());
    for doc in docs() {
        let rope = Rope::from(doc.text.as_str());
        let lines: Vec<&str> = doc.text.split('\n').collect();
        for &(row, want) in &doc.ret {
            // In a table `RET` goes to the next row; in a src block the code is the language's.
            let next_src = row + 1 < doc.kinds.len() && in_src_code(&doc, row + 1);
            let begin_src = lines[row]
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("#+begin_src");
            if doc.kinds[row].starts_with("table")
                || in_src_code(&doc, row)
                || next_src
                || begin_src
            {
                continue;
            }
            let at = rope.line_end(row);
            let answer = answers(&rope, &[Line::New(at)], &mut Budget::new())[0];
            let got = match answer {
                Answer::Column(column) => column,
                Answer::Keep => 0,
            };
            cases += 1;
            if got != want {
                wrong.push(format!(
                    "{:?} row {row} ({}): want {want}, got {got}",
                    doc.text, doc.kinds[row]
                ));
            }
        }
    }
    report("ret", cases, &wrong);
}

#[test]
fn c_m_backslash_over_all_of_it_leaves_every_line_where_org_indent_region_did() {
    let (mut cases, mut wrong) = (0, Vec::new());
    for doc in docs() {
        let rope = Rope::from(doc.text.as_str());
        let lines: Vec<&str> = doc.text.split('\n').collect();
        let mut columns: Vec<usize> = lines.iter().map(|line| indentation(line)).collect();
        let changed = region(&rope, 0..rope.len(), &mut Budget::new()).expect("within the budget");
        for (row, column) in changed {
            columns[row] = column;
        }
        let mut differs = Vec::new();
        for (row, &want) in doc.region.iter().enumerate() {
            if in_src_code(&doc, row) {
                continue;
            }
            cases += 1;
            if columns[row] != want {
                differs.push(format!(
                    "row {row} ({}): want {want}, got {}",
                    doc.kinds[row], columns[row]
                ));
            }
        }
        if !differs.is_empty() {
            wrong.push(format!("{:?}\n  {}", doc.text, differs.join("\n  ")));
        }
    }
    report("region", cases, &wrong);
}

/// A `TAB` deep in a section of 20,000 list items and paragraphs reads the section once:
/// well under a second in a debug build alone; the bound leaves room for a loaded machine.
#[test]
fn a_tab_in_a_large_section_reads_it_once() {
    let mut text = String::from("* H\n");
    for index in 0..10_000 {
        text.push_str(&format!("- item {index}\n    body {index}\n"));
    }
    let rope = Rope::from(text.as_str());
    let started = std::time::Instant::now();
    let answers = answers(
        &rope,
        &[Line::Row(20_000), Line::New(rope.len() - 1)],
        &mut Budget::new(),
    );
    // The body line goes to the item's text; a new line after it keeps its column, as in Org.
    assert_eq!(answers, [Answer::Column(2), Answer::Column(4)]);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

/// `C-M-\` over a section of 2,000 paragraphs each indented wrong reads the section again
/// after each, as Org does, until the budget runs out: it answers or refuses in bounded time.
#[test]
fn a_region_of_many_wrong_paragraphs_costs_its_budget_at_most() {
    let mut text = String::from("* H\n");
    for index in 0..2_000 {
        text.push_str(&format!("   paragraph {index}\n\n"));
    }
    let rope = Rope::from(text.as_str());
    let started = std::time::Instant::now();
    let changed = region(&rope, 0..rope.len(), &mut Budget::with_limit(6 << 20));
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    if let Some(changed) = changed {
        assert_eq!(changed.len(), 2_000);
    }
}

/// `RET` at the end of a text with no line break at its end, which the corpus never has: the
/// columns `emacs -Q --batch` gave.
#[test]
fn a_new_line_at_the_texts_end_reads_the_element_before_it() {
    for (text, want) in [
        ("* H\n- a", 2),
        ("* H\ntext", 0),
        ("* H\n:LOG:\nx", 0),
        ("- a\n  - b", 4),
        ("* H\n#+begin_quote\nx", 0),
    ] {
        let rope = Rope::from(text);
        let answer = answers(&rope, &[Line::New(rope.len())], &mut Budget::new());
        assert_eq!(answer, [Answer::Column(want)], "{text:?}");
    }
}
