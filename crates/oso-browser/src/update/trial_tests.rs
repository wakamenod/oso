//! The tests of trying a build swapped in, and of rolling back, on the stand-in `oso.app` of
//! `install_tests`, signed ad hoc in a new scratch directory.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::fs;
use std::path::Path;

use super::{Startup, Trial, roll_back, startup, swap_in};
use crate::update::aside::tests::{end, running_in};
use crate::update::install::tests::{VERSION, ready, staged};
use crate::update::install::{clear_new, clear_new_with, installed_version};
use crate::update::note::{self, State, new_of};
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
fn a_note_for_a_bundle_replaced_since_is_dropped_and_swaps_nothing() {
    let scratch = Scratch::new("stale");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    // `just install` puts a new binary in place: another inode.
    let exe = app.join("Contents/MacOS/oso");
    let copy = app.join("Contents/MacOS/oso.copy");
    fs::copy(&exe, &copy).unwrap();
    fs::rename(&copy, &exe).unwrap();
    let error = swap_in(&browser, &app, || Ok(())).unwrap_err();
    assert!(error.contains("not the copy the install made"), "{error}");
    assert_eq!(state(&browser), None);
    assert!(new_of(&app).exists(), "a copy no note names is left alone");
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
    assert_eq!(
        error,
        "the browser's pages did not close; nothing was swapped"
    );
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
