//! Tests of what a preview's drawing has come to (ADR 0360).
//!
//! Must not depend on: a decoder or who draws.

use super::{
    Arc, As, Drawings, Drawn, Duration, Folder, Id, Instant, Kind, Look, NO_PICTURE, OLD_AFTER, On,
    Shows, thread,
};
use crate::saver::tests::Scratch;

fn key() -> Id {
    (As::MAC, ("Card".into(), 0))
}

/// A look at the first state of the files, with nothing about to be drawn.
const fn at(now: Instant) -> Look {
    Look {
        now,
        disk: 0,
        wanted: false,
    }
}

#[test]
fn the_old_picture_stays_until_the_new_one_is_decoded_and_is_old_after_a_while() {
    let (mut all, now) = (Drawings::default(), Instant::now());
    all.began(key(), now, 0);
    assert_eq!(all.get(&key()).unwrap().shows(at(now)), Shows::Drawing);
    let (first, _) = all.drew(key(), Drawn::Picture("1.png".into()), None);
    assert_eq!(all.get(&key()).unwrap().shows(at(now)), Shows::Drawing);
    let drawing = all.get_mut(&key()).unwrap();
    assert_eq!(drawing.arrived(), None);
    assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Picture);
    assert_eq!(drawing.old_at(now), None);
    all.began(key(), now, 0);
    let drawing = all.get(&key()).unwrap();
    assert_eq!(drawing.old_at(now), Some(now + OLD_AFTER));
    let soon = now + OLD_AFTER - Duration::from_millis(1);
    assert_eq!(drawing.shows(at(soon)), Shows::Picture, "a quick one");
    assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Old);
    assert_eq!(drawing.old_at(now + OLD_AFTER), None);
    let (second, gone) = all.drew(key(), Drawn::Picture("2.png".into()), None);
    assert!(gone.is_empty());
    assert_ne!(first.as_ref().unwrap().owner, second.unwrap().owner);
    let drawing = all.get_mut(&key()).unwrap();
    assert_eq!(
        drawing.shows(at(now + OLD_AFTER)),
        Shows::Old,
        "not decoded"
    );
    assert_eq!(drawing.arrived(), first);
    assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Picture);
}

#[test]
fn each_look_has_its_own_picture_and_an_iphones_first_waits_for_the_simulator() {
    let (mut all, now) = (Drawings::default(), Instant::now());
    let as_iphone = |large| {
        let on = On::IPhone;
        let model = None;
        let wide = false;
        (
            As {
                on,
                large,
                model,
                wide,
            },
            key().1,
        )
    };
    let iphone = as_iphone(false);
    all.drew(key(), Drawn::Picture("mac.png".into()), None);
    all.began(iphone.clone(), now, 0);
    let drawing = all.get_mut(&iphone).unwrap();
    drawing.waits(true);
    assert_eq!(drawing.shows(at(now)), Shows::Starting);
    drawing.waits(false);
    assert_eq!(drawing.shows(at(now)), Shows::Drawing);
    drawing.waits(true);
    // Stopped, it waits for nothing, and nor does the next at first.
    drawing.stopped();
    assert_eq!(drawing.shows(at(now)), Shows::Nothing);
    all.began(iphone.clone(), now, 0);
    assert_eq!(all.get(&iphone).unwrap().shows(at(now)), Shows::Drawing);
    all.drew(iphone.clone(), Drawn::Picture("iphone.png".into()), None);
    all.drew(as_iphone(true), Drawn::Picture("large.png".into()), None);
    let each = [
        (key(), "mac.png"),
        (iphone, "iphone.png"),
        (as_iphone(true), "large.png"),
    ];
    for (id, name) in each {
        let drawing = all.get_mut(&id).unwrap();
        drawing.arrived();
        assert_eq!(drawing.shown().unwrap().path, std::path::Path::new(name));
    }
}

#[test]
fn a_failure_takes_the_pictures_place_until_the_next_picture() {
    let (mut all, now) = (Drawings::default(), Instant::now());
    all.drew(key(), Drawn::Picture("1.png".into()), None);
    all.get_mut(&key()).unwrap().arrived();
    all.drew(key(), Drawn::Picture("2.png".into()), None);
    let (_, gone) = all.drew(key(), Drawn::Failed("no".into()), None);
    assert_eq!(gone.len(), 2);
    let drawing = all.get(&key()).unwrap();
    assert_eq!(drawing.shows(at(now)), Shows::Failed("no"));
    assert_eq!((drawing.shown(), drawing.coming()), (None, None));
    // It stays while the next is drawn, and goes once that is decoded.
    all.began(key(), now, 0);
    all.drew(key(), Drawn::Picture("3.png".into()), None);
    let drawing = all.get_mut(&key()).unwrap();
    assert_eq!(drawing.shows(at(now + OLD_AFTER)), Shows::Failed("no"));
    drawing.arrived();
    assert_eq!(drawing.shows(at(now)), Shows::Picture);
    assert_eq!(all.clear().len(), 1);
}

#[test]
fn one_of_the_code_before_is_old_until_it_is_drawn_again_and_never_looks_new_between() {
    let (mut all, now) = (Drawings::default(), Instant::now());
    all.began(key(), now, 0);
    all.drew(key(), Drawn::Picture("1.png".into()), None);
    let drawing = all.get_mut(&key()).unwrap();
    drawing.arrived();
    let changed = Look { disk: 1, ..at(now) };
    let wanted = Look {
        wanted: true,
        ..changed
    };
    assert!(drawing.is_of(0) && !drawing.is_of(1));
    assert_eq!(
        drawing.shows(wanted),
        Shows::Picture,
        "a save draws it at once"
    );
    assert_eq!(drawing.shows(changed), Shows::Stale);
    drawing.note(changed);
    assert_eq!(drawing.shows(wanted), Shows::Old, "g");
    all.began(key(), now, 1);
    let drawing = all.get_mut(&key()).unwrap();
    assert_eq!(drawing.shows(changed), Shows::Old, "from the start");
    // C-g: it is still the one before.
    drawing.stopped();
    assert_eq!(drawing.shows(changed), Shows::Stale);
    all.began(key(), now, 1);
    all.drew(key(), Drawn::Picture("2.png".into()), None);
    let drawing = all.get_mut(&key()).unwrap();
    drawing.arrived();
    assert_eq!(drawing.shows(changed), Shows::Picture);
}

/// One whose edited file alone gave a picture, of the first state of the files.
fn checked(now: Instant) -> Drawings {
    let mut all = Drawings::default();
    all.began(key(), now, 0);
    all.drew(key(), Drawn::Picture("old.png".into()), None);
    all.get_mut(&key()).unwrap().arrived();
    all.began(key(), now, 0);
    let folder = Arc::new(Folder::new("/nowhere/at/all".into()));
    assert!(all.checks(key(), "quick.png".into(), folder).is_some());
    all
}

#[test]
fn a_picture_that_is_checked_says_so_until_the_whole_build_ends() {
    let now = Instant::now();
    let late = at(now + OLD_AFTER);
    for decoded in [true, false] {
        let mut all = checked(now);
        let drawing = all.get_mut(&key()).unwrap();
        assert_eq!(drawing.shows(late), Shows::Old, "not decoded");
        if decoded {
            assert!(drawing.arrived().is_some());
            assert_eq!(drawing.shows(late), Shows::Checking);
            let saved = Look { disk: 1, ..late };
            assert_eq!(drawing.shows(saved), Shows::Old, "a save meanwhile");
        }
        // The same bytes: only the mark goes.
        assert_eq!(drawing.is_right(), [None, None]);
        assert_eq!(drawing.arrived().is_some(), !decoded);
        assert_eq!(drawing.shows(late), Shows::Picture);
        assert!(drawing.shown().unwrap().path.ends_with("quick.png"));

        // C-g: it is of the files as they are, and says that nobody knows.
        let mut all = checked(now);
        let drawing = all.get_mut(&key()).unwrap();
        if decoded {
            drawing.arrived();
        }
        drawing.stopped();
        assert_eq!(drawing.arrived().is_some(), !decoded);
        assert_eq!(drawing.shows(late), Shows::Unchecked);
        assert_eq!(drawing.shows(Look { disk: 1, ..late }), Shows::Stale);
        // g
        all.began(key(), now, 0);
        all.drew(key(), Drawn::Picture("whole.png".into()), None);
        let drawing = all.get_mut(&key()).unwrap();
        drawing.arrived();
        assert_eq!(drawing.shows(late), Shows::Picture);
    }
    let mut all = checked(now);
    all.get_mut(&key()).unwrap().arrived();
    all.drew(key(), Drawn::Picture("whole.png".into()), None);
    let drawing = all.get_mut(&key()).unwrap();
    assert_eq!(drawing.shows(late), Shows::Checking, "until it is decoded");
    assert!(drawing.arrived().unwrap().path.ends_with("quick.png"));
    assert_eq!(drawing.shows(late), Shows::Picture);
}

#[test]
fn a_picture_whose_whole_build_failed_stays_beside_the_reason_once() {
    let now = Instant::now();
    let mut all = checked(now);
    let drawing = all.get_mut(&key()).unwrap();
    drawing.arrived();
    assert_eq!(drawing.failed("no".into()), [None, None]);
    assert_eq!(drawing.shows(at(now)), Shows::Failed("no"));
    assert!(drawing.shown().unwrap().path.ends_with("quick.png"));
    // It is of neither that build nor the next one.
    assert!(drawing.failed("again".into())[0].is_some());
    assert_eq!(drawing.shown(), None);
}

/// The build can fail before the picture is decoded: it still comes beside the reason, and what comes
/// after it takes the place of both.
#[test]
fn a_checked_picture_that_is_decoded_after_its_build_failed_comes_beside_the_reason() {
    let now = Instant::now();
    let failed = || {
        let mut all = checked(now);
        let gone = all.get_mut(&key()).unwrap().failed("no".into());
        let gone: Vec<_> = gone.into_iter().flatten().collect();
        assert!(matches!(&gone[..], [old] if old.path.ends_with("old.png")));
        let drawing = all.get(&key()).unwrap();
        assert_eq!(drawing.shows(at(now)), Shows::Failed("no"));
        assert_eq!(drawing.shown(), None, "the reason stands alone until then");
        all
    };
    let shown = |all: &Drawings| {
        let shown = all.get(&key()).unwrap().shown();
        shown.map(|shown| shown.path.display().to_string())
    };
    let mut all = failed();
    assert_eq!(all.get_mut(&key()).unwrap().arrived(), None);
    assert_eq!(all.get(&key()).unwrap().shows(at(now)), Shows::Failed("no"));
    assert_eq!(shown(&all).as_deref(), Some("quick.png"));

    // It cannot be read: the reason stays, and is not another one.
    let mut all = failed();
    assert!(all.get_mut(&key()).unwrap().unreadable()[1].is_some());
    let drawing = all.get(&key()).unwrap();
    assert_eq!(drawing.shows(at(now)), Shows::Failed("no"));
    assert_eq!((drawing.shown(), drawing.coming()), (None, None));

    // The next save is drawn. Its own picture, or its own reason, takes the place of the one on its way.
    for whole in [true, false] {
        let mut all = failed();
        all.began(key(), now, 1);
        let next = Look { disk: 1, ..at(now) };
        if whole {
            let (_, gone) = all.drew(key(), Drawn::Picture("next.png".into()), None);
            assert!(matches!(&gone[..], [late] if late.path.ends_with("quick.png")));
            let drawing = all.get_mut(&key()).unwrap();
            drawing.arrived();
            assert_eq!(drawing.shows(next), Shows::Picture);
            assert_eq!(shown(&all).as_deref(), Some("next.png"));
        } else {
            let gone = all.get_mut(&key()).unwrap().failed("again".into());
            assert!(gone[1].as_ref().unwrap().path.ends_with("quick.png"));
            let drawing = all.get_mut(&key()).unwrap();
            assert_eq!(drawing.arrived(), None);
            assert_eq!(drawing.shows(next), Shows::Failed("again"));
            assert_eq!(shown(&all), None);
        }
    }

    // One that comes while the next save is drawn ends neither that drawing nor the reason, and the
    // good build then takes the place of both.
    let mut all = failed();
    all.began(key(), now, 1);
    let drawing = all.get_mut(&key()).unwrap();
    drawing.arrived();
    assert!(drawing.since.is_some());
    assert_eq!(drawing.shows(at(now)), Shows::Failed("no"));
    all.drew(key(), Drawn::Picture("next.png".into()), None);
    let drawing = all.get_mut(&key()).unwrap();
    assert!(drawing.arrived().unwrap().path.ends_with("quick.png"));
    assert_eq!(drawing.shows(Look { disk: 1, ..at(now) }), Shows::Picture);

    // Another preview has none of it.
    let mut all = failed();
    let other: Id = (As::MAC, ("Other".into(), 0));
    all.began(other.clone(), now, 0);
    let drawing = all.get_mut(&other).unwrap();
    assert_eq!((drawing.arrived(), drawing.shown()), (None, None));
    assert_eq!(drawing.shows(at(now)), Shows::Drawing);
}

#[test]
fn a_checked_picture_that_cannot_be_read_is_no_failure_of_its_own() {
    let now = Instant::now();
    let late = at(now + OLD_AFTER);
    let mut all = checked(now);
    let drawing = all.get_mut(&key()).unwrap();
    assert!(drawing.unreadable()[1].is_some());
    assert_eq!(drawing.shows(late), Shows::Old);
    // The whole build's has the same bytes.
    drawing.is_right();
    assert_eq!(drawing.shows(late), Shows::Failed(NO_PICTURE));

    let mut all = checked(now);
    let drawing = all.get_mut(&key()).unwrap();
    drawing.stopped();
    drawing.unreadable();
    assert_eq!(drawing.shows(late), Shows::Stale);

    // A list made anew asked for none.
    let folder = Arc::new(Folder::new("/nowhere/at/all".into()));
    let mut all = Drawings::default();
    assert!(all.checks(key(), "quick.png".into(), folder).is_none());
    assert!(all.get(&key()).is_none());
}

#[test]
fn a_folder_goes_once_no_picture_of_it_is_held() {
    let scratch = Scratch::new("preview-folder");
    let path = scratch.path().join("1");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("a.png"), "").unwrap();
    let folder = Arc::new(Folder::new(path.clone()));
    let mut all = Drawings::default();
    for (name, file) in [("a", "a.png"), ("b", "b.png")] {
        let drawn = Drawn::Picture(path.join(file));
        all.drew(
            (As::MAC, (name.into(), 0)),
            drawn,
            Some(Arc::clone(&folder)),
        );
    }
    drop(folder);
    all.get_mut(&(As::MAC, ("a".into(), 0)))
        .unwrap()
        .failed("no".into());
    assert!(path.exists());
    drop(all.clear());
    let until = Instant::now() + Duration::from_secs(10);
    while path.exists() && Instant::now() < until {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!path.exists());
}

/// The whole screen has a file of its own beside the view alone, until it cannot be read.
#[test]
fn a_picture_turns_to_another_kind_and_back() {
    let mut all = Drawings::default();
    all.drew(key(), Drawn::Picture("a/picture.png".into()), None);
    let drawing = all.get_mut(&key()).unwrap();
    let ends = |path: std::path::PathBuf, name: &str| path.ends_with(name);
    let coming = drawing.turned().unwrap();
    assert!(
        ends(coming.file(Kind::default()), "picture.png") && ends(coming.seen(), "picture.png")
    );
    let (whole, dark) = (Kind::new(false, true), Kind::new(true, false));
    coming.kind = whole;
    assert!(ends(coming.seen(), "picture.whole.png"));
    drawing.arrived();
    let shown = drawing.turned().unwrap();
    assert!(
        ends(shown.seen(), "picture.whole.png"),
        "it comes as it was turned"
    );
    shown.missing.push(whole);
    assert!(
        ends(shown.file(whole), "picture.png"),
        "the view alone is still there"
    );
    let both = Kind::new(true, true);
    assert!(ends(shown.file(dark), "picture.dark.png"));
    assert!(ends(shown.file(both), "picture.dark.whole.png"));
    shown.missing.push(both);
    assert_eq!(shown.nearest(both), dark, "the look counts before the size");
    shown.missing.push(dark);
    assert_eq!(shown.nearest(both), Kind::default());
}
