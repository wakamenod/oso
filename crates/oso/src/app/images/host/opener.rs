//! The opener's thread, oso-view-open (ADR 0231, step 4a): it finds the view helper beside oso's
//! executable at the first request and starts the viewer, then opens each request's file as oso
//! opens any file, off the UI thread, and hands it to the viewer. A PDF's request goes to a
//! viewer of its own, whose helper starts with `pdf` in its fonts sandbox (step 5).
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

/// A request for the opener's thread: open `path` and ask the viewer `ask` of it, the PDF
/// viewer's if `pdf`.
#[cfg(target_os = "macos")]
pub(super) struct Open {
    pub(super) slot: u64,
    pub(super) path: PathBuf,
    pub(super) ask: Ask,
    pub(super) pdf: bool,
}

/// The viewers as the opener's thread started them, the pictures' and the PDFs', shared with
/// the UI thread, which takes their answers.
pub(super) type SharedViewer = Arc<Mutex<[Option<Arc<Viewer>>; 2]>>;

pub(super) fn lock(viewer: &SharedViewer) -> MutexGuard<'_, [Option<Arc<Viewer>>; 2]> {
    viewer.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The arguments and bounds the helper starts with: none for pictures, `pdf` for PDFs, and the
/// default bounds (ADR 0231, steps 4 and 5). A test holds them there.
#[cfg(target_os = "macos")]
pub(super) fn launch(pdf: bool) -> (Vec<std::ffi::OsString>, Bounds) {
    let args = if pdf { vec!["pdf".into()] } else { Vec::new() };
    (args, Bounds::default())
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

/// The opener's thread: finds and starts the helper of each role at its first request, then
/// opens each request's file as oso opens any file, read-only, and hands it to the viewer.
#[cfg(target_os = "macos")]
fn open_files(queue: &mpsc::Receiver<Open>, shared: &SharedViewer, waker: &Waker) {
    let mut viewers: [Option<Arc<Viewer>>; 2] = [None, None];
    let mut no_helper = [false; 2];
    while let Ok(open) = queue.recv() {
        let role = usize::from(open.pdf);
        if viewers[role].is_none() && !no_helper[role] {
            viewers[role] = start_viewer(waker, open.pdf).map(Arc::new);
            no_helper[role] = viewers[role].is_none();
            lock(shared)[role].clone_from(&viewers[role]);
        }
        let Some(viewer) = &viewers[role] else {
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

/// The viewer of the helper beside oso, in the PDF role if `pdf`, which wakes the UI thread
/// with each answer; none if there is no helper there or its thread could not start.
#[cfg(target_os = "macos")]
fn start_viewer(waker: &Waker, pdf: bool) -> Option<Viewer> {
    let program = helper()?;
    let waker = waker.clone();
    let wake = Box::new(move || {
        // It fails only once the event loop is gone.
        let _ = waker.send(UserEvent::Viewed);
    });
    let (args, bounds) = launch(pdf);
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
