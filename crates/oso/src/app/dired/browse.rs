//! `W` in a listing (ADR 0206, "A listed file in a page: `W`"; ADR 0134): the row at point
//! checked, the file looked at on `oso-file-page`, and its page opened in oso's browser, in the
//! window a new page goes to.
//!
//! Must not depend on: key presses, CEF or how a frame is drawn. The disk is read on the
//! `oso-file-page` thread, never here; the browser makes the page and keeps its rules.
//!
//! - **From the row table,** at once: the header says `No file on this line`; `.`, `..` and a
//!   directory say `W opens a file; RET lists a directory`; a listing, or a row's name, that may
//!   hold secrets says `W opens no file that may hold secrets`.
//! - **On `oso-file-page`,** one look at a time: the directory must still be the one listed;
//!   the row is followed through its links by the loader's walk to its real place, which must
//!   be a regular file with an HTML name, and no name on the way may hold secrets; its address
//!   must decode back to that place. A file is not regular if it is a FIFO or a device, which
//!   are never opened.
//! - **The page** opens only while the selected window still shows the listing.
//! - A build without the browser says `W needs the browser`.

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(crate) use look::Checked;

#[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
impl super::super::App {
    /// `W`: in a build without the browser, says so.
    pub(super) fn browse_listed_row(&mut self, _: oso_core::buffer::BufferId, _: usize) {
        self.editor.message("W needs the browser");
    }
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
mod look {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::thread;

    use oso_core::buffer::{Buffer, BufferId};

    use super::super::super::{App, UserEvent};
    use crate::dired::browse::{file_address, opens_as_page, path_of};

    /// What `oso-file-page` found of a row: its file page's address, or why none opens.
    #[derive(Debug)]
    pub(crate) struct Checked {
        buffer: BufferId,
        found: Result<String, String>,
    }
    use crate::loader::{Resolved, resolve};

    /// What a row that may hold secrets says.
    const SECRET: &str = "W opens no file that may hold secrets";

    impl App {
        /// `W`: checks the row at `line` of `buffer` and starts the look at its file.
        pub(in crate::app::dired) fn browse_listed_row(&mut self, buffer: BufferId, line: usize) {
            let Some(listing) = self.dired.by_buffer.get(&buffer) else {
                return;
            };
            if listing.rows_of != listing.directory {
                return self.editor.message("Still listing the directory");
            }
            let Some(row) = listing.row_at(line) else {
                return self.editor.message("No file on this line");
            };
            if row.name == "." || row.name == ".." || row.enters {
                return self.editor.message("W opens a file; RET lists a directory");
            }
            let secret_listing = self.editor.buffer(buffer).is_some_and(Buffer::is_secret);
            let path = listing.directory.join(&row.name);
            if secret_listing || Buffer::name_may_hold_secrets(&path) {
                return self.editor.message(SECRET);
            }
            if self.dired.browsing {
                return self.editor.message("W still looks at a file");
            }
            let (directory, identity, name) = (
                listing.directory.clone(),
                listing.identity,
                row.name.clone(),
            );
            let waker = self.waker.clone();
            let spawned = thread::Builder::new()
                .name("oso-file-page".into())
                .spawn(move || {
                    let found = checked(&directory, identity, &name);
                    waker.send(UserEvent::FilePageChecked(Checked { buffer, found }));
                });
            match spawned {
                Ok(_) => self.dired.browsing = true,
                Err(error) => self.editor.message(format!(
                    "Cannot look at the file: cannot start a thread: {error}"
                )),
            }
        }

        /// `oso-file-page` ended: the page opens if the listing is still the selected
        /// window's.
        pub(in crate::app) fn file_page_checked(&mut self, checked: Checked) {
            self.dired.browsing = false;
            let address = match checked.found {
                Ok(address) => address,
                Err(why) => return self.editor.message(why),
            };
            if self.editor.window().buffer() != checked.buffer {
                return self
                    .editor
                    .message("The listing is no longer selected: W opened nothing");
            }
            self.open_file_page(address);
        }
    }

    /// The address of the file page `name` of `directory` opens, the directory as listed with
    /// `identity`; or why it opens none.
    pub(super) fn checked(
        directory: &Path,
        identity: Option<(u64, u64)>,
        name: &OsString,
    ) -> Result<String, String> {
        let opened = oso_platform::file_meta::Directory::open(directory)
            .and_then(|opened| opened.identity())
            .map_err(|error| format!("Cannot read the directory: {error}"))?;
        if identity.is_some() && opened != identity {
            return Err("The directory changed since it was listed: g lists it again".into());
        }
        let path = directory.join(name);
        let paths = match resolve(&path) {
            Resolved::Paths(paths) => paths,
            Resolved::Unknown(_) => return Err("W cannot tell where the file leads".into()),
        };
        if paths.iter().any(|on| Buffer::name_may_hold_secrets(on)) {
            return Err(SECRET.into());
        }
        let real: PathBuf = paths.last().cloned().unwrap_or(path);
        let regular = std::fs::symlink_metadata(&real).is_ok_and(|meta| meta.is_file());
        if !regular {
            return Err("W opens a regular file only".into());
        }
        if !real.file_name().is_some_and(opens_as_page) {
            return Err("W opens an HTML file".into());
        }
        let address = file_address(&real).ok_or("The file's path is too long for a page")?;
        if path_of(&address).as_deref() != Some(real.as_path()) {
            return Err("The file's path cannot be written as an address".into());
        }
        Ok(address)
    }

    #[cfg(test)]
    mod tests;
}
