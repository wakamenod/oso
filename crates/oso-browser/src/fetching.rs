//! Fetching and unpacking for the browser's updater and its extensions (ADR 0206, B7a and B5):
//! `/usr/bin/curl` with fixed arguments, the only way either reaches the network, and runs of
//! curl or `/usr/bin/tar` through `oso-platform::process`, bounded in time and size; and the
//! files they work in.
//!
//! Must not depend on: `update` or `extensions`, its callers, which give the addresses, the
//! bounds and the places.

mod fetch;
mod files;
mod run;

pub(crate) use fetch::{Curl, Fetch, fetch_configured};
pub(crate) use files::{Work, hex, open_lock, random_name, remove_tree, try_lock_briefly};
pub(crate) use run::{Ended, TAR, run, run_said, tar_arguments};
