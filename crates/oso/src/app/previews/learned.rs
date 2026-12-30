//! The previews of a library's annotations (ADR 0360): oso reads no library, so the function has one
//! row by the annotation's name until a drawing gives its pictures, each by its name.
//!
//! Must not depend on: processes or the file system: it gets what a drawing gave.
//!
//! - A drawing's pictures that no preview of the project's text accounts for are the annotation's. If
//!   a function has several such annotations, the first has the rows of all.
//! - They are its own alone: not those of another function of its name, as a class's. Of two that
//!   `android` calls the same nothing is known, as its pictures can be either's.
//! - They are known until the list is made anew, or the function is drawn again.

use std::sync::Arc;
use std::time::Instant;

use super::choice::key_of;
use super::picture::{As, Folder, Key, Rest};
use crate::app::App;

/// What a drawing began with, of a function that has rows of such annotations.
#[derive(Default)]
pub(super) struct Began {
    /// The function's name and its place among those of that name, as its rows have them.
    pub(super) function: (String, usize),
    /// The file has another that `android` cannot tell from it: it is asked by the name.
    pub(super) has_twin: bool,
    /// The rows it had of them.
    pub(super) keys: Vec<Key>,
    /// The state of the files on disk that is drawn.
    pub(super) disk: u64,
}

impl App {
    /// A drawing gave `rest` beside the previews that oso knew of: they become the function's rows.
    pub(super) fn previews_learned(
        &mut self,
        began: &Began,
        rest: Vec<Rest>,
        folder: Option<&Arc<Folder>>,
    ) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let was = list.choice.key();
        for key in &began.keys {
            if let Some(drawing) = list.drawings.get_mut(&(As::MAC, key.clone())) {
                drawing.stopped();
            }
        }
        let names = rest.iter().map(|(name, _)| name.clone()).collect();
        list.owns.learn(began.function.clone(), names);
        self.choose_by_cursor();
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let (function, nth) = &began.function;
        let its: Vec<usize> = (list.rows.iter().enumerate())
            .filter(|(_, row)| row.library && (&row.function, row.nth) == (function, *nth))
            .map(|(at, _)| at)
            .collect();
        // The row that was chosen gave way to these.
        if list.choice.at().is_none()
            && was.is_some_and(|key| began.keys.contains(&key))
            && let Some(first) = its.first()
        {
            list.choice.take(&list.rows, *first);
        }
        let keys: Vec<_> = (its.iter().map(|at| (As::MAC, key_of(&list.rows, *at)))).collect();
        for (key, (_, drawn)) in keys.into_iter().zip(rest) {
            if let Some(list) = &mut self.previews.list {
                let now = Instant::now();
                list.drawings.began(key.clone(), now, began.disk);
            }
            self.preview_drawn(key, drawn, folder.cloned());
        }
    }
}
