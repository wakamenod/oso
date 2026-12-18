//! Waiting for the system's opener, which a feature's thread started on a page (ADR 0127, step
//! 5a; ADR 0191) or on files (ADR 0249, ADR 0319): a short wait for its exit, then a thread of
//! its own that reaps it.
//!
//! Must not depend on: what was opened; the caller says it.
//!
//! - On Windows `explorer.exe` is reported to exit with 1 when it opened what it was given, so
//!   there an exit says only that it is opening, never that it failed (ADR 0319, Q8).

pub(super) mod address;

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_platform::process::Child;

/// How long the system's opener is waited for before it is reaped on a thread of its own.
const OPENER_WAIT: Duration = Duration::from_secs(2);

/// Whether the opener's exit status says whether it opened: not on Windows (ADR 0319, Q8).
const EXIT_STATUS_TELLS: bool = cfg!(not(windows));

/// How a started opener ended within the wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Waited {
    /// It exited saying it opened.
    Opened,
    /// It still runs, and is reaped on a thread of its own, or its exit says nothing.
    Opening,
    /// It exited saying it failed, with its status as the system writes it.
    Failed(String),
    /// It could not be waited for.
    Lost(String),
}

impl Waited {
    /// What the echo area says of it, for `shown`.
    pub(super) fn said(&self, shown: &str) -> String {
        match self {
            Self::Opened => format!("Opened {shown}"),
            Self::Opening => format!("Opening {shown}"),
            Self::Failed(status) => format!("The system's opener failed ({status}) for {shown}"),
            Self::Lost(error) => format!("Cannot open {shown}: {error}"),
        }
    }
}

/// What starting the opener on `shown`, the address as the echo area says it, came to: `child`
/// is waited for a little, then reaped on a thread of its own.
pub(super) fn opened(child: std::io::Result<Child>, shown: &str) -> String {
    let child = match child {
        Ok(child) => child,
        Err(e) => return format!("Cannot open {shown}: {e}"),
    };
    waited(vec![child])
        .pop()
        .unwrap_or(Waited::Opening)
        .said(shown)
}

/// What `children`, openers started together, came to within one wait, in their order: those
/// still running then are reaped on a thread of their own.
pub(super) fn waited(children: Vec<Child>) -> Vec<Waited> {
    let deadline = Instant::now() + OPENER_WAIT;
    let mut ends: Vec<Option<Waited>> = children.iter().map(|_| None).collect();
    let mut children: Vec<Option<Child>> = children.into_iter().map(Some).collect();
    while Instant::now() < deadline && ends.iter().any(Option::is_none) {
        for (child, end) in children.iter_mut().zip(&mut ends) {
            let Some(running) = child.as_mut().filter(|_| end.is_none()) else {
                continue;
            };
            match running.try_wait() {
                Ok(Some(status)) => {
                    *end = Some(on_exit(
                        status.success(),
                        status.to_string(),
                        EXIT_STATUS_TELLS,
                    ));
                    *child = None;
                }
                Ok(None) => {}
                Err(e) => {
                    *end = Some(Waited::Lost(e.to_string()));
                    *child = None;
                }
            }
        }
        if ends.iter().any(Option::is_none) {
            thread::sleep(Duration::from_millis(50));
        }
    }
    let running: Vec<Child> = children.into_iter().flatten().collect();
    if !running.is_empty() {
        // An opener that waits for its app is reaped on a thread of its own.
        let reaped = thread::Builder::new()
            .name("oso-opener-reap".into())
            .spawn(move || {
                for mut child in running {
                    let _ = child.wait();
                }
            });
        if let Err(e) = reaped {
            log::warn!("cannot wait for the system's opener: {e}");
        }
    }
    ends.into_iter()
        .map(|end| end.unwrap_or(Waited::Opening))
        .collect()
}

/// What an opener's exit says, `success` or not with `status`, where its status `tells`.
fn on_exit(success: bool, status: String, tells: bool) -> Waited {
    match (tells, success) {
        (false, _) => Waited::Opening,
        (true, true) => Waited::Opened,
        (true, false) => Waited::Failed(status),
    }
}

/// The root of `buffer`'s project, which an opener is found without on `PATH`; none for a buffer
/// in no project (ADR 0319, Q8).
pub(super) fn project_root(editor: &Editor, buffer: BufferId) -> Option<PathBuf> {
    let project = editor.buffer(buffer)?.project()?;
    Some(editor.project(project)?.root().to_path_buf())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use oso_core::buffer::{Baseline, Buffer};
    use oso_core::editor::Editor;
    use oso_core::project::{Found, RootIdentity};

    use super::{Waited, on_exit, project_root};

    #[test]
    fn an_exit_says_whether_it_opened_only_where_its_status_tells() {
        let failed = || "exit status: 1".to_owned();
        assert_eq!(on_exit(true, String::new(), true), Waited::Opened);
        assert_eq!(on_exit(false, failed(), true), Waited::Failed(failed()));
        // On Windows `explorer.exe` exits with 1 when it opened the file.
        assert_eq!(on_exit(false, failed(), false), Waited::Opening);
        assert_eq!(on_exit(true, String::new(), false), Waited::Opening);
        assert_eq!(
            Waited::Failed(failed()).said("clip.mkv"),
            "The system's opener failed (exit status: 1) for clip.mkv"
        );
        assert_eq!(Waited::Opening.said("a.pdf"), "Opening a.pdf");
    }

    #[test]
    fn an_opener_is_found_without_the_buffer_s_project_root_on_path() {
        let mut pdf = Buffer::visiting(PathBuf::from("/w/oso/a.pdf"));
        pdf.set_baseline(Baseline {
            location: PathBuf::from("/w/oso/a.pdf"),
            file: None,
        });
        let mut editor = Editor::with_buffer(pdf);
        let id = editor.tiled().0.buffer();
        assert_eq!(project_root(&editor, id), None);
        editor.request_project(id);
        let request = editor.take_project_requests().pop().unwrap();
        let found = Found {
            root: RootIdentity {
                path: PathBuf::from("/w/oso"),
                identity: None,
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.project_found(&request, Some(found));
        assert_eq!(project_root(&editor, id), Some(PathBuf::from("/w/oso")));
    }
}
