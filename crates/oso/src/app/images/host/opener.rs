//! The opener's thread, oso-view-open (ADR 0231, step 4a): it finds the view helper beside oso's
//! executable at the first request and starts the viewer, then opens each request's file as oso
//! opens any file, off the UI thread, and hands it to the viewer. A PDF's request goes to a
//! viewer of its own, whose helper starts with `pdf` in its fonts sandbox (step 5), on macOS
//! only. It is asked of only where oso has a sandbox for the helper (ADR 0251).
//!
//! Must not depend on: the views, the cache or the editor; it takes requests and wakes the UI
//! thread.

#[cfg(target_os = "macos")]
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use oso_view::client::Viewer;
use oso_view::client::{Ask, Bounds, Job};

use super::super::super::{UserEvent, Waker};
use super::{Images, NotAsked};

/// The view helper's executable, beside oso's, without the system's suffix.
const HELPER: &str = "oso-view-helper";

/// What a request reads.
pub(super) enum What {
    Path(PathBuf),
    /// One open already, as a device's still, whose name is gone (ADR 0357).
    #[cfg(target_os = "macos")]
    File(File),
}

/// A request for the opener's thread: open `what` and ask the viewer `ask` of it, the PDF
/// viewer's if `pdf`.
pub(super) struct Open {
    pub(super) slot: u64,
    pub(super) what: What,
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
pub(super) fn launch(pdf: bool) -> (Vec<std::ffi::OsString>, Bounds) {
    let args = if pdf { vec!["pdf".into()] } else { Vec::new() };
    (args, Bounds::default())
}

/// The helper beside oso's executable, where links lead.
fn helper() -> Option<oso_platform::process::Executable> {
    let oso = std::env::current_exe().ok()?.canonicalize().ok()?;
    let path = helper_beside(&oso)?;
    std::fs::metadata(&path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    oso_platform::process::Executable::absolute(path).ok()
}

/// Where the helper is beside `oso`, a canonical path: [`HELPER`] with the system's suffix,
/// `.exe` on Windows. Windows' canonical paths are verbatim, `\\?\C:\…`, which starting a
/// process does not reliably take, so a drive's loses the prefix. A share's, `\\?\UNC\…`, is
/// refused, so oso starts no helper from a share rather than guess its plain spelling.
fn helper_beside(oso: &Path) -> Option<PathBuf> {
    let name = format!("{HELPER}{}", std::env::consts::EXE_SUFFIX);
    let beside = oso.with_file_name(name);
    let Some(text) = beside.to_str() else {
        return Some(beside);
    };
    if text.starts_with(r"\\?\UNC\") {
        return None;
    }
    Some(match text.strip_prefix(r"\\?\") {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
        Some(_) => return None,
        None => beside,
    })
}

/// The opener's thread: finds and starts the helper of each role at its first request, then
/// opens each request's file as oso opens any file, read-only, and hands it to the viewer.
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
        let opened = match open.what {
            What::Path(path) => oso_platform::file_meta::open_for_reading(&path)
                .map(|opened| opened.map(|(file, _)| file)),
            #[cfg(target_os = "macos")]
            What::File(file) => Ok(Some(file)),
        };
        match opened {
            Ok(Some(file)) => viewer.ask(Job {
                slot: open.slot,
                file,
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::helper_beside;

    #[test]
    fn the_helper_is_beside_oso_with_the_systems_suffix() {
        let suffix = std::env::consts::EXE_SUFFIX;
        assert_eq!(
            helper_beside(Path::new("/opt/oso/bin/oso")),
            Some(format!("/opt/oso/bin/oso-view-helper{suffix}").into())
        );
    }

    /// A verbatim drive path loses its prefix; a share's, or any other verbatim one, gives none.
    /// Only Windows reads `\` as a separator.
    #[cfg(windows)]
    #[test]
    fn a_verbatim_drive_path_loses_its_prefix_and_a_share_is_refused() {
        let suffix = std::env::consts::EXE_SUFFIX;
        assert_eq!(
            helper_beside(Path::new(r"\\?\C:\oso\oso.exe")),
            Some(format!(r"C:\oso\oso-view-helper{suffix}").into())
        );
        assert_eq!(
            helper_beside(Path::new(r"\\?\UNC\host\share\oso.exe")),
            None
        );
        assert_eq!(helper_beside(Path::new(r"\\?\GLOBALROOT\x\oso.exe")), None);
    }
}
