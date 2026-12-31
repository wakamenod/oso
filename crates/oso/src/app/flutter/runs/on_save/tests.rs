//! What a run keeps of the saves that ask for its reload (ADR 0343, step 8).
//!
//! Must not depend on: a run's thread, the window or files. Which files count is tested in the editor,
//! and the order of the whole in the flows.

use super::{NotTested, OnSave, Reload, with_tests};

#[test]
fn saves_wait_for_one_reload_and_those_during_it_for_one_more() {
    let mut saves = OnSave::default();
    saves.saved();
    saves.saved();
    assert!(saves.waits);
    assert!(!saves.sent(Reload::Saved));
    assert!(!saves.waits, "one for both");
    saves.saved();
    assert!(!saves.answered(true));
    assert!(saves.waits, "its file may have been read before the save");
    // One by hand takes the file too.
    saves.sent(Reload::ByHand);
    assert!(!saves.waits);
}

#[test]
fn an_app_that_takes_none_at_a_save_forgets_those_of_its_build() {
    let mut saves = OnSave::default();
    saves.saved();
    saves.begun(false);
    assert!(!saves.waits);
    saves.saved();
    assert!(!saves.waits);
    let mut saves = OnSave::default();
    saves.saved();
    saves.begun(true);
    assert!(saves.waits, "once it runs");
}

#[test]
fn a_failure_after_a_failure_is_told_apart_until_a_reload_is_done() {
    let mut saves = OnSave::default();
    assert!(!saves.sent(Reload::Saved));
    assert!(!saves.answered(false), "the first");
    assert!(saves.sent(Reload::Saved), "the log's window stays as it is");
    assert!(saves.answered(false));
    assert!(!saves.sent(Reload::ByHand), "asked for by the person");
    assert!(saves.answered(true), "the failures end");
    assert!(!saves.sent(Reload::Saved));
    assert!(!saves.answered(false), "a first one again");
}

fn unsaved() -> NotTested {
    let say = |file: &str| format!("Tests not run: {file} is not saved");
    NotTested::new(say("lib/b.dart"), say("b.dart"))
}

#[test]
fn why_no_tests_ran_is_said_by_the_reload_that_has_the_save_and_no_later_one() {
    let mut saves = OnSave::default();
    saves.saved();
    saves.sent(Reload::Saved);
    saves.tested(Some(unsaved()), true);
    assert_eq!(saves.not_tested(), Some(unsaved()));
    assert_eq!(saves.not_tested(), None, "once");

    // A save during a reload: that reload's end would take the words away, so it says them too.
    saves.saved();
    saves.tested(Some(unsaved()), true);
    assert_eq!(saves.not_tested(), Some(unsaved()));
    saves.sent(Reload::Saved);
    assert_eq!(saves.not_tested(), Some(unsaved()));

    // The next save's tests run, or are still to be judged.
    saves.tested(Some(unsaved()), true);
    saves.tested(None, true);
    assert_eq!(saves.not_tested(), None);
    saves.tested(Some(unsaved()), true);
    saves.saved();
    saves.sent(Reload::Saved);
    assert_eq!(saves.not_tested(), None);

    // With no reload to come, a later one by hand says nothing of it.
    saves.tested(Some(unsaved()), false);
    saves.sent(Reload::ByHand);
    assert_eq!(saves.not_tested(), None);
}

#[test]
fn one_line_says_both_and_what_there_is_room_for_when_it_is_too_long() {
    let why = unsaved();
    let done = |columns| with_tests("Reloaded app in 320 ms".into(), true, Some(&why), columns);
    assert_eq!(
        done(80),
        "Reloaded app in 320 ms. Tests not run: lib/b.dart is not saved"
    );
    assert_eq!(
        done(60),
        "Reloaded app in 320 ms. Tests not run: b.dart is not saved"
    );
    assert_eq!(done(50), "Tests not run: lib/b.dart is not saved");
    assert_eq!(done(35), "Tests not run: b.dart is not saved");
    let failed = |columns| with_tests("app: reload failed: no".into(), false, Some(&why), columns);
    assert_eq!(
        failed(80),
        "app: reload failed: no. Tests not run: lib/b.dart is not saved"
    );
    assert_eq!(
        failed(60),
        "app: reload failed: no. Tests not run: b.dart is not saved"
    );
    assert_eq!(failed(50), "app: reload failed: no", "the failure first");
    assert_eq!(with_tests("Reloaded".into(), true, None, 80), "Reloaded");
}
