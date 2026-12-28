//! A session on opencode set to another model or effort from its composer, or to its next agent, and what of its slash commands
//! is not sent (ADR 0341, steps 8.1 and 8.2). The rules and the words are `sessions::native::options`'.
//!
//! Must not depend on: key presses, how a frame is drawn, or opencode's lines.
//!
//! - A `/model` or an `/effort` is caught before the queue, as `/btw` is: it is set at once, a turn under
//!   way or not, and never becomes a message.
//! - The session's driver decides, not whether it runs: one that is stopped, or still to be taken over, is told so.
//! - Whatever keeps a change from being asked leaves the text in the composer. It is not kept to be asked later.

use crate::app::App;
use crate::sessions::driver::Driver;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::options::Of;
use crate::sessions::native::options::{Offered, Unsent, name, typed};
use crate::sessions::native::queue::Message;
use crate::sessions::stream::NotSent;
use crate::sessions::worker::SessionKey;

impl App {
    /// Sets native session `key` as `text`, its composer's, asks. Whether it is a `/model` or an `/effort`
    /// of a session on opencode, which is then never sent.
    pub(in crate::app::sessions::hosting::native) fn set_from_composer(
        &mut self,
        key: SessionKey,
        message: &Message,
    ) -> bool {
        let on_opencode = self.hosting.natives.driver(key) == Some(Driver::Opencode);
        let Some(typed) = typed(message).filter(|_| on_opencode) else {
            return false;
        };
        let native = self.hosting.natives.map.get(&key);
        // The text belongs to a message in the queue.
        if native.is_some_and(|native| native.composing.queue().editing().is_some()) {
            let of = name(typed.of);
            self.editor.message(format!(
                "A /{of} is not queued: send it from the composer once this edit is over"
            ));
            return true;
        }
        match self.set_on_opencode(key, typed.of, |offered| offered.wanted(typed)) {
            Ok(()) => self.sent_from_composer(key, message.typed()),
            Err(why) => self.editor.message(why),
        }
        true
    }

    /// Sets session `key`, on opencode, to its next agent. What is asked shows once opencode answers.
    pub(in crate::app::sessions::hosting::native) fn next_agent(&mut self, key: SessionKey) {
        if let Err(why) = self.set_on_opencode(key, Of::Agent, Offered::next_agent) {
            self.editor.message(why);
        }
    }

    /// Asks that session `key` has `setting` as `wanted` says; else why not.
    fn set_on_opencode(
        &mut self,
        key: SessionKey,
        setting: Of,
        wanted: impl FnOnce(&Offered) -> Result<String, String>,
    ) -> Result<(), String> {
        let of = name(setting);
        let gone = || format!("The session does not run: resume it to change the {of}");
        let awaited = self.native_awaited(key);
        let native = self.hosting.natives.map.get_mut(&key).ok_or_else(gone)?;
        // The oso before left it running, and it is still to be found or taken over. One taken over runs here,
        // though it is awaited until that oso has gone.
        let awaited = awaited && native.stream.is_none();
        let watch = native.opencode.as_mut();
        if awaited || watch.as_ref().is_some_and(|watch| watch.starts()) {
            return Err(format!(
                "The session is starting: the {of} can change once it runs"
            ));
        }
        let watch = watch.filter(|watch| !watch.ended).ok_or_else(gone)?;
        let stream = native.stream.as_ref().ok_or_else(gone)?;
        let value = wanted(&watch.offered)?;
        if stream.setting() {
            return Err("The last change is still being made".into());
        }
        match stream.set(setting, &value) {
            Ok(()) => {
                watch.offered.asked(setting);
                Ok(())
            }
            Err(NotSent::Full | NotSent::Unable) => {
                Err(format!("The {of} was not changed: try again"))
            }
            Err(NotSent::Closed) => Err(gone()),
        }
    }

    /// What `events` of native session `key` say it can be set to, and of a change that is over.
    pub(super) fn options_heard(&mut self, key: SessionKey, events: &[Event]) {
        let native = self.hosting.natives.map.get_mut(&key);
        let Some(watch) = native.and_then(|native| native.opencode.as_mut()) else {
            return;
        };
        let said = events
            .iter()
            .filter_map(|event| watch.offered.event(event))
            .last();
        if let Some(said) = said {
            self.editor.message(said);
        }
    }

    /// Whether `text` is not sent to native session `key`, as it names a command that would leave the
    /// conversation oso follows, or that its agent does not have: the person is told.
    pub(in crate::app::sessions::hosting::native) fn slash_refused(
        &mut self,
        key: SessionKey,
        text: &str,
    ) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        if native.driver == Driver::Claude {
            let refused = native.commands.refused(text);
            if let Some(why) = refused {
                self.editor.message(why);
            }
            return refused.is_some();
        }
        let none = Offered::default();
        let offered = (native.opencode.as_ref()).map_or(&none, |watch| &watch.offered);
        match offered.unsent(text) {
            None => return false,
            Some(Unsent::Unknown) => {
                (self.editor).message("opencode's commands are not known yet: nothing was sent");
            }
            Some(Unsent::Unlisted(word)) => {
                let new = self.dispatcher.where_is(&self.editor, "claude");
                self.editor.message(format!(
                    "opencode has no /{word}, so nothing was sent: {new} starts a new session"
                ));
            }
        }
        true
    }
}
