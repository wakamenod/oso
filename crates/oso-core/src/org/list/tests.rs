//! Tests that the lists here are Org 9.8's: every item of `corpus.txt`, which `corpus.el`
//! printed from `emacs -Q --batch` for synthetic documents, and no line as an item that Org
//! does not read as one.
//!
//! Must not depend on: `buffer`, `display_map` or the editor.

use super::*;

const CORPUS: &str = include_str!("corpus.txt");

/// What the corpus prints for the item at `start`: `START IND END BEFORE CHILD`.
fn described(rope: &Rope, outline: &Outline, start: usize) -> Option<String> {
    let list = list_at(rope, outline, start)?;
    let item = &list.items[list.at];
    let child = list.child(list.at).map_or("-".to_owned(), |child| {
        list.items[child].line.start.to_string()
    });
    Some(format!(
        "{} {} {} {} {child}",
        item.line.start,
        item.indent,
        item.end,
        list.end_before_blank(rope, list.at)
    ))
}

/// Every document of the corpus: its items are Org's, each as Org reads it.
#[test]
fn lists_are_read_as_org_reads_them_for_every_item_of_the_corpus() {
    let mut docs = Vec::new();
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        if let Some(text) = line.strip_prefix("doc ") {
            docs.push((text.replace("\\n", "\n").replace("\\t", "\t"), Vec::new()));
        } else {
            docs.last_mut()
                .expect("a doc line first")
                .1
                .push(line.to_owned());
        }
    }
    let (mut cases, mut wrong) = (0, Vec::new());
    for (text, want) in &docs {
        let rope = Rope::from(text.as_str());
        let outline = Outline::new(&rope);
        let got: Vec<String> = (0..rope.line_count())
            .map(|row| rope.line_start(row))
            .filter_map(|start| described(&rope, &outline, start))
            .collect();
        cases += want.len();
        if got != *want {
            wrong.push(format!("{text:?}\n  want {want:?}\n  got  {got:?}"));
        }
    }
    assert!(cases > 1000, "only {cases} items");
    assert!(
        wrong.is_empty(),
        "{} of {} documents differ:\n{}",
        wrong.len(),
        docs.len(),
        wrong.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
}
