//! Saving the chosen preview's picture (ADR 0360, step 5), on a thread of its own.
//!
//! Must not depend on: a decoder or processes; the file is copied as it was drawn.

use std::fs::File;
use std::path::PathBuf;
use std::thread;

use super::{Done, What};
use crate::app::App;
use crate::app::user_event::UserEvent;
use crate::saver::save_new;

/// Where a picture was saved, or why not.
#[derive(Debug)]
pub(super) struct Saved {
    path: PathBuf,
    saved: Result<(), String>,
}

impl App {
    /// Copies the picture the window shows to the new file at `path`.
    pub(super) fn save_preview(&mut self, path: String) {
        let shown = (self.previews.list.as_ref())
            .and_then(|list| list.drawings.get(&list.choice.key()?)?.shown())
            .map(|picture| picture.path.clone());
        let Some(from) = shown else {
            return self.editor.echo("There is no picture to save");
        };
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return self.editor.echo("The picture needs a whole path");
        }
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name("oso-preview-save".into())
            .spawn(move || {
                let saved = File::open(from)
                    .and_then(|picture| save_new(picture, &path))
                    .map_err(|e| e.to_string());
                let _ = waker.send(UserEvent::Preview(Done(What::Saved(Saved { path, saved }))));
            });
        if let Err(e) = started {
            self.editor.echo(format!("The picture was not saved: {e}"));
        }
    }

    pub(super) fn preview_saved(&mut self, Saved { path, saved }: &Saved) {
        let path = path.display();
        self.editor.echo(match saved {
            Ok(()) => format!("Saved the picture to {path}"),
            Err(why) => format!("The picture was not saved to {path}: {why}"),
        });
        self.request_redraw();
    }
}
