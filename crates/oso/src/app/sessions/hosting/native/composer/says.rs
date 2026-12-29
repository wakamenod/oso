//! What a native session's composer says its send key does now (ADR 0305, ADR 0308): the
//! outcome of a send, which the mark on its first row and the words in the row under its text
//! both come from, worked out before a frame and kept until it changes, with the keys as bound.
//!
//! Must not depend on: how a frame is drawn: the drawing decides where and whether it shows.

use oso_core::buffer::{Buffer, BufferId};

use super::super::Native;
use super::super::NativeSessions;
use super::super::note::NativeState;
use super::super::opencode::Watch;
use super::Placeholder;
use crate::app::App;
use crate::dispatch::abbreviated;
use crate::sessions::native::queue::{Run, Turn};
use crate::sessions::native::sends::{Holds, Outcome, Part, SendKeys, outcome, words};
use crate::sessions::send::shell::{command, spelled};

/// What a composer says, kept from frame to frame while its outcome stays.
#[derive(Debug)]
pub(in crate::app) struct Says {
    pub(in crate::app) outcome: Outcome,
    holds: Holds,
    /// What the send key does, in parts, the first first to keep.
    pub(in crate::app) parts: Vec<Part>,
    /// Where a shell command runs, for one (ADR 0374).
    pub(in crate::app) place: Option<String>,
}

/// Where native session `native`'s process is, `awaited` while its host is looked for or it
/// is being taken over from it: starting, as what is sent then goes once it runs.
pub(in crate::app::sessions::hosting::native) fn run_of(native: &Native, awaited: bool) -> Run {
    match (&native.stream, native.state) {
        (Some(_), _) => (native.opencode.as_ref()).map_or(Run::Running, Watch::run),
        (None, NativeState::Starting) => Run::Starting,
        (None, _) if awaited => Run::Starting,
        (None, _) => Run::Ended,
    }
}

impl NativeSessions {
    /// What the composer of the session whose transcript is `host` says, once a frame was
    /// about to show it.
    pub(in crate::app) fn says(&self, host: BufferId) -> Option<&Says> {
        let native = self.map.values().find(|native| native.buffer == host)?;
        native.composing.says.as_ref()
    }

    /// The transcripts of the native sessions.
    pub(in crate::app) fn transcripts(&self) -> impl Iterator<Item = BufferId> + '_ {
        self.map.values().map(|native| native.buffer)
    }

    /// What the composer `composer` says.
    pub(in crate::app) fn says_of(&self, composer: BufferId) -> Option<&Says> {
        let native = self.map.get(&self.composer_session(composer)?)?;
        native.composing.says.as_ref()
    }
}

impl App {
    /// Works out what each native session's composer says, before a frame: again where its
    /// outcome, or what it holds, changed, or the keys were named again.
    pub(in crate::app) fn note_says(&mut self) {
        let Some(placeholder) = self.hosting.natives.placeholder.as_ref() else {
            return;
        };
        let attaching = &self.hosting.natives.resuming.attaching;
        for (key, native) in self.hosting.natives.map.iter_mut() {
            let Some(composer) = native.composing.buffer else {
                continue;
            };
            let mut holds = self.editor.buffer(composer).map_or(Holds::Nothing, holds);
            // An empty one sends the outputs that wait (ADR 0374).
            if holds == Holds::Nothing && native.composing.sends_outputs_alone() {
                holds = Holds::Text;
            }
            // Whether a restart is under way changes no send's outcome: it holds only the queue.
            let turn = Turn {
                busy: native.composing.busy,
                run: run_of(native, attaching.awaits(*key)),
                leaving: false,
            };
            let text = self
                .editor
                .buffer(composer)
                .map(first_line)
                .unwrap_or_default();
            let able = super::steering::able(native, &text);
            let outcome = match outcome(&native.composing.queue, turn, able) {
                sends if runs(sends, holds, &text) => Outcome::Runs,
                sends => sends,
            };
            refresh(&mut native.composing.says, (outcome, holds), placeholder);
            if outcome == Outcome::Runs
                && let Some(says) = native.composing.says.as_mut()
                && says.place.is_none()
                && let Some(directory) = self.hosting.table.directory(*key)
            {
                let place = abbreviated(directory, self.editor.home());
                says.place = Some(spelled(&place.to_string()));
            }
        }
    }
}

/// Whether the send runs `text`, the start of a composer's draft, in a shell in place of what it
/// `sends`: not a queued message's edit, which is put back, nor a secret, and not where oso runs no
/// shell command, as `composer::shell` refuses them.
fn runs(sends: Outcome, holds: Holds, text: &str) -> bool {
    !cfg!(windows) && holds == Holds::Text && sends != Outcome::PutsBack && command(text).is_some()
}

/// What the composer `buffer` holds. Its text is read to its first character that is no white space.
fn holds(buffer: &Buffer) -> Holds {
    if buffer.is_secret() {
        Holds::Secret
    } else if buffer.text().chunks().all(|chunk| chunk.trim().is_empty()) {
        Holds::Nothing
    } else {
        Holds::Text
    }
}

/// The start of what the composer `buffer` holds, as far as a command's word goes: short, as it is
/// read before each frame.
fn first_line(buffer: &Buffer) -> String {
    const MOST: usize = 256;
    buffer
        .text()
        .chunks()
        .flat_map(str::chars)
        .take(MOST)
        .collect()
}

/// Makes `kept` say `outcome` for a composer that `holds` what it does, with `placeholder`'s keys:
/// again only where it said another.
fn refresh(kept: &mut Option<Says>, (outcome, holds): (Outcome, Holds), placeholder: &Placeholder) {
    if kept
        .as_ref()
        .is_some_and(|says| (says.outcome, says.holds) == (outcome, holds))
    {
        return;
    }
    let parts = words(outcome, holds, &placeholder.keys);
    *kept = Some(Says {
        outcome,
        holds,
        parts,
        place: None,
    });
}

/// The keys the words name, as `bound` names them in the composer: `None` for one unbound.
pub(super) fn send_keys(bound: impl Fn(&str) -> String) -> SendKeys {
    let key = |name: &str| Some(bound(name)).filter(|key| !key.starts_with("M-x "));
    SendKeys {
        send: key("native-composer-send"),
        prefix: key("universal-argument"),
        cancel: key("native-composer-cancel"),
    }
}

#[cfg(test)]
impl NativeSessions {
    /// Sessions whose transcript `host` has the composer `composer`, which says that the send
    /// key's outcome is `outcome`, with the keys as bound by default; its footer is `footer`.
    pub(in crate::app) fn sending(
        (host, composer): (BufferId, BufferId),
        outcome: Outcome,
        footer: Option<crate::sessions::native::footer::Footer>,
    ) -> Self {
        let mut natives = Self::saying("", None);
        let keys = SendKeys {
            send: Some("C-c C-c".to_owned()),
            prefix: Some("C-u".to_owned()),
            cancel: Some("C-c C-k".to_owned()),
        };
        let parts = words(outcome, Holds::Text, &keys);
        let mut native = super::super::markdown::tests::native(host);
        native.composing.buffer = Some(composer);
        native.composing.says = Some(Says {
            outcome,
            holds: Holds::Text,
            parts,
            place: (outcome == Outcome::Runs).then(|| "~/src/tidepool".to_owned()),
        });
        native.status.footer = footer;
        natives.map.insert(1, native);
        natives
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::markdown::tests::native;
    use super::super::super::note::NativeState;
    use super::{
        Holds, Outcome, Placeholder, Run, Says, SendKeys, Turn, holds, outcome, refresh, run_of,
        runs,
    };
    use crate::sessions::native::queue::{NotSteered, Queue, Sent};
    use crate::sessions::native::sends::text_of;
    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;

    /// A session with no process whose host is awaited is starting, whatever its modeline says:
    /// one stopped, and one taken over whose stream is not through yet ("A send while a
    /// session is being attached, as amended"). Not awaited, it has ended.
    #[test]
    fn a_session_whose_host_is_awaited_is_starting() {
        let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
        let mut native = native(editor.add_native_session_buffer("*claude: a*"));
        for state in [
            NativeState::Stopped,
            NativeState::Running,
            NativeState::Failed,
        ] {
            native.state = state;
            assert_eq!(run_of(&native, true), Run::Starting, "{state:?}");
            assert_eq!(run_of(&native, false), Run::Ended, "{state:?}");
        }
        native.state = NativeState::Starting;
        assert_eq!(run_of(&native, false), Run::Starting);
    }

    /// A send while its host is awaited is queued, not held for the person, and goes once the
    /// session runs and is idle, with no second send.
    #[test]
    fn a_send_while_its_host_is_awaited_goes_once_it_runs() {
        let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
        let mut native = native(editor.add_native_session_buffer("*claude: a*"));
        native.state = NativeState::Stopped;
        let awaited = Turn {
            busy: false,
            run: run_of(&native, true),
            leaving: false,
        };
        let mut queue = Queue::default();
        assert_eq!(
            outcome(&queue, awaited, Err(NotSteered::Unable)),
            Outcome::QueuesUntilStarts
        );
        assert_eq!(queue.send("Xdraft".into(), awaited), Sent::Queued(1));
        assert_eq!(queue.paused(), None);
        let runs = Turn {
            run: Run::Running,
            ..awaited
        };
        assert_eq!(queue.idle(runs).as_deref(), Some("Xdraft"));
        // Not awaited, the same send waits for the person, as for a session that ended.
        let ended = Turn {
            run: run_of(&native, false),
            ..awaited
        };
        let mut queue = Queue::default();
        assert_eq!(queue.send("Xdraft".into(), ended), Sent::Queued(1));
        assert_eq!(queue.idle(runs), None);
    }

    /// What a composer says is made again as the outcome or what it holds changes, and only then.
    #[test]
    fn what_a_composer_says_is_made_again_only_as_it_changes() {
        let placeholder = Placeholder {
            takes: String::new(),
            cycles: String::new(),
            keys: SendKeys {
                send: Some("C-c C-c".to_owned()),
                ..SendKeys::default()
            },
            compose: None,
            queue: crate::sessions::native::render::QueueKeys::default(),
        };
        let mut kept = None;
        refresh(&mut kept, (Outcome::Sends, Holds::Text), &placeholder);
        let said = |kept: &Option<Says>| text_of(&kept.as_ref().unwrap().parts[0]);
        assert_eq!(said(&kept), "C-c C-c sends");
        // The same: kept as it was, its strings not made again.
        let before = kept.as_ref().unwrap().parts.as_ptr();
        refresh(&mut kept, (Outcome::Sends, Holds::Text), &placeholder);
        assert_eq!(kept.as_ref().unwrap().parts.as_ptr(), before);
        // A turn starts; the composer turns secret.
        refresh(
            &mut kept,
            (Outcome::QueuesForTurn(0), Holds::Text),
            &placeholder,
        );
        assert_eq!(said(&kept), "C-c C-c queues for the turn's end");
        refresh(
            &mut kept,
            (Outcome::QueuesForTurn(0), Holds::Secret),
            &placeholder,
        );
        assert_eq!(said(&kept), "C-c C-c sends nothing: secret");
        // Its text is taken out while the turn runs.
        refresh(
            &mut kept,
            (Outcome::QueuesForTurn(0), Holds::Nothing),
            &placeholder,
        );
        assert!(kept.as_ref().unwrap().parts.is_empty());
    }

    /// The look goes with what the send does: an edit is put back and a secret sent nowhere.
    #[test]
    fn a_command_runs_whatever_the_session_does_but_no_edit_and_no_secret() {
        for sends in [Outcome::Sends, Outcome::QueuesUntilRuns, Outcome::Full] {
            assert_eq!(runs(sends, Holds::Text, "!"), !cfg!(windows), "{sends:?}");
            assert!(!runs(sends, Holds::Text, " ! ls"));
            assert!(!runs(sends, Holds::Secret, "! ls"));
        }
        assert!(!runs(Outcome::PutsBack, Holds::Text, "! ls"));
    }

    /// White space alone is no message, as the queue has it.
    #[test]
    fn a_composer_of_white_space_holds_nothing() {
        let turn = Turn {
            busy: true,
            run: Run::Running,
            leaving: false,
        };
        for (text, held) in [
            ("", Holds::Nothing),
            (" \n\t\u{3000}", Holds::Nothing),
            ("\n x", Holds::Text),
        ] {
            assert_eq!(holds(&Buffer::from_text("c", text)), held, "{text:?}");
            let queued = Queue::default().send(text.into(), turn) == Sent::Queued(1);
            assert_eq!(queued, held == Holds::Text, "{text:?}");
        }
    }
}
