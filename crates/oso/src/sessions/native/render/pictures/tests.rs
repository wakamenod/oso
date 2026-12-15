//! Tests of the pictures' label lines: the name a `Read` gives or the kept one, the size, the
//! line past six that `RET` opens, and what an address, a picture too large and one not kept say.
//!
//! Must not depend on: rows, files or the UI; labels are drawn from pictures made here.

use oso_platform::clipboard::ImageKind;

use super::{PictureLine, SHOWN, labels, picture_at, read_name};
use crate::sessions::native::render::{Face, Rendered};
use crate::sessions::native::wire::images::{Image, Images, Source};

fn kept(n: usize, len: usize) -> Image {
    Image {
        source: Source::Data {
            kind: ImageKind::Png,
            len,
        },
        name: Some(format!("toolu_1-{n}.png")),
        bytes: None,
        sent: None,
    }
}

fn drawn(images: &Images, read: Option<&str>, all: bool) -> Rendered {
    let mut out = Rendered::default();
    labels(&mut out, images, (read, all), "    ");
    out
}

#[test]
fn a_label_names_the_file_read_or_the_kept_one_and_its_size() {
    let one = Images {
        read: vec![kept(0, 2048)],
        unread: 0,
    };
    let out = drawn(&one, read_name("/w/shots/a.png"), false);
    assert_eq!(out.text, "    image · a.png · 2.0 KiB\n");
    assert_eq!(
        out.pictures,
        [(0..out.text.len() - 1, PictureLine::Shown(0))]
    );
    // The name is the model's: dim; the words are oso's.
    let name = out.text.find("a.png").unwrap();
    assert!(out.faces.contains(&(name..name + 5, Face::Dim)));
    let out = drawn(&one, None, false);
    assert_eq!(out.text, "    image · toolu_1-0.png · 2.0 KiB\n");
    // A Read's name is one picture's: of two, each is its kept name.
    let two = Images {
        read: vec![kept(0, 10), kept(1, 3 << 20)],
        unread: 0,
    };
    let out = drawn(&two, Some("a.png"), false);
    assert_eq!(
        out.text,
        "    image · toolu_1-0.png · 10 B\n    image · toolu_1-1.png · 3.0 MiB\n"
    );
}

#[test]
fn past_six_a_line_says_how_many_more_and_all_shows_them() {
    let many = Images {
        read: (0..SHOWN + 2).map(|n| kept(n, 1)).collect(),
        unread: 3,
    };
    let out = drawn(&many, None, false);
    let lines: Vec<&str> = out.text.lines().collect();
    assert_eq!(lines.len(), SHOWN + 1);
    assert_eq!(lines[SHOWN], "    … 5 more images");
    assert_eq!(out.pictures.last().unwrap().1, PictureLine::More);
    let more = out.pictures.last().unwrap().0.clone();
    assert_eq!(
        picture_at(&out.pictures, more.start),
        Some(PictureLine::More)
    );
    assert_eq!(picture_at(&out.pictures, 0), Some(PictureLine::Shown(0)));
    let out = drawn(&many, None, true);
    let lines: Vec<&str> = out.text.lines().collect();
    assert_eq!(lines.len(), SHOWN + 3);
    assert_eq!(lines[SHOWN + 2], "    … 3 more images, not read");
    assert_eq!(
        out.pictures.len(),
        SHOWN + 2,
        "the unread line opens nothing"
    );
}

#[test]
fn an_address_one_too_large_one_unreadable_and_one_not_kept_say_so() {
    let images = Images {
        read: vec![
            Image {
                source: Source::Url("https://example.com/a\nb.png".into()),
                name: None,
                bytes: None,
                sent: None,
            },
            Image {
                source: Source::TooLarge { len: 30 << 20 },
                name: None,
                bytes: None,
                sent: None,
            },
            Image {
                source: Source::Unreadable,
                name: None,
                bytes: None,
                sent: None,
            },
            Image {
                source: Source::Data {
                    kind: ImageKind::Gif,
                    len: 5,
                },
                name: None,
                bytes: None,
                sent: None,
            },
        ],
        unread: 0,
    };
    assert_eq!(
        drawn(&images, None, false).text,
        "    image · https://example.com/a b.png · not fetched\n    image · about 30.0 MiB, \
         too large to show\n    image · unreadable\n    image · 5 B · not kept\n"
    );
}
