//! The tests of trying a build swapped in, and of rolling back, on the stand-in `oso.app` of
//! `install_tests`, signed ad hoc in a new scratch directory.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Startup, Trial, installed_by_oso, roll_back, startup, swap_in};
use crate::update::aside::tests::{end, running_in};
use crate::update::install::tests::{VERSION, ready, staged};
use crate::update::install::{clear_new, clear_new_with, installed_version};
use crate::update::note::{self, State, identity, new_of};
use crate::update::tests::Scratch;

/// The state the note is in.
fn state(browser: &Path) -> Option<State> {
    note::read(browser).unwrap().map(|n| n.state)
}

fn bad(browser: &Path) -> String {
    fs::read_to_string(browser.join("cef/bad")).unwrap_or_default()
}

#[test]
fn a_first_start_that_ends_early_tries_again_and_one_that_starts_is_kept() {
    let scratch = Scratch::new("trial");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    assert_eq!(
        Trial::begin(&browser, &app).map(|t| t.version().to_owned()),
        None
    );
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    let found = startup(&browser, &app, None);
    assert_eq!(found.browser_off, None);
    assert!(found.said[0].contains("holds CEF"), "{found:?}");
    let trial = Trial::begin(&browser, &app).unwrap();
    assert_eq!(state(&browser), Some(State::Trying));
    drop(trial);
    assert_eq!(state(&browser), Some(State::Swapped));
    let trial = Trial::begin(&browser, &app).unwrap();
    trial.done();
    assert_eq!(state(&browser), Some(State::Kept));
    assert!(!browser.join("cef").join(VERSION).join("pending").exists());
    assert!(Trial::begin(&browser, &app).is_none(), "tried once only");
    assert_eq!(
        swap_in(&browser, &app, || Ok(()))
            .unwrap()
            .map(|s| s.installs()),
        None
    );
}

#[test]
fn a_first_start_that_never_returned_is_rolled_back_at_the_next() {
    let scratch = Scratch::new("crash");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    // The process ends inside `CefInitialize`: the trial is never settled nor dropped. The
    // next start is another process, which the note's `by` tells apart (ADR 0212).
    std::mem::forget(Trial::begin(&browser, &app).unwrap());
    let mut ended = note::read(&browser).unwrap().unwrap();
    assert_eq!(ended.by, Some(std::process::id()));
    ended.by = Some(std::process::id().wrapping_add(1));
    note::write(&browser, &ended).unwrap();
    let found = startup(&browser, &app, None);
    let off = found.browser_off.unwrap();
    assert!(off.contains("did not finish starting"), "{off}");
    assert!(off.contains("oso-restart runs"), "{off}");
    assert_eq!(bad(&browser), format!("{VERSION}\n"));
    assert_ne!(installed_version(&app).as_deref(), Some(VERSION));
    assert_eq!(state(&browser), Some(State::Discard));
    // The process that came from the build rolled back from keeps the browser off.
    let ran_from = note::read(&browser).unwrap().unwrap().at_new;
    let again = startup(&browser, &app, Some(ran_from));
    assert!(
        again
            .browser_off
            .is_some_and(|off| off.contains("rolled back from"))
    );
    assert!(new_of(&app).exists());
    assert_eq!(startup(&browser, &app, None), Startup::default());
    assert!(
        !new_of(&app).exists(),
        "the build rolled back from is removed"
    );
    assert_eq!(state(&browser), None);
}

#[test]
fn a_failed_start_rolls_back_at_once() {
    let scratch = Scratch::new("failed");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    let said = Trial::begin(&browser, &app)
        .unwrap()
        .failed("the API hash differs");
    assert!(said[0].contains("the API hash differs"), "{said:?}");
    assert_eq!(bad(&browser), format!("{VERSION}\n"));
    assert_ne!(installed_version(&app).as_deref(), Some(VERSION));
}

#[test]
fn the_persons_rollback_marks_bad_and_swaps_at_the_next_restart() {
    let scratch = Scratch::new("back");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    let error = roll_back(&browser, &app).unwrap_err();
    assert!(error.contains("no build installed by oso"), "{error}");
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    Trial::begin(&browser, &app).unwrap().done();
    assert_eq!(roll_back(&browser, &app).unwrap(), VERSION);
    assert_eq!(bad(&browser), format!("{VERSION}\n"));
    assert_eq!(state(&browser), Some(State::Back));
    let swapped = swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    assert!(!swapped.installs());
    assert_ne!(installed_version(&app).as_deref(), Some(VERSION));
    assert_eq!(state(&browser), Some(State::Discard));
    let _ = startup(&browser, &app, None);
    assert!(!new_of(&app).exists());
}

#[test]
fn a_staged_build_swaps_nothing_into_a_bundle_replaced_since_and_the_next_install_clears_it() {
    let scratch = Scratch::new("stale");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    let exe = app.join("Contents/MacOS/oso");
    let was = scratch.0.join("was");
    fs::rename(&exe, &was).unwrap();
    fs::copy(&was, &exe).unwrap();
    let error = swap_in(&browser, &app, || Ok(())).unwrap_err();
    assert!(error.contains("not the copy the install made"), "{error}");
    // Nor once the bundle before is back: what is staged is no build to roll back to.
    fs::rename(&was, &exe).unwrap();
    only_clears(&browser, &app);
}

/// Another binary in `bundle`'s place, as an install from outside puts there: another inode.
fn replaced(bundle: &Path) {
    let exe = bundle.join("Contents/MacOS/oso");
    let copy = bundle.join("Contents/MacOS/oso.copy");
    fs::copy(&exe, &copy).unwrap();
    fs::rename(&copy, &exe).unwrap();
}

/// The note in `browser` only says that `oso.app.new` is oso's: nothing is swapped, tried or
/// rolled back by it, starts leave both as they are, and the next install clears the copy.
fn only_clears(browser: &Path, app: &Path) {
    let new = new_of(app);
    let note = note::read(browser).unwrap().unwrap();
    assert_eq!(note.state, State::Kept);
    assert!(
        swap_in(browser, app, || panic!("nothing to swap"))
            .unwrap()
            .is_none()
    );
    assert_eq!(startup(browser, app, identity(app)), Startup::default());
    assert!(Trial::begin(browser, app).is_none());
    assert_eq!(installed_by_oso(browser, app), None, "no rollback offered");
    assert!(roll_back(browser, app).is_err());
    assert_eq!(bad(browser), "");
    assert_eq!(note::read(browser).unwrap(), Some(note));
    assert!(new.exists(), "no start removes it");
    let _lock = note::lock(browser).unwrap();
    clear_new(browser, app, &new).unwrap();
    assert!(!new.exists());
    assert_eq!(state(browser), None);
}

/// `browser` with a build installed and kept, the build before in `oso.app.new`.
fn kept_build(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let (app, browser, served) = ready(scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    Trial::begin(&browser, &app).unwrap().done();
    (app, browser)
}

#[test]
fn a_bundle_replaced_from_outside_leaves_the_build_before_for_the_next_install_to_clear() {
    let scratch = Scratch::new("replaced");
    let (app, browser) = kept_build(&scratch);
    replaced(&app);
    assert_eq!(startup(&browser, &app, identity(&app)), Startup::default());
    only_clears(&browser, &app);
}

/// Neither an install nor a start removes a copy with another inode than the note's.
#[test]
fn a_copy_oso_did_not_make_is_never_cleared() {
    let scratch = Scratch::new("foreign");
    let (app, browser) = kept_build(&scratch);
    let new = new_of(&app);
    replaced(&new);
    {
        let _lock = note::lock(&browser).unwrap();
        let error = clear_new(&browser, &app, &new).unwrap_err();
        assert!(error.contains("not a copy this oso made"), "{error}");
    }
    assert_eq!(startup(&browser, &app, identity(&app)), Startup::default());
    assert_eq!(state(&browser), None, "the note names nothing any more");
    assert!(new.join("Contents/MacOS/oso").is_file());
}

/// The person put a bundle of their own, or a folder, where a build rolled back from was.
#[test]
fn a_copy_the_person_put_there_outlives_the_start_after_a_rollback() {
    for whole in [true, false] {
        let scratch = Scratch::new("discard-foreign");
        let (app, browser) = kept_build(&scratch);
        roll_back(&browser, &app).unwrap();
        swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
        assert_eq!(state(&browser), Some(State::Discard));
        let new = new_of(&app);
        fs::remove_dir_all(&new).unwrap();
        fs::create_dir_all(new.join("Contents/MacOS")).unwrap();
        fs::write(new.join("mine"), "mine").unwrap();
        if whole {
            fs::write(new.join("Contents/MacOS/oso"), "mine").unwrap();
        }
        for _ in 0..2 {
            assert_eq!(startup(&browser, &app, identity(&app)), Startup::default());
            assert_eq!(fs::read_to_string(new.join("mine")).unwrap(), "mine");
        }
        assert_eq!(state(&browser), None);
    }
}

/// The note as it reads once the volume has another device number: `device` for `oso.app` and
/// `new` for `oso.app.new`, neither the one it has now.
fn under(browser: &Path, device: u64, new: u64) {
    let mut note = note::read(browser).unwrap().unwrap();
    note.at_app.0 = note.at_app.0.wrapping_add(device);
    note.at_new.0 = note.at_new.0.wrapping_add(new);
    note::write(browser, &note).unwrap();
}

/// On the scratch directory's own volume, which is APFS as the state directory's is.
#[test]
fn a_note_holds_under_another_device_number_and_only_with_its_inodes() {
    let scratch = Scratch::new("renumbered");
    let (app, browser) = kept_build(&scratch);
    let now = note::read(&browser).unwrap().unwrap();
    under(&browser, 1, 1);
    assert_eq!(note::read(&browser).unwrap(), Some(now));
    assert_eq!(startup(&browser, &app, identity(&app)), Startup::default());
    assert_eq!(installed_by_oso(&browser, &app).as_deref(), Some(VERSION));
    let new = new_of(&app);
    // Two different old numbers: the note proves nothing, and the copy stays.
    under(&browser, 1, 2);
    let _lock = note::lock(&browser).unwrap();
    assert!(clear_new(&browser, &app, &new).is_err());
    assert!(new.exists());
    under(&browser, 0, u64::MAX);
    clear_new(&browser, &app, &new).unwrap();
    assert!(!new.exists());
}

#[test]
fn another_inode_under_another_device_number_is_not_osos_copy() {
    let scratch = Scratch::new("renumbered-foreign");
    let (app, browser) = kept_build(&scratch);
    let new = new_of(&app);
    under(&browser, 1, 1);
    replaced(&new);
    let _lock = note::lock(&browser).unwrap();
    let error = clear_new(&browser, &app, &new).unwrap_err();
    assert!(error.contains("not a copy this oso made"), "{error}");
    assert!(new.exists());
}

#[test]
fn cef_ends_only_for_a_swap_that_happens_and_a_refusal_swaps_nothing() {
    let scratch = Scratch::new("end-cef");
    let (app, browser, served) = ready(&scratch);
    // Nothing staged: CEF is not asked to end.
    let swapped = swap_in(&browser, &app, || panic!("CEF ended with nothing to swap")).unwrap();
    assert!(swapped.is_none());
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    let error = swap_in(&browser, &app, || {
        Err("the browser's pages did not close".into())
    })
    .unwrap_err();
    assert_eq!(error, "the browser's pages did not close");
    assert_eq!(state(&browser), Some(State::Staged));
    assert!(new_of(&app).exists());
    let mut ended = false;
    swap_in(&browser, &app, || {
        ended = true;
        Ok(())
    })
    .unwrap()
    .unwrap();
    assert!(ended);
    assert_eq!(state(&browser), Some(State::Swapped));
}

/// The entries of `browser/kept/`, by name.
fn kept_aside(browser: &Path) -> Vec<String> {
    fs::read_dir(browser.join("kept"))
        .map(|list| {
            list.flatten()
                .map(|i| i.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A build rolled back from, that a process still runs from at the next start, a session's
/// host of it (ADR 0320): kept aside, and removed by the start after that process ended.
#[test]
fn a_build_rolled_back_from_that_a_process_runs_from_is_kept_aside_until_it_ends() {
    let scratch = Scratch::new("discard-used");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    Trial::begin(&browser, &app).unwrap().done();
    roll_back(&browser, &app).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    assert_eq!(state(&browser), Some(State::Discard));
    let host = running_in(&new_of(&app));
    let found = startup(&browser, &app, None);
    assert!(!new_of(&app).exists(), "the slot is free");
    assert_eq!(state(&browser), None);
    let names = kept_aside(&browser);
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(
        names[0].starts_with(&format!("cef-{VERSION}-")),
        "{names:?}"
    );
    assert!(
        found.said.iter().any(|s| s.contains("stays in")),
        "{found:?}"
    );
    end(host);
    let found = startup(&browser, &app, None);
    assert!(kept_aside(&browser).is_empty());
    assert!(
        found
            .said
            .iter()
            .any(|s| s.starts_with("oso: removed cef-")),
        "{found:?}"
    );
}

/// The build before, that a process still runs from at the next install: kept aside, so that
/// the install goes on, and a stranger's copy is still refused.
#[test]
fn the_build_before_that_a_process_runs_from_is_kept_aside_at_the_next_install() {
    let scratch = Scratch::new("clear-used");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    Trial::begin(&browser, &app).unwrap().done();
    assert_eq!(state(&browser), Some(State::Kept));
    let new = new_of(&app);
    let host = running_in(&new);
    {
        let _lock = note::lock(&browser).unwrap();
        clear_new(&browser, &app, &new).unwrap();
    }
    assert!(!new.exists());
    assert_eq!(state(&browser), None);
    let names = kept_aside(&browser);
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(
        browser
            .join("kept")
            .join(&names[0])
            .join("oso.app/Contents/MacOS/sleeping")
            .is_file()
    );
    end(host);
}

/// A copy that can be neither removed nor kept aside stops the install, and stays with its
/// note, as it was.
#[test]
fn a_build_before_that_cannot_be_kept_aside_stops_the_install() {
    let scratch = Scratch::new("clear-stuck");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    Trial::begin(&browser, &app).unwrap().done();
    fs::write(browser.join("kept"), "").unwrap();
    let new = new_of(&app);
    let error = clear_new_with(&browser, &app, &new, &|_| Ok(true)).unwrap_err();
    assert!(error.contains("nor keep it aside"), "{error}");
    assert!(new.exists());
    assert_eq!(state(&browser), Some(State::Kept));
}

/// A build rolled back from that is gone already, as removed by hand: its note goes, and
/// nothing is said.
#[test]
fn a_build_rolled_back_from_that_is_gone_drops_its_note_quietly() {
    let scratch = Scratch::new("discard-gone");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    Trial::begin(&browser, &app).unwrap().done();
    roll_back(&browser, &app).unwrap();
    swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    fs::remove_dir_all(new_of(&app)).unwrap();
    assert_eq!(startup(&browser, &app, None), Startup::default());
    assert_eq!(state(&browser), None);
}
