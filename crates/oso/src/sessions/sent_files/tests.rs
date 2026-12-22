//! Tests of the files a `SendUserFile` call sends (ADR 0318): which become pictures with their
//! bytes, which cards and why, the bounds, and what a turn read from the transcript finds.
//!
//! Must not depend on: the person's files: each test has a scratch directory.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use oso_platform::clipboard::ImageKind;

use super::{Job, MAX_CALL, read};
use crate::sessions::driver::claude::wire::images::{Image, MAX_IMAGE, SentFrom, Source, Why};
use crate::sessions::driver::claude::wire::tools::Sent;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n and the rest of it";
const GIF: &[u8] = b"GIF89a, a small one";

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("oso-sent-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(dir.join("kept")).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    }

    /// A job of call `toolu_1` that sends `files`, its result live if `live`.
    fn job(&self, files: &[&str], live: bool) -> Job {
        Job {
            id: "toolu_1".to_owned(),
            sent: Sent {
                files: files.iter().map(|&file| file.to_owned()).collect(),
                ..Sent::default()
            },
            directory: self.0.clone(),
            kept: Some(self.0.join("kept")),
            live,
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What a file is: its source, kept name and bytes.
type Found = (Source, Option<String>, Option<Arc<[u8]>>);

/// What each file of `found` is.
fn sources(found: &[Image]) -> Vec<Found> {
    (found.iter())
        .map(|image| {
            (
                image.source.clone(),
                image.name.clone(),
                image.bytes.clone(),
            )
        })
        .collect()
}

fn card(len: Option<usize>, why: Option<Why>) -> Found {
    let len = len.map(|len| u64::try_from(len).unwrap());
    (Source::File { len, why }, None, None)
}

#[test]
fn a_picture_is_read_with_its_bytes_and_a_kept_name_by_its_leading_bytes() {
    let scratch = Scratch::new("picture");
    let png = scratch.file("out/shot.png", PNG);
    // The extension says nothing: the leading bytes do.
    let gif = scratch.file("out/named.txt", GIF);
    let mut job = scratch.job(&[&png, &gif], true);
    job.sent.caption = Some("before and after".to_owned());
    let found = read(&job);
    assert_eq!(
        sources(&found.read),
        [
            (
                Source::Data {
                    kind: ImageKind::Png,
                    len: PNG.len()
                },
                Some("toolu_1-sent-0.png".to_owned()),
                Some(Arc::from(PNG))
            ),
            (
                Source::Data {
                    kind: ImageKind::Gif,
                    len: GIF.len()
                },
                Some("toolu_1-sent-1.gif".to_owned()),
                Some(Arc::from(GIF))
            ),
        ]
    );
    // The caption goes with the first file only.
    assert_eq!(
        found.read[0].sent.as_deref(),
        Some(&SentFrom {
            path: png,
            caption: Some("before and after".to_owned())
        })
    );
    assert_eq!(found.read[1].sent.as_ref().unwrap().caption, None);
}

#[test]
fn a_relative_path_is_taken_from_the_sessions_directory() {
    let scratch = Scratch::new("relative");
    scratch.file("plots/a.png", PNG);
    let found = read(&scratch.job(&["plots/a.png"], true));
    assert_eq!(found.read[0].name.as_deref(), Some("toolu_1-sent-0.png"));
    // `~` is not expanded.
    let found = read(&scratch.job(&["~/a.png"], true));
    assert_eq!(sources(&found.read), [card(None, Some(Why::NotFound))]);
}

#[test]
fn what_is_no_picture_is_a_card_with_its_size_and_nothing_more_is_read() {
    let scratch = Scratch::new("cards");
    let text = scratch.file("notes.md", b"# Notes\n");
    const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'/>";
    let svg = scratch.file("chart.svg", SVG);
    let found = read(&scratch.job(&[&text, &svg], true));
    assert_eq!(
        sources(&found.read),
        [card(Some(8), None), card(Some(SVG.len()), None)]
    );
}

#[test]
fn attach_reads_nothing_and_makes_a_card() {
    let scratch = Scratch::new("attach");
    let png = scratch.file("a.png", PNG);
    let mut job = scratch.job(&[&png], true);
    job.sent.attach = true;
    assert_eq!(sources(&read(&job).read), [card(Some(PNG.len()), None)]);
}

#[cfg(unix)]
#[test]
fn a_missing_file_a_directory_and_a_link_are_cards() {
    let scratch = Scratch::new("odd");
    let missing = scratch.0.join("gone.png");
    fs::create_dir(scratch.0.join("dir.png")).unwrap();
    let png = scratch.file("real.png", PNG);
    let link = scratch.0.join("link.png");
    std::os::unix::fs::symlink(&png, &link).unwrap();
    let paths = [
        missing.to_str().unwrap(),
        scratch.0.join("dir.png").to_str().unwrap(),
        link.to_str().unwrap(),
    ]
    .map(str::to_owned);
    let found = read(&scratch.job(&paths.each_ref().map(String::as_str), true));
    assert_eq!(
        sources(&found.read),
        [
            card(None, Some(Why::NotFound)),
            card(None, Some(Why::NotRegular)),
            // A link at its last name is not followed.
            card(None, Some(Why::NotRegular)),
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_is_followed() {
    let scratch = Scratch::new("through");
    scratch.file("real/a.png", PNG);
    std::os::unix::fs::symlink(scratch.0.join("real"), scratch.0.join("via")).unwrap();
    let found = read(&scratch.job(&["via/a.png"], true));
    assert_eq!(found.read[0].name.as_deref(), Some("toolu_1-sent-0.png"));
}

#[cfg(unix)]
#[test]
fn a_secret_name_or_one_a_link_leads_to_is_never_opened() {
    let scratch = Scratch::new("secret");
    // Pictures by their bytes, which a secret's name keeps unread.
    let key = scratch.file(".ssh/id_ed25519.png", PNG);
    let pem = scratch.file("cert.pem", PNG);
    std::os::unix::fs::symlink(scratch.0.join(".ssh"), scratch.0.join("plain")).unwrap();
    let found = read(&scratch.job(&[&key, &pem, "plain/id_ed25519.png"], true));
    assert_eq!(
        sources(&found.read),
        [
            card(None, Some(Why::Secret)),
            card(None, Some(Why::Secret)),
            card(None, Some(Why::Secret)),
        ]
    );
}

#[test]
fn a_path_on_another_computer_is_never_looked_at() {
    let scratch = Scratch::new("far");
    let found = read(&scratch.job(&["//host/share/a.png", "/net/host/a.png"], true));
    assert_eq!(
        sources(&found.read),
        [
            card(None, Some(Why::Elsewhere)),
            card(None, Some(Why::Elsewhere)),
        ]
    );
}

#[test]
fn a_picture_past_its_limit_or_the_calls_is_a_card() {
    let scratch = Scratch::new("large");
    let mut large = PNG.to_vec();
    large.resize(MAX_IMAGE + 1, 0);
    let too_large = scratch.file("large.png", &large);
    // Four of 20 MiB fill the call's 64 MiB but for 4: the fourth does not fit.
    let mut most = PNG.to_vec();
    most.resize(MAX_IMAGE, 0);
    let most = scratch.file("most.png", &most);
    let small = scratch.file("small.png", PNG);
    let found = read(&scratch.job(&[&too_large, &most, &most, &most, &most, &small], true));
    let kinds: Vec<_> = (found.read.iter())
        .map(|image| match &image.source {
            Source::Data { len, .. } => Ok(*len),
            Source::File { why, .. } => Err(*why),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            Err(Some(Why::TooLarge)),
            Ok(MAX_IMAGE),
            Ok(MAX_IMAGE),
            Ok(MAX_IMAGE),
            Err(Some(Why::TooManyBytes)),
            Ok(PNG.len()),
        ]
    );
    assert!(3 * MAX_IMAGE + PNG.len() <= MAX_CALL);
}

#[test]
fn past_the_most_files_only_how_many_is_said() {
    let scratch = Scratch::new("many");
    let mut job = scratch.job(&[], true);
    job.sent.more = 3;
    let found = read(&job);
    assert!(found.read.is_empty());
    assert_eq!(found.unread, 3);
}

#[test]
fn an_id_that_names_no_file_keeps_no_bytes() {
    let scratch = Scratch::new("id");
    let png = scratch.file("a.png", PNG);
    let mut job = scratch.job(&[&png], true);
    job.id = "../toolu".to_owned();
    let found = read(&job);
    assert_eq!(
        sources(&found.read),
        [(
            Source::Data {
                kind: ImageKind::Png,
                len: PNG.len()
            },
            None,
            None
        )]
    );
}

#[test]
fn a_turn_read_from_the_transcript_finds_the_kept_copy_and_reads_no_path() {
    let scratch = Scratch::new("past");
    scratch.file("kept/toolu_1-sent-0.png", PNG);
    // The files are there, but only the kept copies count.
    let shot = scratch.file("b.png", PNG);
    let notes = scratch.file("notes.md", b"text");
    let found = read(&scratch.job(&["a.png", &shot, &notes], false));
    assert_eq!(
        sources(&found.read),
        [
            (
                Source::Data {
                    kind: ImageKind::Png,
                    len: PNG.len()
                },
                Some("toolu_1-sent-0.png".to_owned()),
                None
            ),
            card(None, Some(Why::NoLongerKept)),
            card(None, None),
        ]
    );
    // An attached file was never kept.
    let mut job = scratch.job(&["a.png"], false);
    job.sent.attach = true;
    assert_eq!(sources(&read(&job).read), [card(None, None)]);
}
