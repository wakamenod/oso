//! The check of a file a page's chooser is given (ADR 0206, B4e), on a thread of its own,
//! `oso-page-file`, as it looks at the disk: a regular file, whose name, and the name it leads
//! to, may not hold secrets (ADR 0044), so that no secret is uploaded by a slip. One that takes
//! longer than [`CHECK_WAIT`], as on a disk that does not answer, is given up.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::Buffer;

use super::super::super::{App, UserEvent, Waker};
use super::super::Told;

/// How long a check may take before the chooser asks for a path again: its page has no keyboard
/// meanwhile.
pub(super) const CHECK_WAIT: Duration = Duration::from_secs(5);

/// What the check found of a typed path: the file, or why it is refused.
#[derive(Debug)]
pub struct Checked {
    /// The check's number, as `Questions::check` gave it.
    check: u32,
    file: Result<PathBuf, &'static str>,
}

/// Checks `typed`, as the check numbered `check`, on a thread of its own, which tells the UI
/// thread.
pub(super) fn check_off_thread(waker: &Waker, check: u32, typed: String) {
    let sender = waker.clone();
    let spawned = std::thread::Builder::new()
        .name("oso-page-file".into())
        .spawn(move || {
            let file = checked(Path::new(typed.trim()));
            sender.send(UserEvent::Browser(Told::FileChecked(Checked {
                check,
                file,
            })));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to check a page's file: {error}");
        let file = Err("The file could not be checked");
        waker.send(UserEvent::Browser(Told::FileChecked(Checked {
            check,
            file,
        })));
    }
}

/// `path`, if it is an absolute path to a regular file, neither it nor where it leads named as
/// one that may hold secrets.
fn checked(path: &Path) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() {
        return Err("A file to upload is named from the root");
    }
    if Buffer::name_may_hold_secrets(path) {
        return Err("A file whose name may hold secrets is not uploaded");
    }
    let real = std::fs::canonicalize(path).map_err(|_| "No such file")?;
    if Buffer::name_may_hold_secrets(&real) {
        return Err("A file whose name may hold secrets is not uploaded");
    }
    if !real.is_file() {
        return Err("Only a file is uploaded");
    }
    Ok(real)
}

impl App {
    /// The check of a typed path ended: the chooser asks whether to upload the file it found,
    /// or, the echo area saying why not, for a path again. One given up tells nothing.
    pub(in crate::app::browser) fn page_file_checked(&mut self, checked: Checked) {
        let Some(question) = self.browser.questions.state.checked(checked.check) else {
            return;
        };
        let found = match checked.file {
            Ok(file) => Some(file),
            Err(why) => {
                self.editor.echo(why);
                None
            }
        };
        let question = question.path_checked(found);
        self.browser.questions.state.wait_first(question);
        self.sync_questions();
    }

    /// Gives up the checks that take too long: their choosers ask for a path again.
    pub(in crate::app::browser) fn page_files_due(&mut self) {
        let mut late = false;
        while let Some(question) = self.browser.questions.state.late(Instant::now()) {
            self.editor.echo("The file could not be checked in time");
            (self.browser.questions.state).wait_first(question.path_checked(None));
            late = true;
        }
        if late {
            self.sync_questions();
        }
    }

    /// When [`App::page_files_due`] has something to do.
    pub(in crate::app::browser) fn page_files_deadline(&self) -> Option<Instant> {
        self.browser.questions.state.check_due()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::checked;

    #[test]
    fn only_a_plain_file_is_uploaded() {
        assert!(checked(Path::new("relative.txt")).is_err());
        assert_eq!(
            checked(Path::new("/nowhere/.env")),
            Err("A file whose name may hold secrets is not uploaded")
        );
        assert_eq!(checked(Path::new("/nowhere/a.txt")), Err("No such file"));
        assert_eq!(checked(Path::new("/")), Err("Only a file is uploaded"));
    }
}
