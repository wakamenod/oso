//! A directory listing as a restart carries it (ADR 0134): its directory, its order, whether it
//! shows details, and the line its cursor was on, which the new instance lists again.
//!
//! Must not depend on: `app`; this only reads the state.

use std::path::PathBuf;

use serde_json::{Map, Value};

use super::optional_path;

/// A directory listing to list again: its directory, whether it shows details, whether it is
/// ordered by date, and the line its cursor was on (ADR 0134).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingEntry {
    pub directory: PathBuf,
    pub details: bool,
    pub by_date: bool,
    pub line: usize,
}

/// The listing `listing`, a buffer's, holds.
pub(super) fn parse(listing: &Map<String, Value>) -> Result<ListingEntry, String> {
    let directory = optional_path(listing, "directory")?.ok_or("a listing has no directory")?;
    let flag = |name: &str| match listing.get(name) {
        Some(Value::Bool(on)) => Ok(*on),
        _ => Err(format!("a listing's {name} is not true or false")),
    };
    let line = listing
        .get("line")
        .and_then(Value::as_u64)
        .and_then(|line| usize::try_from(line).ok())
        .ok_or("a listing's line is not a number")?;
    Ok(ListingEntry {
        directory,
        details: flag("details")?,
        by_date: flag("by_date")?,
        line,
    })
}
