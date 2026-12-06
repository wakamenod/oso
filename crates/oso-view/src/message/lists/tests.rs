//! Tests of a PDF's outline and labels as bytes (ADR 0231, step 5): what is written reads back,
//! the limits hold on both sides, and any bytes read as an error or a list, never a panic.
//!
//! Must not depend on: the channel or the helper.

use proptest::prelude::*;

use super::{OutlineEntry, cut, read_labels, read_outline, write_labels, write_outline};
use crate::limits::{MAX_LABEL, MAX_OUTLINE, MAX_OUTLINE_DEPTH, MAX_PAGES, MAX_TITLE};
use crate::message::Error;

fn entry(depth: u8, page: Option<u32>, title: &str) -> OutlineEntry {
    OutlineEntry {
        depth,
        page,
        title: title.to_owned(),
    }
}

#[test]
fn an_outline_reads_back_and_titles_are_cut_at_a_character_s_edge() {
    let long = "あ".repeat(MAX_TITLE); // 3 bytes each
    let entries = [
        entry(0, Some(0), "Introduction"),
        entry(1, None, "日本語"),
        entry(MAX_OUTLINE_DEPTH + 1, Some(9), "too deep"),
        entry(0, Some(MAX_PAGES), "past the pages"),
        entry(2, Some(7), &long),
    ];
    let mut out = vec![0; 1 << 16];
    let (len, count) = write_outline(&entries, &mut out);
    assert_eq!(
        count, 3,
        "the entries too deep or past the pages are left out"
    );
    let read = read_outline(&out[..len as usize], count).unwrap();
    assert_eq!(
        read[..2],
        [entry(0, Some(0), "Introduction"), entry(1, None, "日本語")]
    );
    assert_eq!(read[2].title, "あ".repeat(MAX_TITLE / 3));
    assert!(read[2].title.len() <= MAX_TITLE);
}

#[test]
fn writing_stops_at_the_end_of_the_mapping_and_at_the_most_entries() {
    let entries = vec![entry(0, Some(1), "abc"); 10];
    let mut small = vec![0; 25];
    let (len, count) = write_outline(&entries, &mut small);
    assert_eq!((len, count), (20, 2), "two whole entries of 10 bytes fit");
    let many = vec![entry(0, Some(1), ""); MAX_OUTLINE as usize + 5];
    let mut out = vec![0; 1 << 20];
    assert_eq!(write_outline(&many, &mut out).1, MAX_OUTLINE);
}

#[test]
fn labels_read_back_cut_at_their_limit() {
    let labels = ["i".to_owned(), "ii".to_owned(), "x".repeat(MAX_LABEL + 10)];
    let mut out = vec![0; 1024];
    let (len, count) = write_labels(&labels, &mut out);
    let read = read_labels(&out[..len as usize], count).unwrap();
    assert_eq!(
        read,
        ["i".to_owned(), "ii".to_owned(), "x".repeat(MAX_LABEL)]
    );
}

#[test]
fn lists_past_the_limits_or_not_whole_are_refused() {
    assert_eq!(read_outline(&[], MAX_OUTLINE + 1), Err(Error::Bounds));
    // A depth past the limit, and a title longer than it may be.
    assert_eq!(
        read_outline(&[MAX_OUTLINE_DEPTH + 1, 0, 0, 0, 0, 0, 0], 1),
        Err(Error::Bounds)
    );
    assert_eq!(
        read_outline(&[0, 0, 0, 0, 0, 0xff, 0xff], 1),
        Err(Error::Bounds)
    );
    // A page past the limit that is not the mark of none.
    let past = MAX_PAGES.to_le_bytes();
    let head = [0, past[0], past[1], past[2], past[3], 0, 0];
    assert_eq!(read_outline(&head, 1), Err(Error::Bounds));
    let none = read_outline(&[0, 0xff, 0xff, 0xff, 0xff, 0, 0], 1).unwrap();
    assert_eq!(none[0].page, None);
    // Short, over and not UTF-8.
    assert_eq!(
        read_outline(&[0, 0, 0, 0, 0, 2, 0, b'a'], 1),
        Err(Error::Short)
    );
    assert_eq!(read_outline(&[0, 0, 0, 0, 0, 0, 0, 9], 1), Err(Error::Long));
    assert_eq!(read_labels(&[1, 0xff], 1), Err(Error::Unknown));
    assert_eq!(read_labels(&[MAX_LABEL as u8 + 1], 1), Err(Error::Bounds));
}

proptest! {
    #[test]
    fn any_bytes_read_as_an_error_or_a_list_never_a_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        count in 0u32..64,
    ) {
        let _ = read_outline(&bytes, count);
        let _ = read_labels(&bytes, count);
    }

    #[test]
    fn what_is_written_reads_back(
        entries in proptest::collection::vec(
            (0u8..=MAX_OUTLINE_DEPTH, proptest::option::of(0..MAX_PAGES), "\\PC{0,40}"), 0..32),
        labels in proptest::collection::vec("\\PC{0,20}", 0..32),
    ) {
        let entries: Vec<OutlineEntry> = entries
            .into_iter()
            .map(|(depth, page, title)| OutlineEntry { depth, page, title })
            .collect();
        let mut out = vec![0; 1 << 16];
        let (len, count) = write_outline(&entries, &mut out);
        prop_assert_eq!(read_outline(&out[..len as usize], count).unwrap(), entries);
        // Twenty characters may pass a label's bytes: it reads back cut at a character's edge.
        let cut_labels: Vec<&str> = labels.iter().map(|label| cut(label, MAX_LABEL)).collect();
        let (len, count) = write_labels(&labels, &mut out);
        prop_assert_eq!(read_labels(&out[..len as usize], count).unwrap(), cut_labels);
    }
}
