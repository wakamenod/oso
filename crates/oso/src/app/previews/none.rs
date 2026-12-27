//! Drawing previews where there are no process groups to end one by: none (ADR 0360, step 5).
//!
//! Must not depend on: processes.

use std::path::PathBuf;
use std::sync::Arc;

use super::draws::Ends;
use super::names::Own;
use super::picture::{Ended, Folder, Key};
use crate::git::TrustedRoot;

#[expect(dead_code, reason = "nothing is drawn here")]
pub(super) struct Job {
    pub(super) trust: TrustedRoot,
    pub(super) file: PathBuf,
    pub(super) function: String,
    pub(super) previews: Vec<(Key, Own)>,
}

#[derive(Default)]
pub(super) struct Handle;

impl Ends for Handle {
    fn stop(&self) {}
    fn end(&self) {}
}

#[derive(Default)]
pub(super) struct Place;

/// # Errors
///
/// Always: nothing is drawn here.
pub(super) fn start(
    _: Job,
    _: Arc<Place>,
    _: impl FnOnce(Ended, Option<Arc<Folder>>) + Send + 'static,
) -> Result<Arc<Handle>, String> {
    Err("oso does not draw previews on this system.".into())
}

pub(super) fn end(_: Arc<Place>) {}

pub(super) fn leave(_: &Place) {}
