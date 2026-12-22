//! Which end a session's host is told is told already.
//!
//! Must not depend on: a host or the app; the ends alone.

use super::Told;
use crate::carry::host_blob::ToldEnd;
use crate::sessions::driver::claude::wire::TurnResult;

fn result(uuid: Option<&str>) -> TurnResult {
    TurnResult {
        uuid: uuid.map(str::to_owned),
        ..TurnResult::default()
    }
}

fn named(end: Option<&ToldEnd>) -> Option<&str> {
    end.map(|end| end.result.as_str())
}

/// An end is named once no wake of it waits, and until then the one before it stays named.
#[test]
fn an_end_is_named_once_its_wake_waits_no_more() {
    let mut told = Told::default();
    told.ended(&result(Some("r1")));
    assert_eq!(named(told.end(false)), None, "its wake may wait");
    told.settled();
    assert_eq!(named(told.end(false)), Some("r1"));
    told.ended(&result(Some("r2")));
    assert_eq!(named(told.end(false)), Some("r1"));
    told.settled();
    assert_eq!(named(told.end(false)), Some("r2"));
}

/// A result with no id names nothing, and leaves the one before it.
#[test]
fn a_result_with_no_id_names_nothing() {
    let mut told = Told::default();
    told.ended(&result(None));
    told.settled();
    assert_eq!(named(told.end(false)), None);
    told.ended(&result(Some("r1")));
    told.settled();
    told.ended(&result(None));
    told.settled();
    assert_eq!(named(told.end(false)), Some("r1"));
}

/// While a restart goes, the end its state has the wake of is named, and none after the export;
/// a restart that stays takes that back.
#[test]
fn a_restart_names_what_its_state_was_exported_with() {
    let mut told = Told::default();
    told.ended(&result(Some("r1")));
    told.exported();
    assert_eq!(named(told.end(true)), Some("r1"));
    told.ended(&result(Some("r2")));
    assert_eq!(
        named(told.end(true)),
        Some("r1"),
        "the state lacks its wake"
    );
    assert_eq!(named(told.end(false)), None, "the restart stays");
}

/// One taken over with its wake waiting here is not named until the wake goes, so that a crash
/// before it tells the end again.
#[test]
fn an_end_taken_over_is_named_unless_its_wake_waits_here() {
    let mut told = Told::default();
    told.ended(&result(Some("r1")));
    let end = told.owed.take();
    assert_eq!(
        named(Told::taken_over(end.clone(), false).end(false)),
        Some("r1")
    );
    let mut waits = Told::taken_over(end, true);
    assert_eq!(named(waits.end(false)), None);
    waits.settled();
    assert_eq!(named(waits.end(false)), Some("r1"));
}
