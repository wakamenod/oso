//! Tests of how a column's values are ordered (ADR 0384, step 7).
//!
//! Must not depend on: anything but the module itself.

use proptest::prelude::*;

use super::*;

/// `values` sorted, the empty ones last, as their places.
fn sorted(values: &[&str], separator: Separator, direction: Direction) -> Vec<usize> {
    let mut seen = Seen::default();
    for value in values {
        seen.take(value, separator);
    }
    let mut column = Column::new(seen.kind(separator), separator);
    let mut empty = Vec::new();
    let mut items = Vec::new();
    for (row, value) in values.iter().enumerate() {
        match column.item(row as u32, value) {
            Some(item) => items.push(item),
            None => empty.push(row),
        }
    }
    let compare = |a: &Item, b: &Item| match direction {
        Direction::Up => column.compare(a, b),
        Direction::Down => column.compare(b, a),
    };
    assert!(sort_unless(&mut items, compare, &|| false));
    let rows = items.iter().map(|item| item.row as usize);
    rows.chain(empty).collect()
}

/// That `values`, each after the one before in order, come out so from any order, and turned the other way.
fn in_order(values: &[&str], separator: Separator) {
    let mut turned: Vec<&str> = values.to_vec();
    for _ in 0..values.len() {
        turned.rotate_left(1);
        for mixed in [turned.clone(), turned.iter().rev().copied().collect()] {
            let up: Vec<&str> = sorted(&mixed, separator, Direction::Up)
                .iter()
                .map(|&at| mixed[at])
                .collect();
            assert_eq!(up, values);
            let down = sorted(&mixed, separator, Direction::Down);
            let down: Vec<&str> = down.iter().map(|&at| mixed[at]).collect();
            let full = values.iter().filter(|value| !value.is_empty()).rev();
            let empty = values.iter().filter(|value| value.is_empty());
            assert_eq!(down, full.chain(empty).copied().collect::<Vec<_>>());
        }
    }
}

#[test]
fn numbers_go_by_their_amount() {
    in_order(
        &[
            "-1,234",
            "-3.5",
            "0",
            "1e-6",
            "0.5",
            "7%",
            "9",
            "10",
            "12%",
            "999",
            "1,234",
            "1e6",
            "1,234,567",
        ],
        Separator::Comma,
    );
    // More digits than a float holds.
    in_order(
        &[
            "-12345678901234567891",
            "-12345678901234567890",
            "1",
            "12345678901234567890",
            "12345678901234567891",
            "1e400",
            "2e400",
        ],
        Separator::Comma,
    );
    in_order(&["1e-400", "2e-400", "1"], Separator::Comma);
}

#[test]
fn a_file_of_semicolons_has_a_comma_for_the_point() {
    in_order(
        &["0,5", "1,25", "9", "1.234", "1.234,5", "12.500"],
        Separator::Semicolon,
    );
    // Where its others have a point for the point, one that may be either has too.
    in_order(&["0.5", "1.234", "2.25", "9"], Separator::Semicolon);
    // And with a comma for the separator `0,5` is none, so that text it is.
    let seen = ["0,5", "1,25"]
        .iter()
        .fold(Seen::default(), |mut seen, value| {
            seen.take(value, Separator::Comma);
            seen
        });
    assert_eq!(seen.kind(Separator::Comma).amounts, None);
}

#[test]
fn one_value_that_is_no_number_leaves_the_others_amounts() {
    in_order(&["999", "1,234", "10,000", "n/a", ""], Separator::Comma);
    in_order(&["9", "88", "1,234", "about 500", "不明"], Separator::Comma);
    // But not if most are none, nor among codes, whose zeros mean something.
    in_order(&["007", "012", "100"], Separator::Comma);
    in_order(&["1", "2b", "10a", "x"], Separator::Comma);
}

#[test]
fn text_goes_with_its_digits_as_numbers() {
    in_order(&["a", "file2", "file10", "file10b", "g"], Separator::Comma);
    in_order(
        &["2026/1/5", "2026/1/12", "2026/10/1", "2027/1/1"],
        Separator::Comma,
    );
    in_order(
        &["2026-01-05", "2026-01-12", "2026-10-01"],
        Separator::Comma,
    );
    in_order(&["9:05", "10:00", "10:30"], Separator::Comma);
    in_order(&["v1", "v1.2", "v1.10", "v2"], Separator::Comma);
}

#[test]
fn japanese_goes_by_its_kana_and_its_codes() {
    in_order(&["あさ", "ｲｽ", "うみ", "エキ"], Separator::Comma);
    in_order(&["かき", "ガキ", "ｷﾞﾝ", "パン", "ﾎﾟｽﾄ"], Separator::Comma);
    in_order(&["tea", "ＴＥＡ2", "tea１０", "茶"], Separator::Comma);
    // What differs in case, kana or width alone is side by side, in one order.
    in_order(&["Tea", "tea", "ｔｅａ", "teb"], Separator::Comma);
}

#[test]
fn equal_ones_keep_their_order_both_ways_and_empty_ones_are_last() {
    let values = ["", "2", "1.0", " ", "1", "2.00", "1", ""];
    assert_eq!(
        sorted(&values, Separator::Comma, Direction::Up),
        [2, 4, 6, 1, 5, 0, 3, 7]
    );
    assert_eq!(
        sorted(&values, Separator::Comma, Direction::Down),
        [1, 5, 2, 4, 6, 0, 3, 7]
    );
}

#[test]
fn it_stops_when_told() {
    let mut column = Column::new(Seen::default().kind(Separator::Comma), Separator::Comma);
    let mut items: Vec<Item> = (0..200_000u32)
        .filter_map(|row| column.item(row, &(row.wrapping_mul(7919) % 100_003).to_string()))
        .collect();
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() == 9
    };
    assert!(!sort_unless(&mut items, |a, b| column.compare(a, b), &stop));
    assert_eq!((asked.get(), items.len()), (9, 200_000));
}

fn a_value() -> impl Strategy<Value = String> {
    prop_oneof![
        "[+-]?[0-9]{1,4}([.,][0-9]{1,3}){0,2}%?",
        "-?[0-9]{14,20}(\\.[0-9]{1,3})?",
        "[0-9]{1,2}e-?[0-9]{1,3}",
        "[a-cA-Cあアｱ茶ａ ]{0,3}[0-9０]{0,3}",
        "0{1,2}[0-9]{0,2}",
        Just("n/a".to_owned()),
        Just(String::new()),
    ]
}

proptest! {
    /// Any values have one order: the comparing is the same from both sides and goes through, which is what a sort
    /// needs, and a sort by it is that of the standard library, both ways.
    #[test]
    fn any_values_have_an_order(
        values in prop::collection::vec(a_value(), 1..40),
        semicolon: bool,
    ) {
        let separator = if semicolon { Separator::Semicolon } else { Separator::Comma };
        let mut seen = Seen::default();
        values.iter().for_each(|value| seen.take(value, separator));
        let mut column = Column::new(seen.kind(separator), separator);
        let items: Vec<Item> = (0u32..).zip(&values).filter_map(|(row, value)| column.item(row, value)).collect();
        for a in &items {
            prop_assert_eq!(column.compare(a, a), Ordering::Equal);
            for b in &items {
                let ab = column.compare(a, b);
                prop_assert_eq!(ab, column.compare(b, a).reverse());
                for c in &items {
                    if ab != Ordering::Greater && column.compare(b, c) != Ordering::Greater {
                        prop_assert_ne!(column.compare(a, c), Ordering::Greater);
                    }
                }
            }
        }
        let refs: Vec<&str> = values.iter().map(String::as_str).collect();
        let empty = refs.iter().filter(|value| value.trim().is_empty()).count();
        for direction in [Direction::Up, Direction::Down] {
            let rows = sorted(&refs, separator, direction);
            let mut expected = items.clone();
            expected.sort_by(|a, b| match direction {
                Direction::Up => column.compare(a, b),
                Direction::Down => column.compare(b, a),
            });
            let expected: Vec<usize> = expected.iter().map(|item| item.row as usize).collect();
            prop_assert_eq!(&rows[..rows.len() - empty], &expected[..]);
            prop_assert!(rows[rows.len() - empty..].is_sorted());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// Merging long parts is the standard library's sort too.
    #[test]
    fn a_long_sort_is_stable(seed in 1u32..1000, count in 60_000u32..140_000, kinds in 1u32..50) {
        let mut column = Column::new(Kind { amounts: Some((Style::POINT, Style::COMMA)) }, Separator::Comma);
        let value = |row: u32| (row.wrapping_mul(seed * 2 + 1) >> 7) % kinds;
        let mut items: Vec<Item> = (0..count).filter_map(|row| column.item(row, &value(row).to_string())).collect();
        let mut expected = items.clone();
        expected.sort_by(|a, b| column.compare(a, b));
        prop_assert!(sort_unless(&mut items, |a, b| column.compare(a, b), &|| false));
        prop_assert!(items.iter().map(|item| item.row).eq(expected.iter().map(|item| item.row)));
    }
}
