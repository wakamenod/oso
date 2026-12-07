//! Tests of a page's text as bytes (ADR 0231, step 6): what is written reads back, a page past
//! the limit is cut and says so, a box is kept within the page, `Debug` prints no text, and
//! any bytes read as an error or a page's text, never a panic.
//!
//! Must not depend on: the channel or the helper.

use proptest::prelude::*;

use super::{BOX, CharBox, HEAD, PageText, read_text, write_text};
use crate::limits::MAX_PAGE_TEXT;
use crate::message::Error;

fn boxed(text: &str) -> PageText {
    let boxes = (0..text.chars().count())
        .map(|at| {
            let at = at as f64 / 100.0;
            CharBox::from_fractions(at, 0.1, at + 0.01, 0.2)
        })
        .collect();
    PageText {
        text: text.to_owned(),
        boxes,
        cut: false,
    }
}

fn written(page: &PageText) -> (Vec<u8>, u32) {
    let mut out = vec![0; 1 << 20];
    let (len, count) = write_text(page, &mut out).unwrap();
    out.truncate(len as usize);
    (out, count)
}

#[test]
fn a_page_s_text_reads_back_with_its_boxes() {
    let page = boxed("Hello, 世界\n");
    let (bytes, count) = written(&page);
    assert_eq!(count, 10);
    assert_eq!(bytes.len(), HEAD + "Hello, 世界\n".len() + BOX * 10);
    assert_eq!(read_text(&bytes, count), Ok(page));
    let (bytes, count) = written(&PageText::default());
    assert_eq!(read_text(&bytes, count), Ok(PageText::default()));
}

#[test]
fn a_page_past_the_limit_is_cut_and_says_so() {
    let page = boxed(&"a".repeat(MAX_PAGE_TEXT as usize + 3));
    let (bytes, count) = written(&page);
    assert_eq!(count, MAX_PAGE_TEXT);
    let read = read_text(&bytes, count).unwrap();
    assert!(read.cut);
    assert_eq!(read.text.len(), MAX_PAGE_TEXT as usize);
    assert_eq!(read.boxes[..], page.boxes[..MAX_PAGE_TEXT as usize]);
    // A page the helper already cut stays cut.
    let mut cut = boxed("ab");
    cut.cut = true;
    let (bytes, count) = written(&cut);
    assert!(read_text(&bytes, count).unwrap().cut);
}

#[test]
fn a_character_without_a_box_gets_one_of_no_width() {
    let page = PageText {
        text: "ab".to_owned(),
        boxes: vec![CharBox::from_fractions(0.0, 0.0, 0.5, 0.5)],
        cut: false,
    };
    let (bytes, count) = written(&page);
    let read = read_text(&bytes, count).unwrap();
    assert_eq!(read.boxes.len(), 2);
    assert!(read.boxes[1].is_empty());
    assert!(!read.boxes[0].is_empty());
}

#[test]
fn a_box_is_kept_within_the_page_and_its_sides_in_order() {
    let unit = CharBox::UNIT;
    assert_eq!(
        CharBox::from_fractions(-1.0, 2.0, f64::NAN, 0.5),
        CharBox {
            left: 0,
            top: unit / 2 + 1,
            right: 0,
            bottom: unit,
        }
    );
    let crossed = CharBox::from_fractions(0.75, 0.75, 0.25, 0.25);
    assert!(crossed.left < crossed.right && crossed.top < crossed.bottom);
    assert!(CharBox::from_fractions(f64::INFINITY, 0.0, 1.0, 1.0).is_empty());
}

#[test]
fn reading_checks_the_count_the_text_and_each_box() {
    let (bytes, count) = written(&boxed("abc"));
    assert_eq!(read_text(&bytes, count + 1), Err(Error::Bounds));
    assert_eq!(read_text(&bytes, MAX_PAGE_TEXT + 1), Err(Error::Bounds));
    assert_eq!(
        read_text(&bytes[..bytes.len() - 1], count),
        Err(Error::Short)
    );
    let mut over = bytes.clone();
    over.push(0);
    assert_eq!(read_text(&over, count), Err(Error::Long));
    let mut crossed = bytes.clone();
    // The first box's left, past its right.
    crossed[HEAD + 3..HEAD + 5].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(read_text(&crossed, count), Err(Error::Bounds));
    let mut not_utf8 = bytes.clone();
    not_utf8[HEAD] = 0xff;
    assert_eq!(read_text(&not_utf8, count), Err(Error::Unknown));
    let mut flag = bytes;
    flag[0] = 2;
    assert_eq!(read_text(&flag, count), Err(Error::Unknown));
}

#[test]
fn too_short_a_mapping_writes_nothing() {
    let mut out = vec![0; HEAD + 2];
    assert_eq!(write_text(&boxed("abc"), &mut out), None);
}

#[test]
fn debug_prints_no_text() {
    let printed = format!("{:?}", boxed("a secret line"));
    assert!(!printed.contains("secret"), "{printed}");
}

proptest! {
    #[test]
    fn any_bytes_read_as_an_error_or_a_page_s_text_never_a_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        count in 0u32..64,
    ) {
        if let Ok(page) = read_text(&bytes, count) {
            prop_assert_eq!(page.boxes.len(), page.text.chars().count());
        }
    }

    #[test]
    fn what_is_written_reads_back(text in "\\PC{0,200}") {
        let page = boxed(&text);
        let (bytes, count) = written(&page);
        prop_assert_eq!(read_text(&bytes, count).unwrap(), page);
    }
}
