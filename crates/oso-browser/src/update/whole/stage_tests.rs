//! The tests of staging a waiting dist into `oso.app.new`, and of the oso before it rolling it
//! back when opened by hand, on stand-ins in a new scratch directory.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::Verify;
use super::super::stand_ins::{Passes, own, scratch, waiting_and_running};

#[test]
fn a_waiting_dist_is_moved_beside_the_running_one_and_noted_staged() {
    use crate::update::note::{self, State, identity, new_of};
    let dir = scratch("stage");
    let browser = dir.join("browser");
    let (app, _) = waiting_and_running(&dir, &browser);
    let mut steps = Vec::new();
    let staged = super::stage_with(&Passes(true), &browser, &app, &own(5), 8, &mut |step| {
        steps.push(step.place());
    });
    assert_eq!(steps, [(1, 4), (2, 4), (3, 4)], "the restart is the fourth");
    assert_eq!(staged, Ok("dist-8".to_owned()));
    let new = new_of(&app);
    assert!(new.join("Contents/Info.plist").is_file());
    assert!(!browser.join("dist/8").exists(), "moved, not copied");
    let note = note::read(&browser).unwrap().unwrap();
    assert_eq!(note.state, State::Staged);
    assert_eq!(note.version, "dist-8");
    assert_eq!(note.app, app);
    assert_eq!(Some(note.at_app), identity(&app));
    assert_eq!(Some(note.at_new), identity(&new));
    // Nothing waits any more.
    let again = super::stage_with(&Passes(true), &browser, &app, &own(5), 8, &mut |_| {});
    assert_eq!(
        again,
        Err("dist-8 no longer waits; dist-update-check looks again".to_owned())
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dist_is_not_staged_unless_it_waits_checks_out_and_oso_app_new_is_oso_s() {
    use crate::update::note::new_of;
    let dir = scratch("stage-refused");
    let browser = dir.join("browser");
    let (app, _) = waiting_and_running(&dir, &browser);
    let stage = |verify: &Passes, own_number: u32, number: u32| {
        super::stage_with(
            verify,
            &browser,
            &app,
            &own(own_number),
            number,
            &mut |_| {},
        )
    };
    assert_eq!(
        stage(&Passes(true), 5, 9),
        Err("dist-9 no longer waits; dist-update-check looks again".to_owned())
    );
    assert_eq!(
        stage(&Passes(true), 8, 8),
        Err("dist-8 no longer waits; dist-update-check looks again".to_owned())
    );
    assert_eq!(
        stage(&Passes(false), 5, 8),
        Err("it is not notarized".to_owned())
    );
    assert!(browser.join("dist/8/oso.app").is_dir(), "left waiting");
    // A copy beside the app that oso did not make stays, and stops the install.
    fs::create_dir_all(new_of(&app)).unwrap();
    let foreign = stage(&Passes(true), 5, 8);
    assert!(
        foreign.as_ref().is_err_and(
            |why| why.ends_with("is there and is not a copy this oso made; move it away first")
        ),
        "{foreign:?}"
    );
    assert!(new_of(&app).is_dir());
    fs::remove_dir_all(new_of(&app)).unwrap();
    super::super::mark_bad(&browser, 8).unwrap();
    assert_eq!(
        stage(&Passes(true), 5, 8),
        Err("dist-8 was rolled back from, and is not installed again".to_owned())
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// Signatures that pass while the dist waits, and once it is beside `oso.app` do as `beside`
/// does.
struct Beside<F: Fn() -> Result<(), String>> {
    new: PathBuf,
    beside: F,
}

impl<F: Fn() -> Result<(), String>> Verify for Beside<F> {
    fn verify(&self, app: &Path, _: &str, _: &Path) -> Result<(), String> {
        if app == self.new {
            (self.beside)()
        } else {
            Ok(())
        }
    }

    fn assess(&self, _: &Path, _: &Path) -> Result<(), String> {
        Ok(())
    }
}

/// oso ends while the dist is checked beside `oso.app`: the note names the copy already, and the
/// next start removes it.
#[test]
fn a_dist_whose_staging_was_cut_short_is_removed_at_the_next_start() {
    use crate::update::note::{self, State, identity, new_of};
    let dir = scratch("cut-short");
    let browser = dir.join("browser");
    let (app, _) = waiting_and_running(&dir, &browser);
    let new = new_of(&app);
    let cut = Beside {
        new: new.clone(),
        beside: || panic!("oso ends here"),
    };
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::stage_with(&cut, &browser, &app, &own(5), 8, &mut |_| {})
    }));
    assert!(ended.is_err());
    let note = note::read(&browser).unwrap().unwrap();
    assert_eq!(
        (note.state, Some(note.at_new)),
        (State::Discard, identity(&new))
    );
    let found = crate::update::startup(&browser, &app, identity(&app));
    assert_eq!(found, crate::update::Startup::default());
    assert!(!new.exists());
    assert_eq!(note::read(&browser).unwrap(), None);
    fs::remove_dir_all(&dir).unwrap();
}

/// Another bundle takes the dist's place while it is checked there: refused, and left alone.
#[test]
fn a_copy_put_in_the_dists_place_while_it_is_checked_stays() {
    use crate::update::note::{self, new_of};
    let dir = scratch("put-there");
    let browser = dir.join("browser");
    let (app, _) = waiting_and_running(&dir, &browser);
    let new = new_of(&app);
    for passes in [true, false] {
        let (app, new) = (&app, &new);
        if !passes {
            fs::remove_dir_all(new).unwrap();
            let _ = waiting_and_running(&dir, &browser);
        }
        let put = Beside {
            new: new.clone(),
            beside: || {
                fs::write(new.join("mine"), "mine").unwrap();
                fs::write(new.join("Contents/MacOS/other"), "mine").unwrap();
                fs::rename(
                    new.join("Contents/MacOS/other"),
                    new.join("Contents/MacOS/oso"),
                )
                .unwrap();
                if passes {
                    Ok(())
                } else {
                    Err("it is not notarized".to_owned())
                }
            },
        };
        assert!(super::stage_with(&put, &browser, app, &own(5), 8, &mut |_| {}).is_err());
        assert_eq!(fs::read_to_string(new.join("mine")).unwrap(), "mine");
        assert_eq!(note::read(&browser).unwrap(), None);
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dist_refused_beside_oso_app_leaves_neither_a_copy_nor_a_note() {
    use crate::update::note::{self, new_of};
    let dir = scratch("refused-beside");
    let browser = dir.join("browser");
    let (app, _) = waiting_and_running(&dir, &browser);
    let new = new_of(&app);
    let refuses = Beside {
        new: new.clone(),
        beside: || Err("it is not notarized".to_owned()),
    };
    let staged = super::stage_with(&refuses, &browser, &app, &own(5), 8, &mut |_| {});
    assert_eq!(staged, Err("it is not notarized".to_owned()));
    assert!(!new.exists());
    assert_eq!(note::read(&browser).unwrap(), None);
    fs::remove_dir_all(&dir).unwrap();
}

/// A dist staged and swapped in as `oso-restart` leaves it: `oso.app` the dist, `oso.app.new`
/// the build before, the note `swapped`. Gives the bundle and the build before's identity.
fn swapped_in(
    dir: &std::path::Path,
    browser: &std::path::Path,
) -> (std::path::PathBuf, Option<(u64, u64)>) {
    use crate::update::note::{self, State, identity, new_of};
    let (app, _) = waiting_and_running(dir, browser);
    super::stage_with(&Passes(true), browser, &app, &own(5), 8, &mut |_| {}).unwrap();
    let new = new_of(&app);
    oso_platform::file_meta::swap(&app, &new).unwrap();
    let staged = note::read(browser).unwrap().unwrap();
    note::write(browser, &staged.swapped(State::Swapped)).unwrap();
    (app, identity(&new))
}

#[test]
fn a_dist_is_on_trial_from_its_own_start_until_its_browser_starts() {
    use crate::update::note::{self, State, identity};
    let dir = scratch("trial");
    let browser = dir.join("browser");
    let (app, _) = swapped_in(&dir, &browser);
    let first = crate::update::startup(&browser, &app, identity(&app));
    assert_eq!(first.browser_off, None);
    assert!(
        first.said[0].starts_with("oso: this is oso dist-8, on trial"),
        "{:?}",
        first.said
    );
    let note = note::read(&browser).unwrap().unwrap();
    assert_eq!(note.state, State::Trying);
    assert_eq!(note.by, Some(std::process::id()));
    // The same process looks again, as its loader does: nothing is rolled back.
    let again = crate::update::startup(&browser, &app, identity(&app));
    assert_eq!(again.browser_off, None);
    // Its browser starts: the trial is this process's, and settles.
    let trial = crate::update::Trial::begin(&browser, &app).unwrap();
    trial.done();
    let kept = note::read(&browser).unwrap().unwrap();
    assert_eq!((kept.state, kept.by), (State::Kept, None));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dist_whose_process_ended_unsettled_is_tried_again_or_rolled_back() {
    use crate::update::note::{self, State, identity};
    let dir = scratch("ended");
    let browser = dir.join("browser");
    let (app, _) = swapped_in(&dir, &browser);
    // Ended at exit before its browser started: tried again next time.
    let _ = crate::update::startup(&browser, &app, identity(&app));
    crate::update::release_trial(&browser);
    assert_eq!(note::read(&browser).unwrap().unwrap().state, State::Swapped);
    // A trial dropped unsettled does the same.
    let _ = crate::update::startup(&browser, &app, identity(&app));
    drop(crate::update::Trial::begin(&browser, &app).unwrap());
    assert_eq!(note::read(&browser).unwrap().unwrap().state, State::Swapped);
    // Ended otherwise, as by a crash: another process's start finds it `trying` by one that
    // is gone, and rolls it back.
    let _ = crate::update::startup(&browser, &app, identity(&app));
    let mut crashed = note::read(&browser).unwrap().unwrap();
    crashed.by = Some(std::process::id().wrapping_add(1));
    note::write(&browser, &crashed).unwrap();
    // Exit's release leaves another process's trial alone.
    crate::update::release_trial(&browser);
    assert_eq!(note::read(&browser).unwrap().unwrap(), crashed);
    let found = crate::update::startup(&browser, &app, identity(&app));
    let off = found.browser_off.unwrap();
    assert!(
        off.starts_with("oso dist-8 did not finish starting"),
        "{off}"
    );
    assert_eq!(fs::read_to_string(browser.join("dist/bad")).unwrap(), "8\n");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_oso_before_a_dist_opened_by_hand_rolls_the_dist_back() {
    use crate::update::note::{self, Note};
    let dir = scratch("by-hand");
    let browser = dir.join("browser");
    let (app, before) = swapped_in(&dir, &browser);
    // The build before, opened from oso.app.new, rolls the dist back.
    let found = crate::update::startup(&browser, &app, before);
    let off = found.browser_off.unwrap();
    assert!(off.starts_with("oso dist-8 was not kept"), "{off}");
    assert!(
        found.said.iter().all(|s| s.starts_with("oso: ")),
        "{:?}",
        found.said
    );
    assert_eq!(fs::read_to_string(browser.join("dist/bad")).unwrap(), "8\n");
    // A test binary has no team, so the dist's copy cannot be shown to be one, and is not
    // swapped back: the note goes, and the person is told to install again.
    assert!(off.contains("could not be put back"), "{off}");
    assert_eq!(note::read(&browser).unwrap(), None::<Note>);
    fs::remove_dir_all(&dir).unwrap();
}
