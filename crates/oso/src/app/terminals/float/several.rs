//! Several floating terminals (ADR 0297): the prompt `terminal-float-find` reads, which lists
//! them by their names, the last one shown first, and which a key opens while several are
//! hidden; and the one picked shown where that key shows it.
//!
//! Must not depend on: how a frame is drawn.

use std::time::SystemTime;

use oso_core::buffer::BufferId;
use oso_core::minibuffer::PromptId;

use super::Shows;
use super::rows::{Facts, rows};
use crate::app::App;
use crate::commands::terminal::float as commands_float;

/// The most characters of a floating terminal's directory its row shows.
const PLACE_CELLS: usize = 48;

/// Where the floating terminal picked shows, as the key that asked says, and the prompt the
/// key opened, while it may answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Asking {
    pub(super) shows: Shows,
    pub(super) cd: bool,
    pub(super) prompt: Option<PromptId>,
}

impl App {
    /// The side in front's floating terminals still running, in the order they were made; one
    /// that ended or whose shell could not start is let go.
    pub(super) fn live_floats(&mut self) -> Vec<BufferId> {
        let (live, gone): (Vec<BufferId>, Vec<BufferId>) = (self.side_floats().into_iter())
            .partition(|id| {
                self.editor.buffer(*id).is_some()
                    && (self.terminals.map.get(*id)).is_some_and(|hosted| hosted.ended.is_none())
            });
        for id in gone {
            self.let_float_go(id);
        }
        live
    }

    /// Asks which floating terminal to show, with `terminal-float-find`'s prompt, and keeps
    /// where the key that asked shows it.
    pub(super) fn ask_which_float(&mut self, asking: Asking) {
        self.list_floats();
        let prompt = self.open_host_prompt("terminal-float-find");
        self.terminals.float_asking = prompt.map(|prompt| Asking {
            prompt: Some(prompt),
            ..asking
        });
    }

    /// Shows the floating terminal named `name` in the prompts, where the key whose prompt
    /// gave it shows it, else in the float.
    pub(super) fn float_picked(&mut self, name: &str) {
        let asking = self.terminals.float_asking.take().unwrap_or(Asking {
            shows: Shows::Float,
            cd: false,
            prompt: None,
        });
        let found = (self.live_floats().into_iter()).find(|id| {
            (self.editor.buffer(*id))
                .is_some_and(|buffer| commands_float::short_name(buffer.name()) == name)
        });
        let Some(id) = found else {
            self.editor
                .message(format!("No floating terminal is named {name}"));
            return;
        };
        self.hide_floats();
        self.float_show(asking, id);
    }

    /// Forgets where the floating terminal picked shows once the prompt the key opened is
    /// gone, answered or not.
    pub(in crate::app) fn forget_float_asking(&mut self) {
        let Some(Asking {
            prompt: Some(prompt),
            ..
        }) = self.terminals.float_asking
        else {
            return;
        };
        if !(self.editor.prompts().iter()).any(|open| open.id() == prompt) {
            self.terminals.float_asking = None;
        }
    }

    /// Makes the rows of `terminal-float-find`'s prompt again as it opens, as it opened with
    /// those of the last change: `M-x` and a key of the person's open it without asking here.
    pub(in crate::app) fn renew_floats_listed(&mut self) {
        let asks = (self.editor.prompt())
            .filter(|prompt| prompt.kind().history() == Some(commands_float::HISTORY))
            .map(oso_core::minibuffer::Prompt::id);
        if asks == self.terminals.float_listed {
            return;
        }
        self.terminals.float_listed = asks;
        if let Some(prompt) = asks {
            self.list_floats();
            let rows = self.editor.listed_candidates(commands_float::LIST);
            self.editor.give_rows(prompt, rows, false);
        }
    }

    /// Lists the side in front's floating terminals for `terminal-float-find`'s prompt, by
    /// their names, the last one shown first and the rest in the order they were made, each
    /// with what it does, its directory and its program's title ([`rows`]).
    pub(in crate::app) fn list_floats(&mut self) {
        let mut floats = self.side_floats();
        let side = self.float_side();
        if let Some(&last) = self.terminals.float_last.get(&side)
            && let Some(at) = floats.iter().position(|id| *id == last)
        {
            let last = floats.remove(at);
            floats.insert(0, last);
        }
        let home = self.editor.home();
        let facts: Vec<Facts<'_>> = (floats.iter())
            .filter_map(|id| Some((*id, self.editor.buffer(*id)?)))
            .map(|(id, buffer)| {
                let hosted = self.terminals.map.get(id);
                // Where a prompt for a path from it starts (ADR 0141).
                let place = self.editor.default_directory(id);
                Facts {
                    name: commands_float::short_name(buffer.name()),
                    busy: buffer.is_busy(),
                    used: hosted.and_then(|hosted| hosted.used),
                    place: crate::commands::shown_place(&place, home, PLACE_CELLS),
                    title: hosted.map_or("", |hosted| &hosted.title),
                }
            })
            .collect();
        let items = rows(&facts, SystemTime::now());
        self.editor.set_listed(commands_float::LIST, items.into());
    }
}
