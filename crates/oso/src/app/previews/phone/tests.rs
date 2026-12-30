//! Tests of drawing in oso's simulator, with scripts in the place of `xcrun` and `simctl`.
//!
//! Must not depend on: Xcode, a real simulator, or oso's own state directory.

use std::cell::RefCell;

use super::super::picture::{As, Drawings, Drawn, Ended, Kind, On, Tells};
use super::super::simulator::own::tests::SIMCTL;
use super::super::swift::tests::{CARD, Project};
use super::super::swift::{Job, draw};
use super::*;

const PATIENCE: Duration = Duration::from_secs(60);
const IPHONE: As = As {
    on: On::IPhone,
    large: false,
    model: None,
    wide: false,
};

fn project(name: &str) -> Project {
    let mut project = Project::new(name);
    let script = project.scratch.file("simctl", SIMCTL.as_bytes());
    project.place.phones.fake = Some(Simctl::fake(&script, PATIENCE));
    project
}

fn model(project: &Project) -> Model {
    match drawn(project, None).0 {
        Err(Failed::Asks(model)) => model,
        other => panic!("{other:?}"),
    }
}

/// Draws the card on the iPhone: the picture's text, and what was told meanwhile.
fn drawn(project: &Project, makes: Option<Model>) -> (Result<String, Failed>, Vec<&'static str>) {
    let job = Job {
        drawn_as: IPHONE,
        makes,
        ..project.job(CARD, 0)
    };
    job_drawn(project, &job)
}

fn job_drawn(project: &Project, job: &Job) -> (Result<String, Failed>, Vec<&'static str>) {
    let told = RefCell::new(Vec::new());
    let tells = |tells| {
        told.borrow_mut().push(match tells {
            Tells::Waits(true) => "waits",
            Tells::Waits(false) => "is on",
            Tells::Quick(..) => "quick",
        });
    };
    // The picture goes with its folder, on a thread, so it is read while that is held.
    let mut folder = None;
    let place = (&project.place, &mut folder);
    let drew = draw(job, &project.tools, place, &project.handle, &tells);
    let text = drew.map(|new| fs::read_to_string(new.expect("a new one")).unwrap());
    drop(folder);
    (text, told.into_inner())
}

fn read(project: &Project, name: &str) -> String {
    fs::read_to_string(project.scratch.path().join(name)).unwrap_or_default()
}

#[test]
fn it_is_made_only_after_a_yes_to_that_model_and_stays_on_for_the_next() {
    let project = project("phone-yes");
    let model = model(&project);
    let calls = read(&project, "log");
    assert!(
        !calls.contains("create") && !calls.contains("boot"),
        "{calls}"
    );
    assert_eq!(project.asked(), "", "nothing was built");
    let mut other = model.clone();
    other.name = "iPhone 16".into();
    assert_eq!(
        drawn(&project, Some(other)).0,
        Err(Failed::Asks(model.clone()))
    );

    let (picture, told) = drawn(&project, Some(model));
    assert!(picture.unwrap().starts_with("oso_preview_"));
    assert_eq!(told, ["waits", "is on"]);
    // The copy has an ID of its own, and none of the other programs.
    let launched = read(&project, "launched");
    assert!(
        launched.starts_with("invalid.example.app.oso-preview "),
        "{launched}"
    );
    let installed = project.scratch.path().join("installed");
    assert_eq!(
        fs::read_to_string(installed.join("Card")).unwrap(),
        "drawer\n"
    );
    assert!(!installed.join("PlugIns").exists() && !installed.join("Watch").exists());
    assert!(project.asked().contains("-apple-ios16.4-simulator"));

    let (picture, told) = drawn(&project, None);
    picture.unwrap();
    assert!(told.is_empty(), "it is on: {told:?}");
    assert_eq!(read(&project, "log").matches("boot ").count(), 1);
    project.place.phones.shut_down().unwrap();
    assert_eq!(read(&project, "log").matches("shutdown").count(), 1);
    let (picture, told) = drawn(&project, None);
    picture.unwrap();
    assert_eq!(told, ["waits", "is on"]);
    // It is this oso's, so nothing else holds it up.
    assert_eq!(project.place.phones.delete(&project.tools.state), Ok(true));
    assert_eq!(project.place.phones.delete(&project.tools.state), Ok(false));
    assert!(matches!(drawn(&project, None).0, Err(Failed::Asks(_))));
}

#[test]
fn after_an_edit_the_file_alone_is_drawn_first_here_too() {
    let project = project("phone-quick");
    project.says_commands_of("Debug-iphonesimulator/Card.app");
    project.scratch.file("quick-code", b"code\n");
    let model = model(&project);
    let mut job = Job {
        drawn_as: IPHONE,
        makes: Some(model),
        ..project.job(CARD, 0)
    };
    let mut last = None;
    let mut told = |job: &Job| {
        let told = RefCell::new(Vec::new());
        let tells = |tells| told.borrow_mut().push(matches!(tells, Tells::Quick(..)));
        let place = (&project.place, &mut last);
        draw(job, &project.tools, place, &project.handle, &tells).unwrap();
        told.into_inner()
    };
    assert_eq!(told(&job), [false, false]);
    job.edited = Some(job.file.clone());
    let text = fs::read_to_string(&job.file).unwrap();
    fs::write(&job.file, format!("{text}// an edit\n")).unwrap();
    assert_eq!(told(&job), [true]);
}

/// The simulator keeps its size, so it is told only of another one, and once each time it was turned on.
#[test]
fn the_text_size_is_set_before_a_drawing_that_needs_another() {
    let project = project("phone-text");
    let model = model(&project);
    let draws = |large| {
        let job = Job {
            drawn_as: As { large, ..IPHONE },
            makes: Some(model.clone()),
            ..project.job(CARD, 0)
        };
        job_drawn(&project, &job).0.unwrap();
        let set = read(&project, "log").matches("ui ").count();
        (read(&project, "text"), set)
    };
    let largest = "accessibility-extra-extra-extra-large\n";
    assert_eq!(draws(false), ("large\n".into(), 1));
    assert_eq!(draws(false), ("large\n".into(), 1));
    assert_eq!(draws(true), (largest.into(), 2));
    assert_eq!(draws(true), (largest.into(), 2));
    assert_eq!(draws(false), ("large\n".into(), 3));
    draws(true);
    project.place.phones.shut_down().unwrap();
    assert_eq!(draws(false), ("large\n".into(), 5), "it was kept");
}

/// Only one is on, and the first stays on until the person has agreed to the other.
#[test]
fn a_picked_model_is_drawn_in_its_own_and_the_other_is_turned_off() {
    let project = project("phone-model");
    let plain = model(&project);
    let all = project.place.phones.models(&project.tools.state).unwrap();
    let picked = all[1].0.clone();
    let draws = |picked: Option<&Model>, makes: Option<&Model>| {
        let job = Job {
            drawn_as: IPHONE,
            picked: picked.cloned(),
            makes: makes.cloned(),
            ..project.job(CARD, 0)
        };
        job_drawn(&project, &job).0
    };
    let count = |of: &str| read(&project, "log").matches(of).count();
    draws(None, Some(&plain)).unwrap();
    let asks = draws(Some(&picked), Some(&plain));
    assert_eq!(asks, Err(Failed::Asks(picked.clone())));
    assert_eq!((count("create"), count("shutdown")), (1, 0));
    draws(Some(&picked), Some(&picked)).unwrap();
    assert_eq!((count("create"), count("shutdown")), (2, 1));
    draws(None, None).unwrap();
    assert_eq!((count("create"), count("shutdown")), (2, 2));
    // The same one by its name.
    draws(Some(&plain), None).unwrap();
    assert_eq!((count("create"), count("shutdown")), (2, 2));
    project.place.phones.shut_down().unwrap();
    assert_eq!(project.place.phones.delete(&project.tools.state), Ok(true));
    assert_eq!(count("delete"), 2);
}

/// An app says in its `UIDeviceFamily` what it is for: 1 is the iPhone and 2 the iPad.
#[test]
fn an_ipad_is_told_its_orientation_and_draws_only_an_app_that_is_for_it() {
    let project = project("phone-ipad");
    let plain = model(&project);
    let all = project.place.phones.models(&project.tools.state).unwrap();
    let ipad = all[2].0.clone();
    assert!(ipad.is_ipad() && !plain.is_ipad());
    let draws = |picked: Option<&Model>, wide: bool| {
        let job = Job {
            drawn_as: As { wide, ..IPHONE },
            picked: picked.cloned(),
            makes: Some(picked.unwrap_or(&plain).clone()),
            ..project.job(CARD, 0)
        };
        job_drawn(&project, &job).0
    };
    let orientation = || {
        let with = read(&project, "launched-with");
        let (_, after) = with.split_once("-OsoOrientation ")?;
        after.split(' ').next().map(str::to_owned)
    };
    draws(None, false).unwrap();
    assert_eq!(orientation(), None, "an iPhone is not turned");
    draws(Some(&ipad), false).unwrap();
    assert_eq!(orientation().as_deref(), Some("portrait"));
    draws(Some(&ipad), true).unwrap();
    assert_eq!(orientation().as_deref(), Some("landscape"));

    let says = |families: &[u8], picked, why: Option<&str>| {
        project.scratch.file("family", families);
        let drew = draws(picked, false);
        match why {
            None => assert!(drew.is_ok(), "{drew:?}"),
            Some(why) => assert_eq!(drew, Err(Failed::Because(why.into()))),
        }
    };
    says(b"[1,2]", Some(&ipad), None);
    says(b"[1]", Some(&ipad), Some("The app is not for the iPad."));
    says(b"[1]", None, None);
    let alone = "The app is for the iPad alone: in the list, m picks one.";
    says(b"[2]", None, Some(alone));
}

/// The drawing program puts an empty file beside a picture it took while the view was still changing.
#[test]
fn a_picture_of_a_view_that_still_changed_says_so() {
    let project = project("phone-changes");
    let job = Job {
        drawn_as: IPHONE,
        makes: Some(model(&project)),
        ..project.job(CARD, 0)
    };
    let changing = || {
        let mut folder = None;
        let place = (&project.place, &mut folder);
        let to = draw(&job, &project.tools, place, &project.handle, &|_| {});
        let (to, mut all) = (to.unwrap().expect("a new one"), Drawings::default());
        let (shown, _) = all.drew((IPHONE, ("a".into(), 0)), Drawn::Picture(to), folder);
        let mut shown = shown.unwrap();
        [Kind::default(), Kind::new(true, false)].map(|kind| {
            shown.kind = kind;
            shown.was_changing()
        })
    };
    assert_eq!(changing(), [false, false]);
    project.scratch.file("changes", b"");
    assert_eq!(changing(), [false, true], "the dark one alone");
}

/// A picture with the wrong size would not say so.
#[test]
fn without_the_text_size_nothing_is_drawn() {
    let project = project("phone-no-text");
    let model = model(&project);
    project.scratch.file("sizes-not", b"");
    let why = drawn(&project, Some(model)).0.unwrap_err();
    assert!(
        matches!(&why, Failed::Because(why) if why.contains("no such size")),
        "{why:?}"
    );
    assert!(!project.scratch.path().join("launched").exists());
}

/// `simctl` says 0 for each, so its file says why.
#[test]
fn what_the_program_said_and_a_missing_picture_are_told() {
    let project = project("phone-says");
    let model = model(&project);
    project.scratch.file("draws-not", b"");
    let why = |said: &str| {
        project.scratch.file("says", said.as_bytes());
        drawn(&project, Some(model.clone())).0.unwrap_err()
    };
    let crashed = why("Card/Row.swift:9: Fatal error: no row\n");
    assert!(
        matches!(&crashed, Failed::Because(why) if why.contains("Fatal error: no row")),
        "{crashed:?}"
    );
    assert!(matches!(
        why("\noso: the app has no such preview\n"),
        Failed::Scheme(_)
    ));
    // The calls went well: it stays on.
    assert_eq!(read(&project, "log").matches("boot ").count(), 1);
}

#[test]
fn one_that_hangs_or_is_stopped_is_ended_in_the_simulator_too() {
    let project = project("phone-hangs");
    let model = model(&project);
    drawn(&project, Some(model)).0.unwrap();
    project.scratch.file("hangs", b"");
    let app = project.scratch.path().join("installed");
    let copy = project.scratch.path().join("copy");
    fs::rename(app, &copy).unwrap();
    let trust = crate::git::TrustedRoot::for_tests(project.scratch.path().join("app"));
    let run = Run {
        trust: &trust,
        handle: &project.handle,
    };
    let phones = &project.place.phones;
    let turn = phones
        .take(&project.tools.state, (None, None), &project.handle.simctl)
        .unwrap();
    let phone = turn.phone().unwrap();
    let hangs = |limit| {
        let args = ["L", "F", "P", "2", "a", "b", "c"].map(OsString::from);
        let to = (project.scratch.path(), limit);
        phone.draw((&copy, "an.id"), args.into(), to, run)
    };
    let late = hangs(Duration::from_millis(300)).unwrap_err();
    assert!(
        matches!(&late, Failed::Because(why) if why.contains("was ended")),
        "{late:?}"
    );
    assert_eq!(read(&project, "log").matches("terminate").count(), 1);

    fs::remove_file(project.scratch.path().join("launched")).ok();
    std::thread::scope(|scope| {
        let (handle, launched) = (&project.handle, project.scratch.path().join("launched"));
        scope.spawn(move || {
            let until = std::time::Instant::now() + PATIENCE;
            while !launched.exists() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            handle.simctl.stop();
        });
        assert_eq!(hangs(PATIENCE), Err(Failed::Stopped));
    });
    assert_eq!(read(&project, "log").matches("terminate").count(), 2);
    trust.revoke();
    fs::remove_file(project.scratch.path().join("launched")).unwrap();
    assert!(hangs(PATIENCE).is_err());
    assert!(!project.scratch.path().join("launched").exists());
}

/// `C-g` as `simctl` is asked to turn it on: that may never have begun, so the next drawing asks again.
#[test]
fn a_start_that_was_stopped_is_begun_again() {
    let project = project("phone-start");
    let model = model(&project);
    project.scratch.file("boots-not", b"");
    let (phones, state) = (&project.place.phones, &project.tools.state);
    let asked = project.scratch.path().join("asked-to");
    let handle = Handle::default();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let until = std::time::Instant::now() + PATIENCE;
            while !asked.exists() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            handle.stop();
        });
        let stopped = phones.take(state, (None, Some(&model)), &handle).err();
        assert_eq!(stopped, Some(Failed::Stopped));
    });
    drawn(&project, None).0.unwrap();
    assert_eq!(read(&project, "log").matches("create").count(), 1);
}

#[test]
fn an_exit_shuts_it_down_without_waiting_for_the_drawing() {
    let project = project("phone-exit");
    let model = model(&project);
    drawn(&project, Some(model)).0.unwrap();
    let phones = &project.place.phones;
    // A drawing has it.
    let _turn = phones
        .take(&project.tools.state, (None, None), &Handle::default())
        .unwrap();
    phones.leave();
    phones.leave();
    let until = std::time::Instant::now() + PATIENCE;
    while !read(&project, "log").contains("shutdown") && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(read(&project, "log").matches("shutdown").count(), 1);
}

#[test]
fn a_mac_and_an_iphone_say_apart_what_they_are_not_for() {
    let project = project("phone-not");
    project.scratch.file(
        "broken",
        b"xcodebuild: error: Unable to find a destination matching the provided one:\n",
    );
    let model = model(&project);
    assert_eq!(
        drawn(&project, Some(model)).0,
        Err(Failed::NotFor(On::IPhone))
    );
    let mac = job_drawn(&project, &project.job(CARD, 0)).0;
    assert_eq!(mac, Err(Failed::NotFor(On::Mac)));
    let key = (String::new(), 0);
    let ended = super::super::swift::told(&key, mac.map(|_| None));
    assert_eq!(ended, Ended::NotFor(On::Mac));
}
