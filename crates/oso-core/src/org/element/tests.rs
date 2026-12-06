//! Tests that the elements read around each line are Org 9.8's: every element of
//! `indent/org/corpus.txt`, which `indent/org/corpus.el` printed from `emacs -Q --batch`, at
//! each line's start and end.
//!
//! Must not depend on: `buffer`, `display_map` or the editor.

use super::*;

const CORPUS: &str = include_str!("../../indent/org/corpus.txt");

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

fn offset(at: Option<usize>) -> String {
    at.map_or_else(|| "-".to_owned(), |at| at.to_string())
}

/// The element at `pos` as the corpus prints it, a headline's end and contents' end, which
/// lie past the section, left out.
fn printed(section: &Section, pos: usize) -> String {
    let path = section.at(pos);
    let Some((element, parents)) = path.split_last() else {
        return "none".to_owned();
    };
    let headline = element.kind == Kind::Headline;
    let parents: Vec<String> = parents
        .iter()
        .rev()
        .map(|parent| {
            let end = if parent.kind == Kind::Headline {
                "?".to_owned()
            } else {
                parent.end.to_string()
            };
            format!("{}:{}:{end}", parent.kind.name(), parent.begin)
        })
        .collect();
    let contents = element.contents.clone();
    format!(
        "{} {} {} {} {} {} {}",
        element.kind.name(),
        element.begin,
        element.post_affiliated,
        if headline {
            "?".to_owned()
        } else {
            offset(contents.as_ref().map(|c| c.start))
        },
        if headline {
            "?".to_owned()
        } else {
            offset(contents.as_ref().map(|c| c.end))
        },
        if headline {
            "?".to_owned()
        } else {
            element.end.to_string()
        },
        if parents.is_empty() {
            "-".to_owned()
        } else {
            parents.join("/")
        }
    )
}

/// The corpus's line, a headline's ends left out as [`printed`] leaves them.
fn expected(words: &[&str]) -> String {
    let headline = words[0] == "headline";
    let parents: Vec<String> = if words[6] == "-" || headline {
        Vec::new()
    } else {
        let mut seen_headline = false;
        words[6]
            .split('/')
            .take_while(|parent| {
                // The headlines above the section's own are not read.
                let first = !seen_headline;
                seen_headline |= parent.starts_with("headline:");
                first
            })
            .map(|parent| {
                let mut parts = parent.split(':');
                let (kind, begin) = (
                    parts.next().unwrap_or_default(),
                    parts.next().unwrap_or_default(),
                );
                let end = parts.next().unwrap_or_default();
                let end = if kind == "headline" { "?" } else { end };
                format!("{kind}:{begin}:{end}")
            })
            .collect()
    };
    format!(
        "{} {} {} {} {} {} {}",
        words[0],
        words[1],
        words[2],
        if headline { "?" } else { words[3] },
        if headline { "?" } else { words[4] },
        if headline { "?" } else { words[5] },
        if parents.is_empty() {
            "-".to_owned()
        } else {
            parents.join("/")
        }
    )
}

#[test]
fn the_element_at_every_lines_start_and_end_is_orgs() {
    let mut doc = String::new();
    let mut rope = Rope::from("");
    let mut starts: Vec<usize> = Vec::new();
    let (mut cases, mut wrong) = (0, Vec::new());
    let mut kinds: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let mut words = line.split(' ');
        match words.next().unwrap_or_default() {
            "doc" => {
                doc = unescape(&line[4..]);
                rope = Rope::from(doc.as_str());
                starts = std::iter::once(0)
                    .chain(doc.match_indices('\n').map(|(at, _)| at + 1))
                    .collect();
            }
            "elem" => {
                let row: usize = words.next().unwrap().parse().unwrap();
                let at = words.next().unwrap();
                let rest: Vec<&str> = words.collect();
                let pos = if at == "bol" {
                    starts[row]
                } else {
                    starts.get(row + 1).map_or(doc.len(), |next| next - 1)
                };
                let section = Section::read(&rope, bounds(&rope, pos));
                let got = printed(&section, pos);
                let want = expected(&rest);
                cases += 1;
                if got != want {
                    let seen = kinds.entry(rest[0].to_owned()).or_default();
                    *seen += 1;
                    if *seen <= 2 {
                        wrong.push(format!(
                            "{doc:?} row {row} {at} at {pos}:\n  want {want}\n  got  {got}"
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    assert!(cases > 10_000, "only {cases} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} differ, by kind {kinds:?}:\n{}",
        kinds.values().sum::<usize>(),
        wrong
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
