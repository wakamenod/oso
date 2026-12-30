//! Saving the chosen preview's picture (ADR 0360, step 5), on a thread of its own.
//!
//! Must not depend on: a decoder or processes; the file is copied as it was drawn.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::thread;

use super::picture::Picture;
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

/// Copies what `shown` shows to the new file at `path`. It holds the picture, whose file goes once nobody
/// does, as when a new one comes meanwhile.
#[expect(clippy::needless_pass_by_value, reason = "it is held until the end")]
fn copy(shown: Picture, path: &Path) -> std::io::Result<()> {
    save_new(File::open(shown.seen())?, path)
}

impl App {
    /// Copies the picture the window shows to the new file at `path`.
    pub(super) fn save_preview(&mut self, path: String) {
        let shown = (self.previews.list.as_ref())
            .and_then(|list| list.drawings.get(&list.chosen()?)?.shown())
            .cloned();
        let Some(shown) = shown else {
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
                let saved = copy(shown, &path).map_err(|e| e.to_string());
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use super::super::picture::{As, Drawings, Drawn, Folder};
    use super::copy;
    use crate::saver::tests::Scratch;

    #[test]
    fn a_picture_that_gave_way_to_a_new_one_is_still_saved() {
        let scratch = Scratch::new("preview-save");
        let own = scratch.path().join("1");
        fs::create_dir(&own).unwrap();
        fs::write(own.join("picture.png"), "picture").unwrap();
        let mut all = Drawings::default();
        let drawn = Drawn::Picture(own.join("picture.png"));
        let folder = Some(Arc::new(Folder::new(own)));
        let (shown, _) = all.drew((As::MAC, ("a".into(), 0)), drawn, folder);
        drop(all.clear());
        // Its folder would be removed by now.
        thread::sleep(Duration::from_millis(300));
        let to = scratch.path().join("saved.png");
        copy(shown.unwrap(), &to).unwrap();
        assert_eq!(fs::read_to_string(to).unwrap(), "picture");
    }
}
