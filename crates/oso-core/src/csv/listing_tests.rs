//! Tests of a table's rows in a text of their own (ADR 0384, step 7).
//!
//! Must not depend on: `buffer`, `editor` or threads.

use proptest::prelude::*;

use super::*;

const SHOPS: &str =
    "shop,sales,note\nKobe,\"1,200\",\"a\nb\"\nOsaka,980,\nNara,n/a,x\nKyoto,1000,tea\n";

fn wanted(text: &str, order: Option<(usize, Direction)>, words: &str) -> Wanted {
    Wanted {
        text: Rope::from(text),
        form: Form {
            separator: Separator::Comma,
            header: true,
        },
        first: 0,
        order: order.into_iter().collect(),
        words: words.to_owned(),
        at: None,
    }
}

fn list(text: &str, order: Option<(usize, Direction)>, words: &str) -> Listed {
    wanted(text, order, words).list(&|| false).unwrap()
}

#[test]
fn rows_go_by_a_column_under_their_names() {
    let up = list(SHOPS, Some((1, Direction::Up)), "");
    let kobe = "Kobe,\"1,200\",\"a\nb\"\n";
    assert_eq!(
        up.text.to_string(),
        format!("shop,sales,note\nOsaka,980,\nKyoto,1000,tea\n{kobe}Nara,n/a,x\n")
    );
    let down = list(SHOPS, Some((1, Direction::Down)), "");
    assert_eq!(
        down.text.to_string(),
        format!("shop,sales,note\nNara,n/a,x\n{kobe}Kyoto,1000,tea\nOsaka,980,\n")
    );
    assert_eq!((up.len(), up.of), (4, 4));
}

#[test]
fn only_the_rows_with_the_words_are_there() {
    let found = list(SHOPS, None, "sales>=1000");
    assert_eq!(
        found.text.to_string(),
        "shop,sales,note\nKobe,\"1,200\",\"a\nb\"\nKyoto,1000,tea\n"
    );
    assert_eq!((found.len(), found.of), (2, 4));
    let none = list(SHOPS, Some((0, Direction::Up)), "nothing");
    assert_eq!(none.text.to_string(), "shop,sales,note\n");
    assert!(none.len() == 0 && none.row_at(3).is_none());
}

/// The line that names the separator, blank lines before the names, and line breaks stay; a last row with none gets
/// the text's.
#[test]
fn what_is_before_the_rows_stays_and_each_row_has_a_break() {
    let text = "sep=,\r\n\r\nn\r\n2\r\n1";
    let mut wanted = wanted(text, Some((0, Direction::Up)), "");
    wanted.first = 9;
    let listed = wanted.list(&|| false).unwrap();
    assert_eq!(listed.text.to_string(), "sep=,\r\n\r\nn\r\n1\r\n2\r\n");
    wanted.form.header = false;
    let listed = wanted.list(&|| false).unwrap();
    assert_eq!(listed.text.to_string(), "sep=,\r\n\r\n1\r\n2\r\nn\r\n");
}

#[test]
fn a_row_leads_back_only_while_it_is_the_same() {
    let listed = list(SHOPS, Some((1, Direction::Up)), "");
    let text = listed.text.to_string();
    let source = Rope::from(SHOPS);
    // From the second line of the row with a break in a field too.
    let (row, from) = listed.row_at(text.find("b\"\n").unwrap()).unwrap();
    assert_eq!(from, SHOPS.find("Kobe").unwrap());
    assert!(is_same_row(&source, from, (&listed.text, row.clone())));
    for changed in [
        SHOPS.replace("a\nb", "a\nc"),
        SHOPS.replace("\"a\nb\"", "\"a\nb\"x"),
        SHOPS.replace("Kobe", " Kobe"),
        "shop,sales,note\nKobe".to_owned(),
    ] {
        assert!(
            !is_same_row(
                &Rope::from(changed.as_str()),
                from,
                (&listed.text, row.clone())
            ),
            "{changed}"
        );
    }
    assert_eq!(listed.row_of(from), Some(row.start));
    assert_eq!(listed.row_at(0), None, "the names");
    assert_eq!(listed.row_at(text.len()), None);
}

#[test]
fn it_stops_wherever_it_is_and_lists_no_longer_text() {
    let text = format!("n,m\n{}", "3,tea\n1,coffee\n2,\n".repeat(20_000));
    let count = |ends: usize| {
        let asked = std::cell::Cell::new(0);
        let stop = || {
            asked.set(asked.get() + 1);
            asked.get() == ends
        };
        let wanted = wanted(&text, Some((0, Direction::Down)), "m:e !#1>2");
        (
            wanted
                .list(&stop)
                .map_err(|why| assert_eq!(why, NotListed::Stopped))
                .is_ok(),
            asked.get(),
        )
    };
    let (done, looks) = count(usize::MAX);
    assert!(done && looks > 20);
    for ends in 1..=looks {
        assert_eq!(count(ends), (false, ends));
    }
}

/// The most rows are counted once the words are taken, and only for sorting.
#[test]
fn too_many_rows_are_not_sorted_unless_words_leave_fewer() {
    let text = format!("n\n{}7\n", "1\n".repeat(MAX_SORTED));
    let up = Some((0, Direction::Up));
    let why = wanted(&text, up, "").list(&|| false).unwrap_err();
    assert_eq!(why, NotListed::TooManyRows(MAX_SORTED + 1));
    let said = "4,000,001 rows are too many to sort; the most is 4,000,000. Filter them first";
    assert_eq!(why.to_string(), said);
    assert_eq!(list(&text, up, "7").text.to_string(), "n\n7\n");
}

proptest! {
    /// Whatever the text, each of its rows is in the list once and leads back to its bytes, and the values go as they
    /// are ordered.
    #[test]
    fn a_list_has_each_row_once(
        text in "([a1茶]{0,3}|\"([a,\n]|\"\"){0,4}\")([,\n]([0-9]{0,3}|a|\"[1,\n]{0,3}\")){0,20}\n?",
        column in 0usize..3,
        down: bool,
        header: bool,
    ) {
        let direction = if down { Direction::Down } else { Direction::Up };
        let mut wanted = wanted(&text, Some((column, direction)), "");
        wanted.form.header = header;
        let listed = wanted.list(&|| false).unwrap();
        let source = Rope::from(text.as_str());
        let mut starts: Vec<usize> = Cells::new(text.bytes(), 0, Separator::Comma).map(|cell| cell.row).collect();
        starts.dedup();
        let mut from = Vec::new();
        let mut at = listed.rows.first().map_or(0, |&(start, _)| start as usize);
        while let Some((row, start)) = listed.row_at(at) {
            prop_assert!(is_same_row(&source, start, (&listed.text, row.clone())));
            from.push(start);
            at = past_break(&listed.text.to_string(), row.end).max(row.end + 1);
        }
        prop_assert_eq!(from.len(), listed.of);
        from.sort_unstable();
        prop_assert_eq!(&from[..], &starts[usize::from(header && !starts.is_empty())..]);
    }
}
