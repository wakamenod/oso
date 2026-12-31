//! A reload or a restart of a run's app (ADR 0343): what the tool is asked, one at a time, and its
//! answer told.
//!
//! Must not depend on: the editor. The UI thread joins the saves that ask for one, and says how it
//! went.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Ran, Runner};
use crate::git::printable;

/// The most characters said of code that does not compile.
const MAX_SAID: usize = 200;

/// What is asked of a run's app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reload {
    /// To take its code as it is on disk, by the person's command.
    ByHand,
    /// The same, after the person's save.
    Saved,
    /// To start afresh with that code.
    Restart,
}

impl Reload {
    /// The request's parameters, for the app of the id `app`.
    fn params(self, app: Option<&str>) -> Value {
        let full = self == Self::Restart;
        if self == Self::Saved {
            return json!({
                "appId": app, "fullRestart": full, "pause": false, "reason": "save", "debounce": true,
            });
        }
        json!({ "appId": app, "fullRestart": full, "pause": false, "reason": "manual" })
    }
}

/// A reload or a restart not answered yet, by its request's number.
pub(super) struct Reloading {
    pub(super) id: u64,
    pub(super) what: Reload,
    pub(super) asked: Instant,
    /// The first error in the code that the tool wrote since, as [`in_code`] says it.
    pub(super) in_code: Option<String>,
}

impl Reloading {
    /// The tool wrote `text`, whole lines.
    pub(super) fn wrote(&mut self, text: &str) {
        if self.in_code.is_none() {
            self.in_code = text.lines().find_map(in_code);
        }
    }
}

/// `lib/main.dart:77:15: Expected an identifier`, of the compiler's line `lib/main.dart:77:15: Error: Expected an
/// identifier`. The tool's own answer says only that the files did not reach the device.
fn in_code(line: &str) -> Option<String> {
    let (place, error) = line.split_once(": Error: ")?;
    let mut parts = place.rsplitn(3, ':');
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let numbers = parts.next().is_some_and(is_number) && parts.next().is_some_and(is_number);
    let named = parts.next().is_some_and(|path| path.ends_with(".dart"));
    (numbers && named).then(|| printable(&format!("{place}: {error}"), MAX_SAID))
}

impl Runner<'_> {
    /// Asks the tool for `what`, unless the app ends or one is not answered yet.
    pub(super) fn reload(&mut self, what: Reload) {
        if self.stopping.is_some() || self.reloading.is_some() {
            return;
        }
        let asked = Instant::now();
        let params = what.params(self.app.as_deref());
        let refused = if !self.started {
            "it does not run yet"
        } else if !self.reloads {
            "this device takes no new code"
        } else if let Some(id) = self.ask("app.restart", params) {
            self.reloading = Some(Reloading {
                id,
                what,
                asked,
                in_code: None,
            });
            return;
        } else {
            "Flutter's tool takes no more requests"
        };
        self.reloaded(what, Err(refused.to_owned()), Duration::ZERO);
    }

    pub(super) fn reloaded(&mut self, what: Reload, result: Result<(), String>, took: Duration) {
        // What the tool said on the way goes first.
        self.hand_on(true);
        (self.tell)(Ran::Reloaded { what, result, took });
    }
}

#[cfg(test)]
mod tests {
    use super::in_code;

    #[test]
    fn an_error_in_the_code_is_said_with_its_place() {
        // As Flutter 3.47.2 wrote it.
        let said = in_code("lib/main.dart:77:15: Error: Expected an identifier, but got ';'.");
        assert_eq!(
            said.as_deref(),
            Some("lib/main.dart:77:15: Expected an identifier, but got ';'.")
        );
        for other in [
            "Try inserting an identifier before ';'.",
            "Error: made up (package:app/main.dart:2:3)",
            "lib/main.dart:77: Error: no column",
            "lib/main.dart:77:x: Error: no number",
            "lib/notes.txt:1:1: Error: no code",
            "lib/main.dart:77:15: Warning: Error: a warning",
        ] {
            assert_eq!(in_code(other), None, "{other}");
        }
    }
}
