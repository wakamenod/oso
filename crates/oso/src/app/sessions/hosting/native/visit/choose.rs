//! The files a path written in a reply may name, when several do (ADR 0207): a prompt offers
//! them in ECC's order, and the one picked opens and is remembered for the session.
//!
//! Must not depend on: the disk; what is offered was looked at on the look's thread, and opening
//! it asks the loader as `C-x C-f` does.
//!
//! - The prompt opens when the look ends only if no key came after the `RET` that asked, so that
//!   nothing typed meanwhile picks (ADR 0072's reason); else the echo area says how many match,
//!   and the next `RET` on the path offers them, from its command.
//! - It is [`VISIT_PICK`]'s, keeps no history, as a withheld transcript's paths go nowhere else,
//!   and offers each as the echo area names it, escaped. The one picked is told by its place
//!   among them; two that read alike open neither.
//! - What is picked opens only if the window `RET` was pressed in still shows the transcript.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::CompletionStyle;
use oso_core::window::WindowId;

use super::{Choosing, MAX_PICKED, MAX_SHOWN};
use crate::app::App;
use crate::commands::agent_sessions::VISIT_PICK;
use crate::git::printable;
use crate::sessions::worker::SessionKey;

impl Choosing {
    /// Whether these are the files of path `written`, in session `key`'s reply, for `window`
    /// showing `transcript`.
    pub(super) fn is(
        &self,
        key: SessionKey,
        written: &str,
        (window, transcript): (WindowId, BufferId),
    ) -> bool {
        self.key == key
            && self.written == written
            && self.window == window
            && self.transcript == transcript
    }

    /// What the prompt offers for each file.
    fn offered(&self) -> Vec<String> {
        (self.places.iter())
            .map(|place| printable(&place.shown, MAX_SHOWN))
            .collect()
    }
}

impl App {
    /// Offers `choosing`'s files, found for a `RET` after which the dispatcher had received
    /// `received` keys, if none came since; else says how many match and keeps them for the next
    /// `RET` on the path.
    pub(super) fn offer_or_wait(&mut self, choosing: Choosing, received: u64) {
        if self.dispatcher.received() == received {
            return self.offer(choosing);
        }
        let said = format!(
            "{} files match {}; RET on it to choose",
            choosing.places.len(),
            printable(&choosing.written, MAX_SHOWN)
        );
        self.hosting.natives.visits.choosing = Some(choosing);
        self.editor.echo_withheld_text(said);
    }

    /// Offers `choosing`'s files in a prompt, unless one is open, which the echo area says.
    pub(super) fn offer(&mut self, mut choosing: Choosing) {
        let label = format!("Open {}: ", printable(&choosing.written, MAX_SHOWN));
        let items: Arc<[Candidate]> = (choosing.offered().into_iter())
            .map(|text| Candidate::new(text, "", ""))
            .collect();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        let editor = &mut self.editor;
        let opened = self.dispatcher.read_for_host(editor, VISIT_PICK, |editor| {
            let prompt = editor.open_completion_as(label, VISIT_PICK, items, style)?;
            editor.keep_out_of_history(prompt);
            Ok(prompt)
        });
        if opened.is_none() {
            return self
                .editor
                .message("A prompt is open; the files that match were not offered");
        }
        choosing.offered = true;
        self.hosting.natives.visits.choosing = Some(choosing);
        self.request_redraw();
    }

    /// Opens `picked`, one of the files the prompt offered, and remembers it for the path.
    pub(in crate::app) fn visit_picked(&mut self, picked: &str) {
        let visits = &mut self.hosting.natives.visits;
        let Some(choosing) = visits.choosing.take_if(|choosing| choosing.offered) else {
            return self.editor.message("No path waits for a file to be picked");
        };
        let here = self.editor.window();
        if here.id() != choosing.window || here.buffer() != choosing.transcript {
            return;
        }
        let offered = choosing.offered();
        let mut alike = offered
            .iter()
            .enumerate()
            .filter(|(_, text)| *text == picked);
        let at = match (alike.next(), alike.next()) {
            (Some((at, _)), None) => at,
            (Some(_), Some(_)) => {
                return self
                    .editor
                    .message("Two of the files offered read alike; not opened");
            }
            (None, _) => return self.editor.message("Not one of the files offered"),
        };
        let Some(place) = choosing.places.into_iter().nth(at) else {
            return;
        };
        let picks = &mut self.hosting.natives.visits.picked;
        if picks.len() >= MAX_PICKED
            && let Some(old) = picks.keys().next().cloned()
        {
            picks.remove(&old);
        }
        picks.insert((choosing.key, choosing.written), place.path.clone());
        self.open_found(place);
    }
}
