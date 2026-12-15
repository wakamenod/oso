//! What a native session's composer says its send key does now (ADR 0305, ADR 0308): the
//! outcome of a send, which the mark on its first row, the words on its float's bottom edge and
//! its placeholder's first part all come from, worked out before a frame and kept until it
//! changes, with the keys as bound.
//!
//! Must not depend on: how a frame is drawn: the drawing decides where and whether it shows.

use oso_core::buffer::BufferId;

use super::super::Native;
use super::super::NativeSessions;
use super::super::note::NativeState;
use super::Placeholder;
use crate::app::App;
use crate::sessions::native::queue::{Run, Turn};
use crate::sessions::native::sends::{Outcome, Part, SendKeys, outcome, text_of, words};

/// What a composer says, kept from frame to frame while its outcome stays.
#[derive(Debug)]
pub(in crate::app) struct Says {
    pub(in crate::app) outcome: Outcome,
    secret: bool,
    /// The bottom edge's parts, the first always shown.
    pub(in crate::app) parts: Vec<Part>,
    /// The placeholder's, the whole of it first and then with fewer of its parts.
    pub(in crate::app) usual: [String; 3],
}

/// Where native session `native`'s process is, `awaited` while its host is looked for or it
/// is being taken over from it: starting, as what is sent then goes once it runs.
pub(super) fn run_of(native: &Native, awaited: bool) -> Run {
    match (&native.stream, native.state) {
        (Some(_), _) => Run::Running,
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
    /// outcome, or whether it is secret, changed, or the keys were named again.
    pub(in crate::app) fn note_says(&mut self) {
        let Some(placeholder) = self.hosting.natives.placeholder.as_ref() else {
            return;
        };
        let attaching = &self.hosting.natives.resuming.attaching;
        for (key, native) in self.hosting.natives.map.iter_mut() {
            let Some(composer) = native.composing.buffer else {
                continue;
            };
            let secret = (self.editor.buffer(composer)).is_some_and(|buffer| buffer.is_secret());
            // Whether a restart is under way changes no send's outcome: it holds only the queue.
            let turn = Turn {
                busy: native.composing.busy,
                run: run_of(native, attaching.awaits(*key)),
                leaving: false,
            };
            let outcome = outcome(&native.composing.queue, turn);
            refresh(&mut native.composing.says, (outcome, secret), placeholder);
        }
    }
}

/// Makes `kept` say `outcome` for a composer that is `secret` or not, with `placeholder`'s keys:
/// again only where it said another.
fn refresh(kept: &mut Option<Says>, (outcome, secret): (Outcome, bool), placeholder: &Placeholder) {
    if kept
        .as_ref()
        .is_some_and(|says| (says.outcome, says.secret) == (outcome, secret))
    {
        return;
    }
    let parts = words(outcome, secret, &placeholder.keys);
    let usual = usual(parts.first().map(|part| text_of(part)), &placeholder.back);
    *kept = Some(Says {
        outcome,
        secret,
        parts,
        usual,
    });
}

/// An empty composer's placeholder, its first part `first` and `back` the key back to the
/// transcript: the whole of it, then without that key, then its words alone.
fn usual(first: Option<String>, back: &str) -> [String; 3] {
    let what = "Write to Claude".to_owned();
    let says = match first {
        Some(first) => format!("{what} · {first}"),
        None => what.clone(),
    };
    [format!("{says} · {back} transcript"), says, what]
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
        let mut natives = Self::saying(["Write to Claude"; 3], "", None);
        let keys = SendKeys {
            send: Some("C-c C-c".to_owned()),
            prefix: Some("C-u".to_owned()),
            cancel: Some("C-c C-k".to_owned()),
        };
        let parts = words(outcome, false, &keys);
        let usual = usual(parts.first().map(|part| text_of(part)), "C-c C-o");
        let mut native = super::super::markdown::tests::native(host);
        native.composing.buffer = Some(composer);
        native.composing.says = Some(Says {
            outcome,
            secret: false,
            parts,
            usual,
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
    use super::{Outcome, Placeholder, Run, Says, SendKeys, Turn, outcome, refresh, run_of};
    use super::{text_of, usual};
    use crate::sessions::native::queue::{Queue, Sent};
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
        assert_eq!(outcome(&queue, awaited), Outcome::QueuesUntilStarts);
        assert_eq!(queue.send("Xdraft".to_owned(), awaited), Sent::Queued(1));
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
        assert_eq!(queue.send("Xdraft".to_owned(), ended), Sent::Queued(1));
        assert_eq!(queue.idle(runs), None);
    }

    /// What a composer says is made again as the outcome or its secrecy changes, and only then.
    #[test]
    fn what_a_composer_says_is_made_again_only_as_it_changes() {
        let placeholder = Placeholder {
            usual: Default::default(),
            takes: String::new(),
            cycles: String::new(),
            keys: SendKeys {
                send: Some("C-c C-c".to_owned()),
                ..SendKeys::default()
            },
            back: "C-c C-o".to_owned(),
            compose: None,
            end: None,
        };
        let mut kept = None;
        refresh(&mut kept, (Outcome::Sends, false), &placeholder);
        let said = |kept: &Option<Says>| text_of(&kept.as_ref().unwrap().parts[0]);
        assert_eq!(said(&kept), "C-c C-c sends");
        // The same: kept as it was, its strings not made again.
        let before = kept.as_ref().unwrap().usual[0].as_ptr();
        refresh(&mut kept, (Outcome::Sends, false), &placeholder);
        assert_eq!(kept.as_ref().unwrap().usual[0].as_ptr(), before);
        // A turn starts; the composer turns secret.
        refresh(&mut kept, (Outcome::QueuesForTurn(0), false), &placeholder);
        assert_eq!(said(&kept), "C-c C-c queues for the turn's end");
        refresh(&mut kept, (Outcome::QueuesForTurn(0), true), &placeholder);
        assert_eq!(said(&kept), "C-c C-c sends nothing: secret");
    }

    #[test]
    fn the_placeholder_begins_with_what_the_send_does() {
        assert_eq!(
            usual(
                Some("C-c C-c queues for the turn's end".to_owned()),
                "C-c C-o"
            ),
            [
                "Write to Claude · C-c C-c queues for the turn's end · C-c C-o transcript",
                "Write to Claude · C-c C-c queues for the turn's end",
                "Write to Claude",
            ]
        );
        assert_eq!(
            usual(None, "C-c C-o"),
            [
                "Write to Claude · C-c C-o transcript",
                "Write to Claude",
                "Write to Claude",
            ]
        );
    }
}
