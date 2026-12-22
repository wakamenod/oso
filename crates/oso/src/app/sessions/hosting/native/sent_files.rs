//! The files a native session's `SendUserFile` calls send the person (ADR 0318): once a call's
//! result is in its rows, and is not an error, its files go to `sessions::sent_files`' reader,
//! read if the result came live, else only their kept copies looked for. What it found lands on
//! the call; its pictures' bytes go to the images' keeper, and the kept copies an earlier turn
//! found have their sizes read. `RET` on a card opens its path as `visit` opens a reply's.
//!
//! Must not depend on: the disk or a decoder; the reader's thread looks, the keeper writes and
//! the view helper reads the pictures.

use crate::app::{App, UserEvent};
use crate::sessions::driver::claude::wire::images::{Images, Source, take_bytes};
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::claude::wire::{Event, User};
use crate::sessions::images;
use crate::sessions::native::rows::ToolState;
use crate::sessions::sent_files::Job;
use crate::sessions::worker::SessionKey;

use super::drawing::draw;

/// The tool whose calls send files.
const SENDS: &str = "SendUserFile";

/// The ids of the results that are not errors among `users`' tool results.
fn results<'a>(users: impl Iterator<Item = &'a User>) -> Vec<String> {
    (users.flat_map(|user| &user.results))
        .filter(|result| !result.error)
        .map(|result| result.tool_use_id.clone())
        .collect()
}

/// The ids of the results that are not errors among those `events` bring.
pub(super) fn of_events(events: &[Event]) -> Vec<String> {
    results(events.iter().filter_map(|event| match event {
        Event::User(user) => Some(user),
        _ => None,
    }))
}

/// The ids of the results that are not errors among those the earlier turns `said` bring.
pub(super) fn of_past(said: &[Said]) -> Vec<String> {
    results(said.iter().filter_map(|said| match said {
        Said::User(user) => Some(user),
        _ => None,
    }))
}

impl App {
    /// Reads the files of session `key`'s `SendUserFile` calls whose results are `ids`, now in
    /// its rows: the files themselves if the results came `live`, else their kept copies.
    pub(super) fn read_sent_files(&mut self, key: SessionKey, ids: Vec<String>, live: bool) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let jobs: Vec<Job> = (ids.into_iter())
            .filter_map(|id| {
                let call = native.rows.call(&id)?;
                let sent = call.input.sent.as_deref()?;
                (call.name == SENDS && call.state == ToolState::Done).then(|| Job {
                    sent: sent.clone(),
                    id,
                    directory: native.rows.directory().to_path_buf(),
                    kept: None,
                    live,
                })
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        let id = (self.hosting.table().get(key)).map(|session| session.id.clone());
        let kept = id
            .zip(images::root())
            .and_then(|(id, root)| images::session_directory(&root, &id));
        for job in jobs {
            let waker = self.waker.clone();
            let done = Box::new(move |id, files| {
                waker.send(UserEvent::SentFiles(key, id, Box::new(files)));
            });
            let job = Job {
                kept: kept.clone(),
                ..job
            };
            self.hosting.natives.sent_files.read(job, done);
        }
    }

    /// The reader found `files`, those session `key`'s call `id` sent: the call shows them, the
    /// pictures read go to be kept, and the sizes of those kept before are read.
    pub(in crate::app) fn sent_files_read(&mut self, key: SessionKey, id: &str, mut files: Images) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let found: Vec<String> = (files.read.iter())
            .filter(|image| image.bytes.is_none() && matches!(image.source, Source::Data { .. }))
            .filter_map(|image| image.name.clone())
            .collect();
        let mut kept = Vec::new();
        take_bytes(&mut files, &mut kept);
        let changes = native.rows.files_sent(id, files);
        draw(&mut self.editor, native, changes);
        let buffer = native.buffer;
        self.keep_native_pictures(key, kept);
        if !found.is_empty() {
            self.pictures_kept(key, found, Vec::new());
        }
        if (self.editor.windows()).any(|window| window.buffer() == buffer) {
            self.request_redraw();
        }
    }
}
