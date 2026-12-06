//! Tests that `TAB` on an empty list item moves it and writes its list as Org 9.8 does: every
//! case of `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for synthetic
//! lists.
//!
//! Must not depend on: `buffer`, `display_map` or the editor.

use super::*;

const CORPUS: &str = include_str!("corpus.txt");

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\t", "\t")
}

/// `count` `TAB`s at `at` in `text`, each after the last as Org's `last-command` sees it, up
/// to an error, which ends Emacs's keyboard macro: the text and the cursor after, and what
/// the last said, `-` for nothing.
fn tabs(text: &str, at: usize, count: usize) -> (String, usize, String) {
    let mut text = text.to_owned();
    let mut at = at;
    let mut state: Option<ItemCycle> = None;
    let mut said = "-".to_owned();
    for _ in 0..count {
        let rope = Rope::from(text.as_str());
        let outline = Outline::new(&rope);
        match cycle_item_indentation(&rope, &outline, &[at], 0, state.as_ref()) {
            None => {
                said = "not empty".to_owned();
                state = None;
            }
            Some(Err(error)) => {
                said = format!("ERROR_{}", error.replace(' ', "_"));
                break;
            }
            Some(Ok(moved)) => {
                for (range, new) in moved.edits.iter().rev() {
                    text.replace_range(range.clone(), new);
                }
                at = moved.cursors[0];
                state = moved.state;
                said = "-".to_owned();
            }
        }
    }
    (text, at, said)
}

/// Every case of the corpus: the text, the cursor and what Org said after one to four
/// `TAB`s at the empty item's line end.
#[test]
fn tab_on_an_empty_item_moves_it_as_org_did_for_every_case_of_the_corpus() {
    let mut doc = String::new();
    let mut at = 0;
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let mut words = line.splitn(5, ' ');
        match words.next().unwrap_or_default() {
            "doc" => doc = unescape(&line[4..]),
            "at" => at = line[3..].parse().expect("an offset"),
            "tab" => {
                let count: usize = words.next().unwrap().parse().unwrap();
                let point: usize = words.next().unwrap().parse().unwrap();
                let said = words.next().unwrap();
                let want = unescape(words.next().unwrap_or_default());
                let (text, cursor, got) = tabs(&doc, at, count);
                cases += 1;
                if text != want || cursor != point || got != said {
                    wrong.push(format!(
                        "{doc:?} x{count}:\n  want {point} {said} {want:?}\n  got  {cursor} {got} {text:?}"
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
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// An empty item after 20,000 items, half of them with a checked child under a boxed
/// parent: one `TAB` writes the whole list back, each item's end, bullet, box and lines read a
/// few times, not once for each item. Well under a second in a debug build run alone; the
/// bound leaves room for a loaded machine and still fails a cost that grows with the square.
#[test]
fn twenty_thousand_items_cost_little_for_a_tab() {
    let mut text = String::from("* H\n");
    for index in 0..10_000 {
        text.push_str(&format!(
            "{}. [ ] item {index}\n   - [X] child\n",
            index + 1
        ));
    }
    text.push_str("10001. \n");
    let rope = Rope::from(text.as_str());
    let outline = Outline::new(&rope);
    let at = text.len() - 1;
    let started = std::time::Instant::now();
    let moved = cycle_item_indentation(&rope, &outline, &[at], 0, None)
        .expect("an empty item")
        .expect("it moves");
    assert!(!moved.edits.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
