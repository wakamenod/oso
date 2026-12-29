//! A request of opencode's denied with words (ADR 0341, step 6.7): its answer has no place for them.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - It is rejected, which ends the turn, and the words go as the person's next message, before what
//!   is queued. Its row says so only once they are queued.
//! - They go whole, as a message of their own, and as words: never as a command. Those the queue does
//!   not take go to the kill ring, and the call is denied all the same.

use std::borrow::Cow;

use super::answer::{Answer, BY_THE_PERSON, By};
use crate::app::App;
use crate::sessions::driver::Driver;
use crate::sessions::worker::SessionKey;

/// On the row of a call denied with words.
const WORDS_SENT: &str = "Denied; your words were sent as the next message.";

/// Goes before words that begin as a command, so that opencode reads them as words.
const NO: &str = "No: ";

impl App {
    /// The person denied native session `key`'s request with `words`, if it is on opencode, whose
    /// answer has no place for them: it is rejected, and they go as the next message, before what is
    /// queued. Whether it is on opencode.
    pub(super) fn denied_on_opencode(&mut self, key: SessionKey, words: &str) -> bool {
        let native = self.hosting.natives.map.get(&key);
        if native.is_none_or(|native| native.opencode.is_none()) {
            return false;
        }
        // Queued first: the turn may be over as soon as the request is rejected.
        let queued = self.queue_ahead(key, as_words(words).into_owned());
        let row = match queued {
            Ok(()) => WORDS_SENT,
            Err(_) => BY_THE_PERSON,
        };
        if let (Ok(()), Some(watch)) = (
            queued,
            (self.hosting.natives.map.get_mut(&key)).and_then(|native| native.opencode.as_mut()),
        ) {
            watch.turning.goes_on_with_words();
        }
        let denied = Answer::Deny(String::new(), row.to_owned(), By::Person);
        self.answer_request(key, denied);
        match queued {
            // It goes on with them.
            Ok(()) => self.denied_plainly(key, false),
            Err(why) => self.keep_words(why, words),
        }
        true
    }
}

/// `words` as a message that is no command: with [`NO`] before those opencode would run as one.
fn as_words(words: &str) -> Cow<'_, str> {
    match Driver::Opencode.reads_command(words) {
        true => Cow::Owned(format!("{NO}{words}")),
        false => Cow::Borrowed(words),
    }
}

#[cfg(test)]
mod tests {
    use super::{Driver, as_words};
    use crate::sessions::native::queue::{MAX_MESSAGE, Queue, Refusal, Sent};

    /// Far over what a note in an answer may hold, with its lines; or refused, and never cut.
    #[test]
    fn words_go_whole_or_not_at_all() {
        let long = format!("not this\n{}", "é".repeat(20_000));
        let mut queue = Queue::default();
        assert_eq!(
            queue.ahead(as_words(&long).into_owned().into()),
            Sent::Ahead(1)
        );
        assert_eq!(queue.waiting().next().unwrap().message.text, long);

        let over = "x".repeat(MAX_MESSAGE + 1);
        let refused = Sent::Refused(Refusal::TooLong);
        assert_eq!(queue.ahead(as_words(&over).into_owned().into()), refused);
        assert_eq!(queue.waiting().len(), 1);
    }

    /// A space before them does not help, as opencode takes it off.
    #[test]
    fn words_are_never_a_command() {
        for before in ["", " ", "\t", "\n", "\u{a0}", "\u{feff}", "\n\u{3000}"] {
            let words = format!("{before}/init is not it");
            assert_eq!(as_words(&words), format!("No: {words}"));
            assert!(!Driver::Opencode.reads_command(&as_words(&words)));
        }
        for words in [
            "!rm",
            "#1 is wrong",
            "use ls, not /bin/ls",
            "not this\n/init",
            "/",
        ] {
            assert_eq!(as_words(words), words);
        }
    }
}
