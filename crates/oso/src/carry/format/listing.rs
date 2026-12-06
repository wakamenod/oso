//! A directory listing as a restart carries it (ADR 0134): its directory, its `ls` switches,
//! whether it shows details, and the line its cursor was on, which the new instance lists again.
//! A state from before listings kept switches says only whether it was ordered by date.
//!
//! Must not depend on: `app`; this only reads the state.

use std::path::PathBuf;

use serde_json::{Map, Value};

use super::optional_path;
use crate::dired::switches::{self, Order};

/// A directory listing to list again: its directory, whether it shows details, the switches it
/// was ordered by, and the line its cursor was on (ADR 0134).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListingEntry {
    pub directory: PathBuf,
    pub details: bool,
    /// As carried, which the new instance takes only if it honours them; the default's, or
    /// with `-t` for one that was by date, from a state that carried none.
    pub switches: String,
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
    let switches = match listing.get("switches") {
        Some(Value::String(switches)) if !switches.trim().is_empty() => {
            switches.chars().take(switches::MAX_CHARS + 1).collect()
        }
        _ if flag("by_date")? => switches::toggled(switches::DEFAULT, Order::default()),
        _ => switches::DEFAULT.to_owned(),
    };
    Ok(ListingEntry {
        directory,
        details: flag("details")?,
        switches,
        line,
    })
}
