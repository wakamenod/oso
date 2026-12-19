//! Tests of the thumbnails' sizes and pixels: read the newest first, a few at a time; turned as
//! their files say; asked at the box their transcript fits them to once a frame shows them, and
//! taken from the cache after.
//!
//! Must not depend on: the helper or the UI; answers are made here.

use std::path::PathBuf;
use std::sync::Arc;

use oso_view::client::{Answer, Ask};
use oso_view::message::Format;

use super::{PROBES, Thumbs};
use crate::app::images::cache::Cache;

fn info(width: u32, height: u32, orientation: u8) -> Answer {
    Answer::Info {
        format: Format::Png,
        width,
        height,
        frames: 1,
        orientation,
    }
}

fn pixels(width: u32, height: u32) -> Answer {
    Answer::Pixels {
        width,
        height,
        frame: 0,
        delay_ms: 0,
        rgba: Arc::from(vec![0; (width * height * 4) as usize]),
    }
}

#[test]
fn sizes_are_read_newest_first_a_few_at_a_time() {
    let mut thumbs = Thumbs::default();
    let mut slot = 10;
    let paths: Vec<PathBuf> = (0..6).map(|n| format!("/k/{n}.png").into()).collect();
    thumbs.want(super::TRANSCRIPT, paths.clone(), &mut slot);
    assert_eq!(slot, 16);
    let asked = thumbs.next_probes();
    assert_eq!(asked.len(), PROBES);
    assert_eq!(asked[0].1, paths[5]);
    assert!(asked.iter().all(|(_, _, ask)| *ask == Ask::Probe));
    assert!(thumbs.next_probes().is_empty());
    // The same file again is not asked again.
    thumbs.want(super::TRANSCRIPT, vec![paths[0].clone()], &mut slot);
    assert_eq!(slot, 16);
    let mut cache = Cache::default();
    thumbs.answered(asked[0].0, info(10, 20, 6), &mut cache);
    assert_eq!(thumbs.changed, 1);
    let next = thumbs.next_probes();
    assert_eq!(next.len(), 1);
    // Turned a quarter by its orientation: shown 20 wide.
    let serial = thumbs.serials[&(super::TRANSCRIPT, paths[5].clone())];
    assert!(matches!(
        thumbs.thumbs[&serial].size,
        super::Size::Read {
            width: 10,
            height: 20,
            turns: 1,
            flipped: false
        }
    ));
    // One that could not be read is not read again.
    thumbs.stop(asked[1].0);
    assert!(matches!(
        thumbs.thumbs[&thumbs.serials[&(super::TRANSCRIPT, paths[4].clone())]].size,
        super::Size::Failed
    ));
}

#[test]
fn pixels_are_asked_once_shown_at_the_fit_and_taken_from_the_cache_after() {
    let mut thumbs = Thumbs::default();
    let mut slot = 0;
    thumbs.want(super::TRANSCRIPT, vec!["/k/a.png".into()], &mut slot);
    let probe = thumbs.next_probes();
    let mut cache = Cache::default();
    thumbs.answered(probe[0].0, info(400, 200, 6), &mut cache);
    let serial = thumbs.serials[&(super::TRANSCRIPT, PathBuf::from("/k/a.png"))];
    // Not shown, or shown with no fit: nothing asked.
    assert!(thumbs.seen(&[], &mut cache).is_empty());
    assert!(thumbs.seen(&[serial], &mut cache).is_empty());
    // Its fit is as shown, turned: the box asked is as its file has it.
    thumbs.thumbs.get_mut(&serial).unwrap().fit = Some((100, 200));
    let asked = thumbs.seen(&[serial], &mut cache);
    let decode = Ask::Decode {
        max_width: 200,
        max_height: 100,
        frame: 0,
    };
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].2, decode);
    assert!(thumbs.seen(&[serial], &mut cache).is_empty(), "asked once");
    thumbs.answered(asked[0].0, pixels(200, 100), &mut cache);
    let picture = thumbs.thumbs[&serial].picture.clone().unwrap();
    assert_eq!((picture.width, picture.height), (200, 100));
    assert_eq!(picture.id, super::THUMB_IDS | serial);
    // Not shown, it lets go of its pixels; shown again, the cache gives them.
    assert!(thumbs.seen(&[], &mut cache).is_empty());
    assert!(thumbs.thumbs[&serial].picture.is_none());
    assert_eq!(thumbs.with_pixels(&[serial]), 0);
    assert!(thumbs.seen(&[serial], &mut cache).is_empty());
    assert_eq!(
        thumbs.with_pixels(&[serial]),
        1,
        "a frame is drawn for them"
    );
    let again = thumbs.thumbs[&serial].picture.clone().unwrap();
    assert_eq!(again.version, picture.version);
    // Pixels that could not be read are not asked again.
    thumbs.thumbs.get_mut(&serial).unwrap().fit = Some((50, 100));
    let asked = thumbs.seen(&[serial], &mut cache);
    let changed = thumbs.changed;
    thumbs.answered(asked[0].0, Answer::Failed, &mut cache);
    assert_eq!(
        thumbs.changed,
        changed + 1,
        "an inline image's block goes with it"
    );
    thumbs.thumbs.get_mut(&serial).unwrap().fit = Some((60, 120));
    assert!(thumbs.seen(&[serial], &mut cache).is_empty());
}

#[test]
fn each_owner_has_its_own_thumbnail_of_a_file_and_forgetting_one_keeps_the_others() {
    let mut thumbs = Thumbs::default();
    let mut slot = 0;
    let path = PathBuf::from("/k/a.png");
    thumbs.want(super::TRANSCRIPT, vec![path.clone()], &mut slot);
    thumbs.want(7, vec![path.clone(), "/k/b.png".into()], &mut slot);
    assert_eq!(slot, 3, "the same file twice, once an owner");
    let probes = thumbs.next_probes();
    assert_eq!(probes.len(), 3);
    assert_eq!(thumbs.probing, 3);
    thumbs.forget(7);
    assert_eq!(
        thumbs.probing, 1,
        "the forgotten ones' probes free their room"
    );
    assert_eq!(thumbs.thumbs.len(), 1);
    assert!(
        thumbs
            .serials
            .contains_key(&(super::TRANSCRIPT, path.clone()))
    );
    // A forgotten thumbnail's answer is dropped; it is asked again when wanted.
    let mut cache = Cache::default();
    for (slot, _, _) in &probes {
        thumbs.answered(*slot, info(10, 10, 1), &mut cache);
    }
    assert_eq!(thumbs.probing, 0);
    thumbs.want(7, vec![path], &mut slot);
    assert_eq!(slot, 4);
}

#[test]
fn a_file_the_keeper_lost_is_never_opened_and_its_size_is_known_not_to_be_had() {
    let (mut thumbs, mut slot) = (Thumbs::default(), 1);
    thumbs.want(super::TRANSCRIPT, vec!["/k/a.png".into()], &mut slot);
    let before = thumbs.changed;
    let lost = vec![PathBuf::from("/k/a.png"), PathBuf::from("/k/b.png")];
    thumbs.lost(super::TRANSCRIPT, lost, &mut slot);
    assert_ne!(thumbs.changed, before, "transcripts fit again");
    let asked: Vec<PathBuf> = (thumbs.next_probes().into_iter())
        .map(|(_, path, _)| path)
        .collect();
    assert_eq!(
        asked,
        [PathBuf::from("/k/a.png")],
        "known before: as it was"
    );
    let known = |path: &str| {
        let serial = thumbs.serials[&(super::TRANSCRIPT, PathBuf::from(path))];
        thumbs.thumbs[&serial].size
    };
    assert!(known("/k/b.png") == super::Size::Failed);
}
