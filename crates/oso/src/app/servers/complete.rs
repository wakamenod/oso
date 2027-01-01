//! Completion at point (ADR 0138, Completion in the buffer, steps 9 and 9b), on the UI thread:
//! the ask `completion-at-point` makes, the asks the person's typing makes by itself, an
//! item's resolve, and their answers, which open the popup or give an item its edits besides
//! its own. Every ask goes after the event's edits went to the server.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - The person's typing asks at once after one of the server's trigger characters, and once
//!   [`REST`] has passed with three identifier characters typed and nothing moved, as
//!   `corfu-auto` with `corfu-auto-prefix` 3 does. With the popup open on a list the server said
//!   is incomplete, it asks again at once. Only the person's typing (the dispatcher's note).
//! - An ask the host makes by itself says nothing of no answer or of a failed one. A trigger
//!   character's, answered with no items or failed while nothing moved, asks once more at once:
//!   a server may answer from the text before the character went in, as ruby-lsp does while its
//!   worker is busy, and by then it has the character.
//! - No server is asked in what may be a Dockerfile's `FROM` (`dockerfile`, ADR 0349): the person's
//!   own ask says why, and what the typing asks says nothing.
//! - An answer for another revision, cursor, window or buffer, or once a prompt opened, is
//!   dropped: the editor judges it, as it opens the popup.
//! - A row shows its label, then its kind's word and its detail's first line, which the editor
//!   cuts and makes the runs of blanks of one.
//! - A stale answer goes to the freeing thread; the editor frees one it drops, and a popup's
//!   items once it closes, on its worker.

mod dockerfile;

use std::time::{Duration, Instant};

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{AskAt, CompletionPopupAnswer, CompletionPopupItem, CompletionPopupKind};
use oso_lsp::protocol::{Invoked, kind_name};
use oso_lsp::server::{AskContext, AskKind, Completions, Resolved, State};

use super::super::App;
use super::asks::{Asker, Who};

/// The most bytes of a detail an annotation copies: more than a row shows.
const DETAIL_SHOWN: usize = 256;

/// The protocol's kinds of a function and of a template, `Snippet`, which go in by rules of their
/// own (ADR 0379).
const FUNCTION: u8 = 3;
const TEMPLATE: u8 = 15;

/// How long the person's typing rests before it asks by itself (ADR 0138, Q20).
pub(super) const REST: Duration = Duration::from_millis(200);

/// The identifier characters typed before the typing asks by itself (Q20's answer).
const PREFIX: usize = 3;

impl App {
    /// Opens the popup for `completions`, which server `index` answered to `asker`'s ask
    /// about `asked`, unless the ask is stale.
    pub(super) fn completed(
        &mut self,
        index: usize,
        (asked, asker): (BufferId, Asker),
        completions: Completions,
    ) {
        if !self.still_there(asked, &asker) {
            self.freer.free(completions);
            // The typing went on past an incomplete list's ask: one more, from where it is now.
            let incomplete = self
                .editor
                .completion_popup()
                .is_some_and(|popup| popup.incomplete());
            if asker.quiet() && incomplete {
                let at = self.editor.ask_at();
                self.ask_completions(index, at, Invoked::Incomplete);
            }
            return;
        }
        if completions.items.is_empty() && self.trigger_asks_again(index, asked, &asker) {
            self.freer.free(completions);
            return;
        }
        let Completions {
            revision,
            items,
            incomplete,
        } = completions;
        let mut items: Vec<CompletionPopupItem> = items
            .into_iter()
            .map(|item| {
                // The kind's word and the detail's first line, at most what a row shows; the
                // editor makes its runs of blanks one.
                let detail = item.detail.lines().next().unwrap_or_default();
                let detail = &detail[..detail.floor_char_boundary(DETAIL_SHOWN)];
                let mut annotation = String::with_capacity(16 + detail.len());
                annotation.push_str(item.kind.map_or("", kind_name));
                annotation.push(' ');
                annotation.push_str(detail);
                CompletionPopupItem {
                    label: item.label.into(),
                    annotation: annotation.into(),
                    filter: item.filter.map(Into::into),
                    text: item.text.into(),
                    stops: item.stops.into(),
                    choices: item.choices.into(),
                    kind: match item.kind {
                        Some(FUNCTION) => CompletionPopupKind::Function,
                        Some(TEMPLATE) => CompletionPopupKind::Template,
                        _ => CompletionPopupKind::Other,
                    },
                    as_is: item.as_is,
                    own: false,
                    range: item.range,
                    extra: (item.extra.into_iter())
                        .map(|(range, text)| (range, text.into()))
                        .collect(),
                }
            })
            .collect();
        if !asker.is_an_agent_s() {
            items.extend(self.own_items(asked));
        }
        // Where it was asked: the editor judges the answer against it too.
        let answer = CompletionPopupAnswer {
            serial: asker.serial(),
            at: asker.at(asked),
            revision,
            items,
            incomplete,
            // `C-M-i`'s ask, the only one that is not quiet, inserts a sole match or the
            // common prefix first (ADR 0238).
            invoked: !asker.quiet(),
        };
        if let Err(Some(why)) = self.editor.open_completion_popup(answer)
            && !asker.quiet()
        {
            self.editor.message(why);
        }
        // The resolve is asked for after the event, once the server has what `C-M-i` put in: about a
        // text it does not have yet it is not asked.
        self.request_redraw();
    }

    /// After the event's edits went to the servers: what the person typed asks for
    /// completions at once, or once it rests, and the selected item's resolve is asked for, or that of
    /// one inserted before it could be.
    pub(super) fn complete_as_typed(&mut self) {
        if let Some(at) = self.editor.take_completion_typed() {
            self.typed(at);
        }
        let buffer = self.editor.ask_at().buffer;
        let asks = self.editor.completion_popup().is_some()
            || self.editor.completion_resolve_awaited(buffer);
        if let Some(index) = asks
            .then_some(buffer)
            .and_then(|buffer| self.completing_server(buffer))
        {
            self.ask_resolve(index);
        }
    }

    /// The person typed `typed`: a trigger character asks at once, as does typing on in an
    /// incomplete list; three identifier characters ask once the typing rests.
    fn typed(&mut self, at: AskAt) {
        self.servers.typing_rest = None;
        self.servers.trigger_again = None;
        let index = self.completing_server(at.buffer);
        if index.is_none() && !self.own_opens_by_itself(at.buffer) {
            return;
        }
        let Some(typed) = self.editor.completion_typed(at) else {
            return;
        };
        let Some(index) = index else {
            // The person's own snippets alone (ADR 0383): an open list narrows by itself.
            if self.editor.completion_popup().is_none() && typed.word_clusters >= PREFIX {
                self.servers.typing_rest = Some((at, Instant::now() + REST));
            }
            return;
        };
        let triggers = (self.servers.running[index].completing.as_ref())
            .is_some_and(|completing| completing.triggers.contains(&typed.last));
        // One ask of an incomplete list at a time: the popup narrows meanwhile, and a stale
        // answer asks again from where the typing is.
        let asking =
            (self.servers.running[index].asked).contains_key(&(at.buffer, AskKind::Completion));
        let invoked = match self.editor.completion_popup() {
            Some(popup) if popup.incomplete() && !asking => Some(Invoked::Incomplete),
            // An open popup narrows by itself.
            Some(_) => return,
            None if triggers => Some(Invoked::Character(typed.last)),
            None => None,
        };
        if let Some(Invoked::Character(typed)) = invoked {
            self.servers.trigger_again = Some((at, typed));
        }
        match invoked {
            Some(invoked) => self.ask_completions(index, at, invoked),
            None if typed.word_clusters >= PREFIX => {
                self.servers.typing_rest = Some((at, Instant::now() + REST));
            }
            None => {}
        }
    }

    /// Before the loop waits: typing that has rested asks, if nothing moved since.
    pub(in crate::app) fn completion_if_due(&mut self) {
        let Some((at, due)) = self.servers.typing_rest else {
            return;
        };
        if Instant::now() < due {
            return;
        }
        self.servers.typing_rest = None;
        let moved = self.editor.ask_at() != at
            || self.editor.prompt().is_some()
            || self.editor.completion_popup().is_some();
        if moved {
            return;
        }
        match self.completing_server(at.buffer) {
            Some(index) => self.ask_completions(index, at, Invoked::Invoked),
            None if self.own_opens_by_itself(at.buffer) => _ = self.complete_own(at, true),
            None => {}
        }
    }

    /// When typing that waits asks, for the loop's wake.
    pub(in crate::app) fn completion_deadline(&self) -> Option<Instant> {
        self.servers.typing_rest.map(|(_, due)| due)
    }

    /// `taken`'s ask failed: a trigger character's asks once more while nothing moved, and the person's own
    /// snippets are still there (ADR 0383). Says whether either is so.
    pub(super) fn trigger_failed(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
    ) -> bool {
        taken.is_some_and(|(asked, asker)| {
            self.still_there(asked, &asker)
                && (self.trigger_asks_again(index, asked, &asker)
                    || (!asker.is_an_agent_s()
                        && self.complete_own(asker.at(asked), asker.quiet())))
        })
    }

    /// After `asker`'s ask about `asked` found nothing or failed, while nothing moved: if it was
    /// a trigger character's, asks server `index` once more, and says whether it did.
    fn trigger_asks_again(&mut self, index: usize, asked: BufferId, asker: &Asker) -> bool {
        let at = asker.at(asked);
        let again =
            (self.servers.trigger_again).filter(|(typed_at, _)| asker.quiet() && *typed_at == at);
        let Some((at, typed)) = again else {
            return false;
        };
        self.servers.trigger_again = None;
        self.ask_completions(index, at, Invoked::Character(typed));
        true
    }

    /// Asks server `index` for completions at `at`, by itself, saying nothing of no answer.
    fn ask_completions(&mut self, index: usize, at: AskAt, invoked: Invoked) {
        let context = AskContext::Completion(invoked);
        self.send_ask(index, (at, AskKind::Completion, context), Who::Host);
    }

    /// Whether no server is asked for the completions at `at`, as a Dockerfile's `FROM` may be there
    /// (ADR 0349); said, unless the host asks by itself, `quiet`.
    pub(super) fn completion_withheld(&mut self, at: AskAt, quiet: bool) -> bool {
        let Some(shown) = self.editor.buffer(at.buffer) else {
            return false;
        };
        if shown.mode() != Mode::Dockerfile || !dockerfile::may_be_in_from(shown.text(), at.offset)
        {
            return false;
        }
        // The person's own send nothing out (ADR 0383).
        if !at.agent && self.complete_own(at, quiet) {
            return true;
        }
        if !quiet {
            (self.editor)
                .message("No completion in a FROM: a server may look its image up on the network");
            self.request_redraw();
        }
        true
    }

    /// Asks server `index` to resolve the popup's selected item, or one inserted before it could be, if
    /// it resolves and the item has not been asked about. Not while the resolve of one inserted is
    /// waited for, as a new ask takes an old one's place, and its `use` line would be lost (ADR 0379).
    fn ask_resolve(&mut self, index: usize) {
        let resolves = (self.servers.running.get(index))
            .and_then(|running| running.completing.as_ref())
            .is_some_and(|completing| completing.resolves);
        let buffer = self.editor.ask_at().buffer;
        let waits = resolves
            && self.editor.completion_resolve_awaited(buffer)
            && (self.servers.running[index].asked).contains_key(&(buffer, AskKind::Resolve));
        if !resolves && self.editor.completion_resolve_awaited(buffer) {
            // None of its edits will come, so none are waited for.
            self.editor.take_completion_resolve();
            self.editor.completion_unresolved(buffer);
        }
        if !resolves || waits {
            return;
        }
        let Some((answer, item)) = self.editor.take_completion_resolve() else {
            return;
        };
        let at = self.editor.ask_at();
        let context = AskContext::Item {
            answer,
            index: item,
        };
        self.send_ask(index, (at, AskKind::Resolve, context), Who::Host);
    }

    /// An item's resolve came: its edits besides its own go with it, or in after it. The next is asked
    /// for after the event.
    pub(super) fn resolved(&mut self, resolved: Resolved) {
        let Resolved {
            answer,
            index,
            revision,
            extra,
        } = resolved;
        let before = self.editor.ask_at();
        if (self.editor).completion_resolved((answer, index), revision, extra) {
            // Typing that rests still asks, as the person moved nothing.
            let now = self.editor.ask_at();
            if let Some((at, _)) = &mut self.servers.typing_rest
                && *at == before
            {
                *at = now;
            }
            self.request_redraw();
        }
    }

    /// The resolve that `taken` asked for failed: none of its edits come. The next is asked for after
    /// the event.
    pub(super) fn unresolved(&mut self, taken: Option<(BufferId, Asker)>) {
        if let Some((asked, _)) = taken {
            self.editor.completion_unresolved(asked);
        }
    }

    /// The server to ask by itself about `buffer`: one that follows it, runs and completes;
    /// nothing is said of none.
    fn completing_server(&self, buffer: BufferId) -> Option<usize> {
        (self.quietly_asked_server(buffer))
            .filter(|&index| self.servers.running[index].completing.is_some())
    }

    /// The server of `buffer`'s mode if it follows it and runs, for what the host asks by itself.
    pub(super) fn quietly_asked_server(&self, buffer: BufferId) -> Option<usize> {
        let index = self.running_for(buffer)?;
        let running = &self.servers.running[index];
        let open = running
            .documents
            .get(&buffer)
            .is_some_and(|open| open.closed.is_none());
        let runs = matches!(running.state, State::Ready | State::Working(_));
        (open && runs).then_some(index)
    }
}
