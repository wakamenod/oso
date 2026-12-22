//! Tests of the pictures' label lines: the name a `Read` gives or the kept one, the size, the
//! line past twelve that `RET` opens, the one label of several, and what an address, a picture too large and one not kept say.
//!
//! Must not depend on: rows, files or the UI; labels are drawn from pictures made here.

use oso_platform::clipboard::ImageKind;

use super::{PictureLine, SHOWN, labels, picture_at, read_name};
use crate::sessions::driver::claude::wire::images::{Image, Images, SentFrom, Source};
use crate::sessions::native::render::{Face, Rendered};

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
        ..Images::default()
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
        ..Images::default()
    };
    let out = drawn(&two, Some("a.png"), false);
    assert_eq!(out.text, "    2 images · toolu_1-0.png · 10 B\n");
}

/// What the lines of `out` are.
fn lines(out: &Rendered) -> Vec<PictureLine> {
    out.pictures.iter().map(|(_, line)| *line).collect()
}

#[test]
fn several_have_one_label_that_names_the_one_at_point() {
    let mut three = Images {
        read: (0..3).map(|n| kept(n, n + 1)).collect(),
        ..Images::default()
    };
    let out = drawn(&three, None, false);
    assert_eq!(out.text, "    3 images · toolu_1-0.png · 1 B\n");
    let grid = PictureLine::Grid { first: 0, count: 3 };
    assert_eq!(out.pictures, [(0..out.text.len() - 1, grid)]);
    let name = out.text.find("toolu_1-0.png").unwrap();
    assert!(out.faces.contains(&(name..name + 13, Face::Dim)));
    three.at_point.put(&(0..3), 2);
    let out = drawn(&three, None, false);
    assert_eq!(out.text, "    3 images · toolu_1-2.png · 3 B\n");
}

#[test]
fn a_caption_a_card_and_one_not_kept_each_end_a_grid() {
    let sent = |n, caption: Option<&str>| Image {
        sent: Some(Box::new(SentFrom {
            path: format!("/w/{n}.png"),
            caption: caption.map(str::to_owned),
        })),
        ..kept(n, 1)
    };
    let card = Image {
        source: Source::File {
            len: None,
            why: None,
        },
        ..sent(9, None)
    };
    let lost = Image {
        name: None,
        ..kept(0, 1)
    };
    let mut images = Images {
        read: vec![
            kept(0, 1),
            kept(1, 1),
            sent(2, Some("after")),
            sent(3, None),
            card,
            kept(5, 1),
            lost,
            kept(7, 1),
            kept(8, 1),
        ],
        ..Images::default()
    };
    // Each grid keeps the one it was on.
    images.at_point.put(&(0..2), 1);
    images.at_point.put(&(2..4), 3);
    let out = drawn(&images, None, false);
    assert_eq!(
        out.text,
        "    2 images · toolu_1-1.png · 1 B\n    sent · after\n    2 images · 3.png · 1 B\n    \
         file · /w/9.png\n    image · toolu_1-5.png · 1 B\n    image · 1 B · not kept\n    \
         2 images · toolu_1-7.png · 1 B\n"
    );
    assert_eq!(
        lines(&out),
        [
            PictureLine::Grid { first: 0, count: 2 },
            PictureLine::Grid { first: 2, count: 2 },
            PictureLine::Shown(4),
            PictureLine::Shown(5),
            PictureLine::Shown(6),
            PictureLine::Grid { first: 7, count: 2 },
        ]
    );
}

#[test]
fn past_twelve_a_line_says_how_many_more_and_all_shows_them() {
    let many = Images {
        read: (0..SHOWN + 2).map(|n| kept(n, 1)).collect(),
        unread: 3,
        ..Images::default()
    };
    let out = drawn(&many, None, false);
    assert_eq!(
        out.text,
        "    12 of 17 images · toolu_1-0.png · 1 B\n    … 5 more images\n"
    );
    let first = PictureLine::Grid {
        first: 0,
        count: SHOWN,
    };
    assert_eq!(lines(&out), [first, PictureLine::More]);
    let more = out.pictures.last().unwrap().0.clone();
    assert_eq!(
        picture_at(&out.pictures, more.start),
        Some(PictureLine::More)
    );
    assert_eq!(picture_at(&out.pictures, 0), Some(first));
    let out = drawn(&many, None, true);
    assert_eq!(
        out.text,
        "    14 of 17 images · toolu_1-0.png · 1 B\n    … 3 more images, not read\n"
    );
    assert_eq!(out.pictures.len(), 1, "the unread line opens nothing");
    // The twelfth alone of those after a caption has a label of its own, and those past it none.
    let mut read: Vec<Image> = (0..SHOWN + 2).map(|n| kept(n, 1)).collect();
    read[SHOWN - 1].sent = Some(Box::new(SentFrom {
        path: "/w/b.png".into(),
        caption: Some("b".into()),
    }));
    let cut = Images {
        read,
        ..Images::default()
    };
    let out = drawn(&cut, None, false);
    assert_eq!(
        out.text,
        "    11 images · toolu_1-0.png · 1 B\n    sent · b\n    image · b.png · 1 B\n    \
         … 2 more files\n"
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
        ..Images::default()
    };
    assert_eq!(
        drawn(&images, None, false).text,
        "    image · https://example.com/a b.png · not fetched\n    image · about 30.0 MiB, \
         too large to show\n    image · unreadable\n    image · 5 B · not kept\n"
    );
}
