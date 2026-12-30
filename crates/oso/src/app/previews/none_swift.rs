//! Drawing SwiftUI previews where there is no Xcode: none (ADR 0360, step 6). `drawn_for` says so
//! before any of this is asked.
//!
//! Must not depend on: processes or the file system.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use super::compose::Handle;
use super::picture::{As, Ended, Folder, Key, On, Tells};
use crate::app::App;
use crate::git::TrustedRoot;

const NONE: &str = "oso draws SwiftUI previews on macOS only.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) dir: PathBuf,
    pub(super) scheme: String,
}

#[derive(Debug)]
pub(in crate::app) struct Offers {
    pub(super) sure: bool,
    first: Target,
}

impl Offers {
    pub(super) fn rows(&self) -> impl Iterator<Item = (String, &str)> {
        std::iter::empty()
    }

    pub(super) fn first(&self) -> &Target {
        &self.first
    }

    pub(super) fn named(&self, _: &str) -> Option<Target> {
        None
    }
}

/// # Errors
///
/// Always: nothing is drawn here.
pub(super) fn offers(_: &Path, _: &Path) -> Result<Offers, String> {
    Err(NONE.into())
}

#[expect(dead_code, reason = "nothing is drawn here")]
pub(super) struct Job {
    pub(super) trust: TrustedRoot,
    pub(super) target: Arc<Target>,
    pub(super) file: PathBuf,
    pub(super) text: String,
    pub(super) nth: usize,
    pub(super) key: Key,
    pub(super) scale: u8,
    pub(super) edited: Option<PathBuf>,
    pub(super) drawn_as: As,
}

#[derive(Default)]
pub(super) struct Place;

impl Place {
    pub(super) fn remove(&self) {}
}

/// # Errors
///
/// Always: nothing is drawn here.
pub(super) fn start(
    _: Job,
    _: Arc<Place>,
    _: impl Fn(Tells) + Send + 'static,
    _: impl FnOnce(Ended, Option<Arc<Folder>>) + Send + 'static,
) -> Result<Arc<Handle>, String> {
    Err(NONE.into())
}

pub(in crate::app) fn sweep_after_start() {}

/// oso makes no simulator here.
impl App {
    #[expect(clippy::unused_self, reason = "it is asked on every system")]
    pub(super) const fn simulator_used(&self, _: On) {}

    #[expect(clippy::unused_self, reason = "it is asked on every system")]
    pub(super) const fn simulator_ends(&self) -> Option<Instant> {
        None
    }

    #[expect(clippy::unused_self, reason = "it is asked on every system")]
    pub(super) const fn simulator_due(&self, _: Instant) {}

    /// `drawn_for` says why there is none.
    pub(super) fn look_for_models(&mut self) {
        if let Some(Err(why)) = (self.previews.list.as_ref()).map(|list| self.on_iphone(list)) {
            self.editor.echo(why);
        }
    }

    #[expect(clippy::unused_self, reason = "it is asked on every system")]
    pub(super) const fn use_model(&self, _: &str) {}
}
