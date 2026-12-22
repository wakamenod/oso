//! Tests of the pictures read from a message: bytes decoded and named, ids that name no file,
//! addresses, types not kept, bad base64 and too much, the cap on a message, and the base64 a
//! transcript's line is measured without.
//!
//! Must not depend on: files or threads; the pictures are synthetic bytes made here.

use std::sync::Arc;

use oso_platform::clipboard::ImageKind;
use serde_json::{Value, json};

use super::{
    Image, MAX_ID, MAX_IMAGE, MAX_IMAGES, Source, encoded_len, file_name, image, images,
    is_kept_name,
};
use crate::carry::base64::base64;
use crate::sessions::driver::claude::wire::{Event, parse};

/// An `image` block of `media_type` holding `bytes`.
fn block(media_type: &str, bytes: &[u8]) -> Value {
    json!({"type": "image", "source": {"type": "base64", "media_type": media_type, "data": base64(bytes)}})
}

fn read(block: &Value, id: &str, n: usize) -> Image {
    image(block.as_object().unwrap(), id, n).unwrap()
}

#[test]
fn a_pictures_bytes_are_decoded_and_named_by_its_id_and_place() {
    let picture = read(&block("image/png", b"\x89PNG one"), "toolu_01Ab-c", 2);
    assert_eq!(
        picture,
        Image {
            source: Source::Data {
                kind: ImageKind::Png,
                len: 8,
            },
            name: Some("toolu_01Ab-c-2.png".to_owned()),
            bytes: Some(Arc::from(&b"\x89PNG one"[..])),
            sent: None,
        }
    );
    let kinds = [
        ("image/jpeg", "jpg"),
        ("image/gif", "gif"),
        ("image/webp", "webp"),
    ];
    for (media_type, extension) in kinds {
        let picture = read(&block(media_type, b"x"), "id", 0);
        assert_eq!(picture.name, Some(format!("id-0.{extension}")));
    }
    // Not a picture: nothing.
    let text = json!({"type": "text", "text": "hi"});
    assert_eq!(image(text.as_object().unwrap(), "id", 0), None);
}

#[test]
fn an_id_that_cannot_name_a_file_keeps_nothing_and_is_not_made_into_one() {
    let long = "a".repeat(MAX_ID + 1);
    for id in ["", "../x", "a/b", "a.b", "a b", "ü", long.as_str()] {
        let picture = read(&block("image/png", b"x"), id, 0);
        assert_eq!((picture.name, picture.bytes), (None, None), "{id:?}");
        assert!(
            matches!(picture.source, Source::Data { len: 1, .. }),
            "its size still shows"
        );
    }
    let longest = "a".repeat(MAX_ID);
    assert!(file_name(&longest, 0, ImageKind::Png).is_some());
}

#[test]
fn an_address_a_type_not_kept_bad_base64_and_too_much_keep_no_bytes() {
    let unread = |block: Value| {
        let picture = read(&block, "id", 0);
        assert_eq!((&picture.name, &picture.bytes), (&None, &None));
        picture.source
    };
    let url =
        json!({"type": "image", "source": {"type": "url", "url": "https://example.com/a.png"}});
    assert_eq!(unread(url), Source::Url("https://example.com/a.png".into()));
    assert_eq!(unread(block("image/tiff", b"x")), Source::Unreadable);
    assert_eq!(
        unread(block("image/svg+xml", b"<svg/>")),
        Source::Unreadable
    );
    let bad = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "@@@@"}});
    assert_eq!(unread(bad), Source::Unreadable);
    assert_eq!(unread(json!({"type": "image"})), Source::Unreadable);
    // Measured from the base64's length, never decoded.
    let data = "A".repeat((MAX_IMAGE / 3 + 1) * 4);
    let large = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}});
    assert_eq!(
        unread(large),
        Source::TooLarge {
            len: (MAX_IMAGE / 3 + 1) * 3
        }
    );
}

#[test]
fn past_the_most_a_message_reads_the_others_are_counted() {
    let parts: Vec<Value> = (0..MAX_IMAGES + 6)
        .map(|_| block("image/png", b"x"))
        .chain([json!({"type": "text", "text": "between"})])
        .collect();
    let found = images(parts.iter(), "id");
    assert_eq!((found.read.len(), found.unread), (MAX_IMAGES, 6));
    assert_eq!(found.len(), MAX_IMAGES + 6);
    let last = found.read.last().unwrap();
    assert_eq!(last.name, Some(format!("id-{}.png", MAX_IMAGES - 1)));
}

#[test]
fn only_names_file_name_makes_are_kept_names() {
    for name in ["toolu_1-0.png", "a-12.jpg", "x_y-3.webp", "m-0.gif"] {
        assert!(is_kept_name(name), "{name}");
    }
    for name in [
        "a-0.tiff",
        "a-0",
        "a-.png",
        "-0.png",
        "a-x.png",
        "../a-0.png",
        "a/b-0.png",
        ".png",
        "a-0.png/",
    ] {
        assert!(!is_kept_name(name), "{name}");
    }
}

#[test]
fn a_tool_results_pictures_and_the_persons_are_read_from_their_lines() {
    let result = json!({"type": "user", "uuid": "u-1", "message": {"role": "user", "content": [
        {"type": "tool_result", "tool_use_id": "toolu_9", "content": [block("image/png", b"png")]}
    ]}});
    let Event::User(user) = parse(result.to_string().as_bytes()) else {
        panic!("a user line");
    };
    let [result] = user.results.as_slice() else {
        panic!("one result");
    };
    assert_eq!(result.text, "");
    assert_eq!(result.images.read[0].name.as_deref(), Some("toolu_9-0.png"));
    assert!(user.images.is_none());
    let said = json!({"type": "user", "uuid": "u-2", "message": {"role": "user", "content": [
        {"type": "text", "text": "look"}, block("image/jpeg", b"jpg"), block("image/png", b"png")
    ]}});
    let Event::User(user) = parse(said.to_string().as_bytes()) else {
        panic!("a user line");
    };
    assert_eq!(user.text.as_deref(), Some("look"));
    let images = user.images.unwrap();
    let names: Vec<_> = (images.read.iter())
        .map(|image| image.name.as_deref())
        .collect();
    assert_eq!(names, [Some("u-2-0.jpg"), Some("u-2-1.png")]);
}

#[test]
fn a_lines_base64_is_measured_only_where_a_picture_is() {
    let data = "QUJD".repeat(100);
    let line = json!({"type": "user", "message": {"content": [
        {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}},
        {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "QQ=="}}
    ]}})
    .to_string();
    assert_eq!(encoded_len(line.as_bytes()), 404);
    // Text that spells the keys is escaped in the JSON, so it is not counted.
    let text = json!({"type": "user", "message": {"content": [
        {"type": "text", "text": r#"{"type":"image","data":"QUJD"}"#}
    ]}})
    .to_string();
    assert_eq!(encoded_len(text.as_bytes()), 0);
    let no_image = r#"{"data":"QUJD"}"#;
    assert_eq!(encoded_len(no_image.as_bytes()), 0);
}
