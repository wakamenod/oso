//! What an empty composer's placeholder says (ADR 0170 and 0308, as amended): that it writes to
//! Claude, or to opencode where its session runs there (ADR 0341), as the row under its text names the keys; or, while its session has one, the CLI's prompt
//! suggestion and the key that takes it (ADR 0165, part 3f). And the keys, as they are bound now,
//! which that row, its session's footer, a hidden draft's pill and the mark of rows below name.
//!
//! Must not depend on: how a frame is drawn: the drawing decides where and whether it shows.

use oso_core::buffer::BufferId;

use super::super::NativeSessions;
use super::says::send_keys;
use crate::app::App;
use crate::dispatch::Dispatcher;
use crate::sessions::driver::Driver;
use crate::sessions::native::render::QueueKeys;
use crate::sessions::native::sends::SendKeys;

/// What an empty composer with no suggestion says it is for.
const WRITE: &str = "Write to Claude";
/// The same in a session on opencode (ADR 0341).
const WRITE_ON_OPENCODE: &str = "Write to opencode";

/// What oso says with a suggestion in an empty composer, and the keys a composer's parts name.
#[derive(Debug)]
pub(in crate::app) struct Placeholder {
    /// What follows a suggestion.
    pub(in crate::app) takes: String,
    /// What follows the permission mode in the session's footer.
    pub(in crate::app) cycles: String,
    /// The keys that say what the send key does (ADR 0305).
    pub(super) keys: SendKeys,
    /// The transcript's key to its composer, which its hidden draft's pill names (ADR 0308).
    pub(in crate::app) compose: Option<String>,
    /// The keys a queue's heading names (ADR 0165, step 2).
    pub(super) queue: QueueKeys,
}

impl Placeholder {
    /// The keys of the composer, as bound.
    pub(in crate::app::sessions::hosting::native) fn keys(&self) -> &SendKeys {
        &self.keys
    }

    /// `key` cancels.
    #[cfg(test)]
    pub(in crate::app::sessions::hosting::native) fn bind_cancel(&mut self, key: &str) {
        self.keys.cancel = Some(key.to_owned());
    }
}

impl NativeSessions {
    /// What oso says in an empty composer's placeholder, or nothing before one was drawn.
    pub(in crate::app) fn placeholder(&self) -> Option<&Placeholder> {
        self.placeholder.as_ref()
    }

    /// The prompt suggestion of the session whose composer `composer` is, if it has one.
    pub(in crate::app) fn suggested(&self, composer: BufferId) -> Option<&str> {
        let native = self.map.get(&self.composer_session(composer)?)?;
        native.composing.suggestion.as_deref()
    }

    /// What composer `composer`, empty and with no suggestion, says it is for: whom it writes to.
    pub(in crate::app) fn writes_to(&self, composer: BufferId) -> &'static str {
        let native = (self.composer_session(composer)).and_then(|key| self.map.get(&key));
        match native.map(|native| native.driver) {
            Some(Driver::Opencode) => WRITE_ON_OPENCODE,
            _ => WRITE,
        }
    }

    /// Forgets the keys the placeholder names, as the user's keys or menus changed, and what
    /// the composers say with them.
    pub(in crate::app) fn forget_placeholder(&mut self) {
        self.placeholder = None;
        for native in self.map.values_mut() {
            native.composing.says = None;
            native.composing.looked = None;
        }
    }
}

impl App {
    /// Names the composer's keys for its placeholder, before a frame that may show one: once,
    /// until they are forgotten.
    pub(in crate::app) fn note_placeholder(&mut self) {
        let natives = &mut self.hosting.natives;
        if natives.placeholder.is_none() && !natives.map.is_empty() {
            natives.placeholder = Some(texts(&self.dispatcher));
        }
    }
}

/// The placeholder, with `dispatcher`'s keys.
fn texts(dispatcher: &Dispatcher) -> Placeholder {
    let take = dispatcher.where_is_in_composer("native-session-take-suggestion");
    let cycle = dispatcher.where_is_in_composer("native-session-cycle-mode");
    Placeholder {
        takes: format!("   ({take} takes it)"),
        cycles: format!(" ({cycle} to cycle)"),
        keys: send_keys(|name| dispatcher.where_is_in_composer(name)),
        compose: Some(dispatcher.where_is_in_transcript("native-session-compose"))
            .filter(|key| !key.starts_with("M-x ")),
        queue: queue_keys(dispatcher),
    }
}

/// The keys a queue's heading names, as `dispatcher` binds them: the way to it and the send from
/// the composer, the rest in the transcript, where its rows are. One reached only by `M-x` is left
/// out.
fn queue_keys(dispatcher: &Dispatcher) -> QueueKeys {
    let bound = |key: String| Some(key).filter(|key| !key.starts_with("M-x "));
    let row = |name| bound(dispatcher.where_is_in_transcript(name));
    QueueKeys {
        go: bound(dispatcher.where_is_in_composer("native-session-queue")),
        send: bound(dispatcher.where_is_in_composer("native-composer-send")),
        take_back: row("native-session-visit"),
        edit: row("native-queued-edit"),
        drop: row("native-queued-drop"),
        up: row("native-queued-up"),
        down: row("native-queued-down"),
    }
}

#[cfg(test)]
impl NativeSessions {
    /// Sessions whose placeholder says `takes` after a suggestion, one of them with the suggestion
    /// of the composer in `suggested`.
    pub(in crate::app) fn saying(takes: &str, suggested: Option<(BufferId, &str)>) -> Self {
        let mut natives = Self {
            placeholder: Some(Placeholder {
                takes: takes.to_owned(),
                cycles: " (S-TAB to cycle)".to_owned(),
                keys: SendKeys::default(),
                compose: Some("i".to_owned()),
                queue: QueueKeys::shipped(),
            }),
            ..Self::default()
        };
        if let Some((composer, text)) = suggested {
            let mut native = super::super::markdown::tests::native(composer);
            native.composing.buffer = Some(composer);
            native.composing.suggestion = Some(text.to_owned());
            natives.map.insert(1, native);
        }
        natives
    }
}

#[cfg(test)]
mod tests {
    use oso_core::keymap::Keymap;

    use super::{Driver, NativeSessions, queue_keys, texts};
    use crate::dispatch::Dispatcher;
    use crate::sessions::native::render::QueueKeys;

    /// A session's composer says whom it writes to, whatever ran before it.
    #[test]
    fn a_composer_names_who_its_session_runs_on() {
        let composer = oso_core::editor::Editor::default().window().buffer();
        let mut natives = NativeSessions::saying("", Some((composer, "")));
        assert_eq!(natives.writes_to(composer), "Write to Claude");
        natives.map.get_mut(&1).unwrap().driver = Driver::Opencode;
        assert_eq!(natives.writes_to(composer), "Write to opencode");
    }

    #[test]
    fn the_placeholder_names_the_keys_as_bound() {
        let keys = texts(&Dispatcher::new()).keys;
        assert_eq!(keys.send.as_deref(), Some("C-c C-c"));
        assert_eq!(texts(&Dispatcher::new()).takes, "   (C-c C-s takes it)");
        assert_eq!(texts(&Dispatcher::new()).cycles, " (S-TAB to cycle)");
    }

    #[test]
    fn the_users_shorter_key_is_named() {
        let mut dispatcher = Dispatcher::new();
        let keymap = Keymap::from_table(
            &crate::commands::registry(),
            &[
                ("C-RET", "native-composer-send"),
                ("M-RET", "native-session-take-suggestion"),
            ],
        );
        dispatcher.set_user_keymap(keymap.unwrap());
        let texts = texts(&dispatcher);
        assert_eq!(texts.keys.send.as_deref(), Some("C-RET"));
        assert_eq!(texts.takes, "   (M-RET takes it)");
    }

    /// With `[sessions] ret_sends`, what names the send key names `RET` (ADR 0340).
    #[test]
    fn ret_is_named_while_it_sends() {
        let mut dispatcher = Dispatcher::new();
        dispatcher.set_ret_sends(true);
        assert_eq!(texts(&dispatcher).keys.send.as_deref(), Some("RET"));
        assert_eq!(queue_keys(&dispatcher).send.as_deref(), Some("RET"));
        dispatcher.set_ret_sends(false);
        assert_eq!(texts(&dispatcher).keys.send.as_deref(), Some("C-c C-c"));
    }

    #[test]
    fn a_queues_heading_names_its_keys_as_bound() {
        assert_eq!(queue_keys(&Dispatcher::new()), QueueKeys::shipped());
        let mut dispatcher = Dispatcher::new();
        let keymap = Keymap::from_table(
            &crate::commands::registry(),
            &[("C-q", "native-session-queue")],
        );
        dispatcher.set_user_keymap(keymap.unwrap());
        assert_eq!(queue_keys(&dispatcher).go.as_deref(), Some("C-q"));
    }
}
