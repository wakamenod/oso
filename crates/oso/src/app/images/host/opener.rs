//! The opener's thread, oso-view-open (ADR 0231, step 4a): it finds the view helper beside oso's
//! executable at the first request and starts the viewer, then opens each request's file as oso
//! opens any file, off the UI thread, and hands it to the viewer.
//!
//! Must not depend on: the views, the cache or the editor; it takes requests and wakes the UI
//! thread.

#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use oso_view::client::Viewer;
#[cfg(target_os = "macos")]
use oso_view::client::{Ask, Bounds, Job};

#[cfg(target_os = "macos")]
use super::super::super::{UserEvent, Waker};
#[cfg(target_os = "macos")]
use super::{Images, NotAsked};

/// The view helper's executable, beside oso's.
#[cfg(target_os = "macos")]
const HELPER: &str = "oso-view-helper";

/// A request for the opener's thread: open `path` and ask the viewer `ask` of it.
#[cfg(target_os = "macos")]
pub(super) struct Open {
    pub(super) slot: u64,
    pub(super) path: PathBuf,
    pub(super) ask: Ask,
}

/// The viewer as the opener's thread started it, shared with the UI thread, which takes its
/// answers.
pub(super) type SharedViewer = Arc<Mutex<Option<Arc<Viewer>>>>;

pub(super) fn lock(viewer: &SharedViewer) -> MutexGuard<'_, Option<Arc<Viewer>>> {
    viewer.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The arguments and bounds the helper starts with: none, and the default bounds (ADR 0231,
/// step 4). A test holds them there.
#[cfg(target_os = "macos")]
pub(super) fn launch() -> (Vec<std::ffi::OsString>, Bounds) {
    (Vec::new(), Bounds::default())
}

/// The helper beside oso's executable, where links lead.
#[cfg(target_os = "macos")]
fn helper() -> Option<oso_platform::process::Executable> {
    let oso = std::env::current_exe().ok()?.canonicalize().ok()?;
    let path = oso.with_file_name(HELPER);
    std::fs::metadata(&path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    oso_platform::process::Executable::absolute(path).ok()
}

/// The opener's thread: finds and starts the helper at the first request, then opens each
/// request's file as oso opens any file, and hands it to the viewer.
#[cfg(target_os = "macos")]
fn open_files(queue: &mpsc::Receiver<Open>, shared: &SharedViewer, waker: &Waker) {
    let mut viewer: Option<Arc<Viewer>> = None;
    let mut no_helper = false;
    while let Ok(open) = queue.recv() {
        if viewer.is_none() && !no_helper {
            viewer = start_viewer(waker).map(Arc::new);
            no_helper = viewer.is_none();
            *lock(shared) = viewer.clone();
        }
        let Some(viewer) = &viewer else {
            let _ = waker.send(UserEvent::NotViewed(open.slot, NotAsked::NoHelper));
            continue;
        };
        match oso_platform::file_meta::open_for_reading(&open.path) {
            Ok(Some((file, _))) => viewer.ask(Job {
                slot: open.slot,
                file: file.into(),
                ask: open.ask,
            }),
            Ok(None) | Err(_) => {
                let _ = waker.send(UserEvent::NotViewed(open.slot, NotAsked::Unreadable));
            }
        }
    }
}

/// The viewer of the helper beside oso, which wakes the UI thread with each answer; none if
/// there is no helper there or its thread could not start.
#[cfg(target_os = "macos")]
fn start_viewer(waker: &Waker) -> Option<Viewer> {
    let program = helper()?;
    let waker = waker.clone();
    let wake = Box::new(move || {
        // It fails only once the event loop is gone.
        let _ = waker.send(UserEvent::Viewed);
    });
    let (args, bounds) = launch();
    Viewer::start(program, args, bounds, wake)
        .inspect_err(|error| log::warn!("the viewer's thread did not start: {error}"))
        .ok()
}

#[cfg(target_os = "macos")]
impl Images {
    /// Sends `open` to the opener, starting its thread the first time. False if it cannot.
    pub(super) fn send(&mut self, open: Open, waker: &Waker) -> bool {
        if self.opener.is_none() {
            let (opener, queue) = mpsc::channel::<Open>();
            let viewer = Arc::clone(&self.viewer);
            let waker = waker.clone();
            let spawned = std::thread::Builder::new()
                .name("oso-view-open".into())
                .spawn(move || open_files(&queue, &viewer, &waker));
            if spawned.is_err() {
                return false;
            }
            self.opener = Some(opener);
        }
        self.opener
            .as_ref()
            .is_some_and(|opener| opener.send(open).is_ok())
    }
}
