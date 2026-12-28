//! `session-yank-image` carried out (ADR 0142): the clipboard's image is read on the clipboard's
//! threads, kept in a file by `sessions::images`' keeper thread, and an `@` reference to the file
//! is pasted into the session through [`App::paste_into_session`], the one delivery path, so that
//! a session that cannot take a paste refuses it as it refuses a send; a native session's goes
//! into its composer (ADR 0165, part 2f), and on opencode it is the path alone, which the echo area says
//! (ADR 0341, step 6.9). It is shown only while the person is still in it. A session's images go when
//! it is archived or dropped, and old ones when the sessions are recalled at the start.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! Nothing here touches the disk, and an image dropped here goes to the freer's thread. The
//! image itself never reaches the agent channel or a log, and the echo area names only its file,
//! not the directory: the full path is pasted into a terminal the channel reads only where the
//! person allowed it (ADR 0120, Q16). Input from the dev socket reads only a clipboard in
//! memory, as a yank does (ADR 0074): the dispatcher notes where each run came from.

use oso_core::buffer::BufferId;
use oso_platform::clipboard::{Image, ImageContents, MAX_IMAGE};

use crate::app::sessions::{Outgoing, Shown};
use crate::app::{App, UserEvent, clipboard};
use crate::sessions::driver::Driver;
use crate::sessions::identity::SessionId;
use crate::sessions::images::{self, Kept};
use crate::sessions::worker::SessionKey;

/// What the echo area says of an image `name` on opencode, put into another `session`'s composer or the one
/// shown: the picture itself was not sent, and nothing may seem to say so.
fn only_its_path(name: &str, session: Option<&String>, hint: &str) -> String {
    let whose = session.map_or_else(|| "your".to_owned(), |session| format!("{session}'s"));
    format!(
        "Only the path of {name} is in {whose} message, not the picture: opencode can open it if it needs to. {hint}"
    )
}

impl App {
    /// Whether an image is read for session `key`, whose mention goes into its composer.
    pub(in crate::app) fn reads_image_for(&self, key: SessionKey) -> bool {
        self.watch.sending.reading_image_for == Some(key)
    }

    /// `session-yank-image` in `buffer`, a session's terminal, or a native one's transcript or
    /// composer: starts reading the clipboard's image for its session, unless the session could
    /// not take the paste now, or an image is being read already. `from_socket` says whether the
    /// command came through the dev socket, as the dispatcher noted when it ran.
    pub(in crate::app) fn yank_image(&mut self, buffer: BufferId, from_socket: bool) {
        // A transcript set aside while its session runs in the TUI, or its composer, takes nothing
        // (ADR 0165, part 4d).
        if !self.refuse_aside_key(buffer)
            && let Err(why) = self.start_image_read(buffer, from_socket)
        {
            self.editor.message(why);
        }
        self.request_redraw();
    }

    fn start_image_read(&mut self, buffer: BufferId, from_socket: bool) -> Result<(), String> {
        let key = (self.hosting.table().by_buffer(buffer))
            .map(|session| session.key)
            .or_else(|| self.composer_session(buffer))
            .ok_or_else(|| "This buffer holds no session".to_owned())?;
        if self.watch.sending.reading_image_for.is_some() {
            return Err("Still reading the clipboard's image".to_owned());
        }
        // Checked first, so that no file is kept for a paste that would be refused; a native
        // session's composer takes it (ADR 0165, step 2f).
        match self.hosting.natives.has(key) {
            true => self.composer_takes(key)?,
            false => self.paste_target(key).map(|_| ())?,
        }
        let clipboard = self
            .clipboard
            .as_ref()
            .ok_or_else(|| "There is no clipboard: see the log".to_owned())?;
        if !clipboard::may_read(from_socket, clipboard::is_memory(clipboard)) {
            return Err("Input from the dev socket reads no system clipboard".to_owned());
        }
        clipboard.read_image();
        self.watch.sending.reading_image_for = Some(key);
        Ok(())
    }

    /// Pastes what names `kept`, an image, into session `key`. The read and the save took a
    /// while: the session is shown only while the person is still in it, so that no key meant
    /// for another buffer lands in it. Whether it was shown.
    fn paste_kept_image(&mut self, key: SessionKey, kept: &Kept) -> Result<Shown, String> {
        let reference = kept.put_into(self.image_driver(key))?;
        let selected = self.editor.window().buffer();
        let session = self
            .hosting
            .table()
            .get(key)
            .and_then(|session| session.buffer);
        let shown = match session == Some(selected) || self.composer_session(selected) == Some(key)
        {
            true => Shown::Session,
            false => Shown::Nothing,
        };
        self.paste_into_session(key, Outgoing::Reference(&reference), shown)?;
        Ok(shown)
    }

    /// What session `key` runs on.
    fn image_driver(&self, key: SessionKey) -> Driver {
        (self.hosting.table().get(key)).map_or(Driver::Claude, |session| session.driver)
    }

    /// The clipboard's threads answered the image read.
    pub(in crate::app) fn clipboard_image(&mut self, contents: ImageContents) {
        // No read of this instance's is out: an answer nobody waits for is dropped.
        let Some(key) = self.watch.sending.reading_image_for else {
            self.freer.free(contents);
            return;
        };
        let said = match contents {
            ImageContents::Image(image) => match self.keep_image(key, image) {
                Ok(()) => return,
                Err(why) => why,
            },
            ImageContents::Nothing => "No image on the clipboard".to_owned(),
            ImageContents::Concealed => {
                "The app that copied the image marked it secret; nothing is attached".to_owned()
            }
            ImageContents::TooLarge => format!(
                "The image on the clipboard is over {} MiB; nothing is attached",
                MAX_IMAGE >> 20
            ),
            ImageContents::NoAnswer => "The clipboard is busy or not answering".to_owned(),
            ImageContents::Unsupported => {
                "Images on the clipboard are not supported on this system yet".to_owned()
            }
        };
        self.watch.sending.reading_image_for = None;
        self.editor.message(said);
        self.request_redraw();
    }

    /// Hands `image` to the keeper for session `key`, which reports [`UserEvent::ImageKept`].
    /// An image that cannot be kept goes to the freer.
    fn keep_image(&mut self, key: SessionKey, image: Image) -> Result<(), String> {
        let id = self
            .hosting
            .table()
            .get(key)
            .map(|session| session.id.clone());
        let (Some(id), Some(root)) = (id, images::root()) else {
            self.freer.free(image);
            return Err("There is no session or cache directory to keep the image for".to_owned());
        };
        let waker = self.waker.clone();
        let done = Box::new(move |kept| {
            waker.send(UserEvent::ImageKept(key, Box::new(kept)));
        });
        let refused = self.watch.sending.keeper.save(root, id, image, done);
        refused.map_err(|image| {
            self.freer.free(image);
            "Cannot keep the image: see the log".to_owned()
        })
    }

    /// The image for session `key` was kept, or could not be: its reference is pasted into the
    /// session, which may have stopped taking pastes meanwhile. A file no paste refers to is
    /// removed.
    pub(in crate::app) fn image_kept(&mut self, key: SessionKey, kept: Result<Kept, String>) {
        self.watch.sending.reading_image_for = None;
        let said = match kept {
            Err(why) => why,
            Ok(kept) => match self.paste_kept_image(key, &kept) {
                Ok(shown) => {
                    let name = kept
                        .path
                        .file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                    let png = if kept.converted { ", as PNG" } else { "" };
                    let hint = self.send_hint(key);
                    let session = (self.hosting.table().get(key))
                        .map_or_else(String::new, |session| session.name.clone());
                    match shown {
                        _ if self.image_driver(key) == Driver::Opencode => only_its_path(
                            &name,
                            (shown == Shown::Nothing).then_some(&session),
                            &hint,
                        ),
                        Shown::Session => format!("Image saved as {name}{png}: {hint}"),
                        Shown::Nothing => {
                            format!("Image saved as {name}{png}, put into {session}: {hint}")
                        }
                    }
                }
                Err(why) => {
                    self.watch.sending.keeper.drop_file(kept.path);
                    why
                }
            },
        };
        self.editor.message(said);
        self.request_redraw();
    }

    /// Keeps `files`, the pictures session `key`'s messages brought, each `(name, bytes)`, in
    /// its directory (ADR 0231, step 8). With no session or cache directory to keep them in,
    /// their bytes go to the freer.
    pub(in crate::app) fn keep_transcript_pictures(
        &mut self,
        key: SessionKey,
        files: Vec<(String, std::sync::Arc<[u8]>)>,
    ) {
        let id = (self.hosting.table().get(key)).map(|session| session.id.clone());
        let Some((id, root)) = id.zip(images::root()) else {
            return self.freer.free(files);
        };
        // Their sizes are read once they are there (ADR 0231, step 8).
        let waker = self.waker.clone();
        let names: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();
        let done = Box::new(move |kept: Vec<String>| {
            let lost = names.into_iter().filter(|name| !kept.contains(name));
            let lost = lost.collect();
            waker.send(UserEvent::PicturesKept(key, kept, lost));
        });
        (self.watch.sending.keeper).keep_pictures((root, id), files, done);
    }

    /// Session `id`'s images go, as it was archived or dropped (ADR 0142), and its report with them (ADR 0352).
    pub(in crate::app) fn drop_session_images(&mut self, id: SessionId) {
        self.hosting.drop_report(&id);
        if let Some(root) = images::root() {
            self.watch.sending.keeper.drop_session(root, id);
        }
    }

    /// Images older than a week go, as oso starts.
    pub(in crate::app) fn sweep_images(&mut self) {
        if let Some(root) = images::root() {
            self.watch.sending.keeper.sweep(root);
        }
    }
}
