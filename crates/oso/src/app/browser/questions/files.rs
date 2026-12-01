//! The check of a file a page's chooser is given (ADR 0206, B4e), on a thread of its own,
//! `oso-page-file`, as it looks at the disk: a regular file, whose name, and the name it leads
//! to, may not hold secrets (ADR 0044), so that no secret is uploaded by a slip.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use std::path::{Path, PathBuf};

use oso_core::buffer::Buffer;

use super::super::super::{App, UserEvent, Waker};
use super::super::Told;

/// What the check found of a typed path: the file, or why it is refused.
#[derive(Debug)]
pub struct Checked {
    id: u32,
    file: Result<PathBuf, &'static str>,
}

/// Checks `typed` on a thread of its own, which tells the UI thread.
pub(super) fn check_off_thread(waker: &Waker, id: u32, typed: String) {
    let sender = waker.clone();
    let spawned = std::thread::Builder::new()
        .name("oso-page-file".into())
        .spawn(move || {
            let file = check(Path::new(typed.trim()));
            sender.send(UserEvent::Browser(Told::FileChecked(Checked { id, file })));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to check a page's file: {error}");
        let file = Err("The file could not be checked");
        waker.send(UserEvent::Browser(Told::FileChecked(Checked { id, file })));
    }
}

/// `path`, if it is an absolute path to a regular file, neither it nor where it leads named as
/// one that may hold secrets.
fn check(path: &Path) -> Result<PathBuf, &'static str> {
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
    /// or, the echo area saying why not, for a path again.
    pub(in crate::app::browser) fn page_file_checked(&mut self, checked: Checked) {
        let Some(question) = self.browser.questions.state.checked(checked.id) else {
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
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::check;

    #[test]
    fn only_a_plain_file_is_uploaded() {
        assert!(check(Path::new("relative.txt")).is_err());
        assert_eq!(
            check(Path::new("/nowhere/.env")),
            Err("A file whose name may hold secrets is not uploaded")
        );
        assert_eq!(check(Path::new("/nowhere/a.txt")), Err("No such file"));
        assert_eq!(check(Path::new("/")), Err("Only a file is uploaded"));
    }
}
