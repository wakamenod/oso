//! Tests that `TAB` at an empty heading's end changes its level as Org 9.8 does: every case
//! of `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for synthetic outlines.
//!
//! Must not depend on: `buffer`, `display_map` or the editor.

use super::*;

const CORPUS: &str = include_str!("corpus.txt");

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\t", "\t")
}

/// `count` `TAB`s at `at` in `text`: the text and the cursor after them, and what the last
/// did: `-` for a change of level, or `cycle` where the level stays and Org cycles the
/// heading instead.
fn tabs(text: &str, at: usize, count: usize) -> (String, usize, &'static str) {
    let mut text = text.to_owned();
    let mut at = at;
    let mut did = "-";
    for _ in 0..count {
        let rope = Rope::from(text.as_str());
        let outline = Outline::new(&rope);
        match cycle_level(&rope, &outline, at) {
            Some(change) => {
                text.replace_range(change.range, &change.text);
                at = change.cursor;
                did = "-";
            }
            None => did = "cycle",
        }
    }
    (text, at, did)
}

/// Every case of the corpus: the text and the cursor after one to five `TAB`s at the line's
/// end, and two with the cursor right after the stars.
#[test]
fn tab_at_an_empty_heading_changes_its_level_as_org_did_for_every_case_of_the_corpus() {
    let mut doc = String::new();
    let mut at = 0;
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let mut words = line.splitn(5, ' ');
        let word = words.next().unwrap_or_default();
        match word {
            "doc" => doc = unescape(&line[4..]),
            "at" => at = line[3..].parse().expect("an offset"),
            "tab" | "stars" => {
                let count: usize = words.next().unwrap().parse().unwrap();
                let point: usize = words.next().unwrap().parse().unwrap();
                let said = words.next().unwrap();
                let want = unescape(words.next().unwrap_or_default());
                let start = if word == "tab" {
                    at
                } else {
                    let line_start = doc[..at].rfind('\n').map_or(0, |i| i + 1);
                    line_start + doc[line_start..].bytes().take_while(|&b| b == b'*').count()
                };
                let (text, cursor, did) = tabs(&doc, start, count);
                cases += 1;
                // Where Org cycled the heading instead, the level is what the TABs before
                // left; only the text and cursor are compared then.
                let cycled = said != "-";
                if text != want || (!cycled && cursor != point) || (did == "cycle") != cycled {
                    wrong.push(format!(
                        "{doc:?} {word} x{count}: want {point} {said} {want:?}, got {cursor} {did} {text:?}"
                    ));
                }
            }
            _ => panic!("an unknown line: {line}"),
        }
    }
    assert!(cases > 1000, "only {cases} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} cases differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
