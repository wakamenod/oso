//! Tests of PDFs through CoreGraphics and PDFKit (ADR 0231, step 5), on PDFs made here: a page's
//! size and turn, its pixels, the outline and labels, a page's text and its boxes, and the
//! descriptors refused.
//!
//! Must not depend on: the view helper; plain calls in this process, with no sandbox.

use std::os::fd::OwnedFd;

use std::sync::atomic::Ordering;

use super::{Document, OutlineItem, PageSize, UNMAPPED, Unopened, assemble, warm_up};

/// A page of `width` × `height` points turned `rotate` degrees whose left half, up to x = 50, is
/// black.
fn page(width: u32, height: u32, rotate: i32) -> String {
    format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Rotate {rotate} \
         /Contents 3 0 R >>"
    )
}

/// The black half each page draws.
fn ink() -> String {
    let stream = "0 0 0 rg 0 0 50 1000 re f";
    format!(
        "<< /Length {} >>\nstream\n{stream}\nendstream",
        stream.len()
    )
}

/// A PDF whose pages are `pages`, objects 4 on, each from [`page`].
fn pdf(pages: &[String], catalog_extra: &str, extra: &[String]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", i + 4)).collect();
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog_extra} >>"),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
        ink(),
    ];
    objects.extend_from_slice(pages);
    objects.extend_from_slice(extra);
    assemble(&objects)
}

/// A read-only descriptor of an unlinked file holding `bytes`.
fn file(bytes: &[u8]) -> OwnedFd {
    let path = written(bytes);
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    file.into()
}

/// A new file in the temporary directory holding `bytes`.
fn written(bytes: &[u8]) -> std::path::PathBuf {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let thread = std::thread::current().id();
    let name = format!("oso-pdf-{}-{thread:?}-{now}", std::process::id());
    let path = std::env::temp_dir().join(name.replace(['(', ')'], ""));
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_page_shows_turned_as_it_says_and_its_crop_box_sets_its_size() {
    warm_up();
    let cropped = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] \
                   /CropBox [10 20 110 70] /Contents 3 0 R >>";
    let bytes = pdf(
        &[
            page(200, 100, 0),
            page(200, 100, 90),
            page(200, 100, -90),
            cropped.into(),
        ],
        "",
        &[],
    );
    let document = Document::open(file(&bytes), 1 << 20).unwrap();
    assert_eq!(document.page_count(), 4);
    let size = |index| document.page_size(index).unwrap();
    assert_eq!(
        size(0),
        PageSize {
            width: 200.0,
            height: 100.0,
            turns: 0
        }
    );
    assert_eq!(
        size(1),
        PageSize {
            width: 100.0,
            height: 200.0,
            turns: 1
        }
    );
    assert_eq!(
        size(2),
        PageSize {
            width: 100.0,
            height: 200.0,
            turns: 3
        }
    );
    assert_eq!(
        size(3),
        PageSize {
            width: 100.0,
            height: 50.0,
            turns: 0
        }
    );
    assert_eq!(document.page_size(4), None);
}

/// Whether the pixel at `x`, `y` from the top left of `width`-wide RGBA is dark, and opaque.
fn dark(rgba: &[u8], width: u32, (x, y): (u32, u32)) -> bool {
    let at = ((y * width + x) * 4) as usize;
    assert_eq!(rgba[at + 3], 255, "opaque");
    rgba[at] < 64
}

#[test]
fn a_page_is_drawn_on_white_at_any_size_and_turned() {
    let bytes = pdf(&[page(100, 50, 0), page(100, 50, 90)], "", &[]);
    let document = Document::open(file(&bytes), 1 << 20).unwrap();
    // Larger than the page: drawn up. Its left half is black.
    let mut out = vec![0; 400 * 200 * 4];
    document.draw_into(0, 400, 200, &mut out).unwrap();
    assert!(dark(&out, 400, (10, 100)) && !dark(&out, 400, (390, 100)));
    // Turned a quarter clockwise, its left half shows at the top.
    let mut out = vec![0; 20 * 40 * 4];
    document.draw_into(1, 20, 40, &mut out).unwrap();
    assert!(dark(&out, 20, (10, 2)) && !dark(&out, 20, (10, 37)));
    assert_eq!(document.draw_into(2, 20, 40, &mut out), None, "no page 3");
    assert_eq!(
        document.draw_into(1, 21, 40, &mut out),
        None,
        "not its size"
    );
}

#[test]
fn the_outline_and_labels_read_as_the_pdf_gives_them() {
    // Objects: 4 to 6 pages, 7 the outline, 8 to 10 its entries.
    let pages = [page(100, 100, 0), page(100, 100, 0), page(100, 100, 0)];
    let catalog = "/Outlines 7 0 R /PageLabels << /Nums [0 << /S /r >> 2 << /S /D /St 1 >>] >>";
    let extra = [
        "<< /Type /Outlines /First 8 0 R /Last 9 0 R /Count 3 >>".to_owned(),
        "<< /Title (Preface) /Parent 7 0 R /Next 9 0 R /Dest [4 0 R /Fit] >>".to_owned(),
        // "日本語" in UTF-16BE, as PDF text strings are.
        "<< /Title <FEFF65E5672C8A9E> /Parent 7 0 R /Prev 8 0 R /First 10 0 R /Last 10 0 R \
         /Count 1 /Dest [6 0 R /Fit] >>"
            .to_owned(),
        "<< /Title (Deeper) /Parent 9 0 R >>".to_owned(),
    ];
    let bytes = pdf(&pages, catalog, &extra);
    let mut document = Document::open(file(&bytes), 1 << 20).unwrap();
    let item = |depth, page, title: &str| OutlineItem {
        depth,
        page,
        title: title.to_owned(),
    };
    assert_eq!(
        document.outline(100, 8),
        [
            item(0, Some(0), "Preface"),
            item(0, Some(2), "日本語"),
            item(1, None, "Deeper"),
        ]
    );
    assert_eq!(document.outline(100, 0).len(), 2, "none deeper than asked");
    assert_eq!(document.outline(1, 8).len(), 1, "no more than asked");
    assert_eq!(document.labels(100), ["i", "ii", "1"]);
    assert_eq!(document.labels(2), ["i", "ii"]);
}

#[test]
fn a_page_s_text_reads_with_each_character_s_box_on_the_page_as_it_shows() {
    // Objects: 4 and 5 the pages, the second turned a quarter, 6 their text, 7 its font.
    let text_page = |rotate| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Rotate {rotate} \
             /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>"
        )
    };
    let stream = "BT /F1 20 Tf 10 30 Td (Hi) Tj ET";
    let extra = [
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let bytes = pdf(&[text_page(0), text_page(90)], "", &extra);
    let mut document = Document::open(file(&bytes), 1 << 20).unwrap();
    let text = document.text(0, 100).unwrap();
    assert_eq!(text.text, "Hi");
    assert!(!text.cut);
    let [left, top, right, bottom] = text.boxes[0];
    // H starts 10 points in, of 200, on a baseline 30 up, of 100.
    assert!((0.04..0.07).contains(&left), "{left}");
    assert!(left < right && right <= text.boxes[1][0] + 0.01);
    assert!(
        top < bottom && (0.6..0.8).contains(&bottom),
        "{top} {bottom}"
    );
    // Turned a quarter clockwise, the page shows 100 wide and 200 high, and the line runs down.
    let turned = document.text(1, 100).unwrap();
    let [left, top, right, bottom] = turned.boxes[0];
    assert!((0.04..0.07).contains(&top), "{top}");
    assert!(
        left < right && top < bottom && (0.2..0.4).contains(&left),
        "{left}"
    );
    assert!(turned.boxes[1][1] > top, "the next character is below");
    let cut = document.text(0, 1).unwrap();
    assert_eq!(
        (cut.text.as_str(), cut.boxes.len(), cut.cut),
        ("H", 1, true)
    );
    assert_eq!(document.text(2, 100), None, "no page 3");
    assert!(!format!("{text:?}").contains("Hi"), "Debug prints no text");
}

#[test]
fn the_line_breaks_pdfkit_adds_have_no_box_and_the_lines_after_keep_their_own() {
    // Objects: 4 the page, 5 its text in three lines, the first two words apart, 6 its font.
    let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 300] \
                /Contents 5 0 R /Resources << /Font << /F1 6 0 R >> >> >>"
        .to_owned();
    let stream = "BT /F1 18 Tf 24 250 Td 26 TL [(ab) -2000 (cd)] TJ (ef gh) ' (ij kl) ' ET";
    let extra = [
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let bytes = pdf(&[page], "", &extra);
    let mut document = Document::open(file(&bytes), 1 << 20).unwrap();
    let text = document.text(0, 100).unwrap();
    assert_eq!(text.text, "ab cd\nef gh\nij kl");
    assert_eq!(text.boxes.len(), text.text.chars().count());
    let boxes: Vec<(char, [f64; 4])> = text.text.chars().zip(text.boxes).collect();
    // Each line starts 24 points in, of 400, and each is below the one before.
    let mut above = 0.0;
    for (at, line) in [(0, 'a'), (6, 'e'), (12, 'i')] {
        let (character, [left, top, right, bottom]) = boxes[at];
        assert_eq!(character, line);
        assert!((0.05..0.07).contains(&left), "{line}: {left}");
        assert!(left < right && top < bottom && top > above, "{line}: {top}");
        above = bottom;
    }
    for (character, char_box) in &boxes {
        if *character == '\n' {
            assert_eq!(*char_box, [0.0; 4]);
        } else {
            assert!(char_box[0] < char_box[2], "{character} is drawn");
        }
    }
    // The space PDFKit adds between words apart is drawn across the gap.
    assert!(boxes[2].1[2] - boxes[2].1[0] > 0.05);
}

#[test]
fn a_descriptor_that_writes_or_is_no_file_or_too_long_is_refused() {
    let bytes = pdf(&[page(10, 10, 0)], "", &[]);
    let path = written(&bytes);
    let writable = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let refused = |fd, most| Document::open(fd, most).err();
    assert_eq!(
        refused(writable.into(), 1 << 20),
        Some(Unopened::NotReadOnly)
    );
    let read_only = std::fs::File::open(&path).unwrap();
    assert_eq!(refused(read_only.into(), 10), Some(Unopened::TooLarge));
    std::fs::remove_file(&path).unwrap();
    let (reader, _writer) = std::io::pipe().unwrap();
    assert_eq!(
        refused(reader.into(), 1 << 20),
        Some(Unopened::Failed),
        "a pipe"
    );
    assert_eq!(refused(file(b""), 1 << 20), Some(Unopened::Failed), "empty");
    assert_eq!(
        refused(file(b"not a pdf at all"), 1 << 20),
        Some(Unopened::Failed)
    );
}

#[test]
fn the_mapping_goes_when_the_document_and_pdfkit_s_reading_of_it_do() {
    let bytes = pdf(&[page(10, 10, 0)], "", &[]);
    let before = UNMAPPED.load(Ordering::SeqCst);
    let mut document = Document::open(file(&bytes), 1 << 20).unwrap();
    assert_eq!(document.labels(10), ["1"], "PDFKit holds the bytes too");
    drop(document);
    // Other tests' documents may go meanwhile: at least this one's did.
    assert!(UNMAPPED.load(Ordering::SeqCst) > before);
}
