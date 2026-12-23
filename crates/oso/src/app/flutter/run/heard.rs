//! What a line of `flutter run --machine` says (ADR 0343, `flutter run`): the app started or
//! stopped, or text for its log, cleaned as a shell command's output is.
//!
//! Must not depend on: processes, threads or the editor; these are functions over text.
//!
//! - **The debugger's address never reaches the log:** its events are passed over, and in any text
//!   a loopback address loses all after its port, where the debugger's token is.
//! - A message oso does not know is passed over, never shown as it came.

use std::borrow::Cow;

use regex::Regex;
use serde_json::Value;

use super::super::wire::{self, Said, is_id};
use crate::app::shell_command::text::broken;
use crate::vcs::commit::{log_lines, log_rest};

/// What a line comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Heard {
    Nothing,
    /// The app of this id is on its way: it can be asked to stop by it.
    Begun(String),
    /// It runs.
    Started,
    /// Whole lines for the log.
    Text(String),
}

/// Reads the lines of one run.
pub(super) struct Ear {
    /// A loopback address and what follows its port.
    address: Regex,
}

impl Ear {
    /// # Errors
    ///
    /// Never, as a test makes one; if it were, the run would not start, rather than show a token.
    pub(super) fn new() -> Result<Self, String> {
        let address = Regex::new(ADDRESS).map_err(|e| e.to_string())?;
        Ok(Self { address })
    }

    /// What `line` of the tool's output says.
    pub(super) fn hear(&self, line: &[u8]) -> Heard {
        match wire::read(line) {
            Said::Event { name, params } => self.event(&name, &params),
            Said::Answer {
                result: Err(why), ..
            } => self.text(&why),
            Said::Answer { .. } => Heard::Nothing,
            // One shaped as a message is one that oso does not know.
            Said::Words if is_message(line) => Heard::Nothing,
            Said::Words => Heard::Text(self.shown(line)),
        }
    }

    fn event(&self, name: &str, params: &Value) -> Heard {
        let word = |key: &str| params[key].as_str().unwrap_or_default();
        match name {
            "app.start" if is_id(word("appId")) => Heard::Begun(word("appId").to_owned()),
            "app.started" => Heard::Started,
            "app.log" => self.both(word("log"), word("stackTrace")),
            "app.progress" => self.text(word("message")),
            "app.stop" => self.text(word("error")),
            "daemon.logMessage" => self.both(word("message"), word("stackTrace")),
            _ => Heard::Nothing,
        }
    }

    fn both(&self, message: &str, trace: &str) -> Heard {
        match (message.is_empty(), trace.is_empty()) {
            (_, true) => self.text(message),
            (true, false) => self.text(trace),
            (false, false) => self.text(&format!("{message}\n{trace}")),
        }
    }

    fn text(&self, words: &str) -> Heard {
        if words.is_empty() {
            return Heard::Nothing;
        }
        Heard::Text(self.shown(words.as_bytes()))
    }

    /// `bytes` as whole lines of the log.
    pub(super) fn shown(&self, bytes: &[u8]) -> String {
        let mut partial = Vec::new();
        let mut lines = log_lines(bytes, &mut partial);
        lines.push_str(&log_rest(&mut partial));
        if lines.is_empty() {
            // An empty line of the tool's own.
            lines.push('\n');
        }
        // Before a long line is broken, which could part an address from its token.
        broken(self.without_tokens(&lines).into_owned())
    }

    /// `text` with each loopback address cut after its port.
    fn without_tokens<'a>(&self, text: &'a str) -> Cow<'a, str> {
        self.address.replace_all(text, "$keep")
    }
}

fn is_message(line: &[u8]) -> bool {
    let line = line.trim_ascii();
    line.starts_with(b"[{") && line.ends_with(b"}]")
}

/// A loopback host, with a scheme or not and percent-encoded or not, its port, and what follows
/// up to a blank, a quote or a closing bracket.
const ADDRESS: &str = concat!(
    r"(?i)(?P<keep>(?:^|[^0-9a-z.\-]|%2f|%40)",
    r"(?:localhost|127(?:\.[0-9]{1,3}){3}|0\.0\.0\.0|(?:\[|%5b)(?:::|%3a%3a)1)",
    r"(?:\]|%5d)?(?::[0-9]{1,5})?)",
    r#"[/?\#%][^\s"'<>)\]}]*"#,
);

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn hear(line: &[u8]) -> Heard {
        Ear::new().unwrap().hear(line)
    }

    fn heard(event: &str, params: &Value) -> Heard {
        hear(
            json!([{ "event": event, "params": params }])
                .to_string()
                .as_bytes(),
        )
    }

    fn said(text: &str) -> Heard {
        Heard::Text(text.to_owned())
    }

    #[test]
    fn an_app_begins_starts_and_writes() {
        let id = json!({"appId": "a-1", "deviceId": "macos"});
        assert_eq!(heard("app.start", &id), Heard::Begun("a-1".into()));
        assert_eq!(heard("app.started", &id), Heard::Started);
        // An id that is no plain one is not one to ask by.
        assert_eq!(heard("app.start", &json!({"appId": "-x"})), Heard::Nothing);
        let log =
            json!({"log": "one\r\n\u{1b}[31mtwo\u{202e}", "error": true, "stackTrace": "#0 f"});
        assert_eq!(heard("app.log", &log), said("one\ntwo\n#0 f\n"));
        let progress = |message: Value| heard("app.progress", &json!({"message": message}));
        assert_eq!(progress(json!("Launching…")), said("Launching…\n"));
        assert_eq!(progress(json!(null)), Heard::Nothing);
        assert_eq!(heard("app.stop", &json!({"appId": "a-1"})), Heard::Nothing);
        assert_eq!(heard("app.stop", &json!({"error": "lost"})), said("lost\n"));
        assert_eq!(
            hear(b"Resolving dependencies..."),
            said("Resolving dependencies...\n")
        );
        assert_eq!(hear(b""), said("\n"));
        assert_eq!(
            hear(br#"[{"id":1,"error":"no such app"}]"#),
            said("no such app\n")
        );
    }

    #[test]
    fn the_debugger_s_address_is_never_text() {
        let address = "http://127.0.0.1:52345/tOkEn=/";
        for name in [
            "app.debugPort",
            "app.devTools",
            "app.dtd",
            "app.webLaunchUrl",
        ] {
            let params = json!({"wsUri": address, "uri": address, "url": address});
            assert_eq!(heard(name, &params), Heard::Nothing, "{name}");
        }
        // Nor a message oso does not know, a request of the tool's among them.
        let request = json!([{"id": 1, "method": "app.exposeUrl", "params": {"url": address}}]);
        assert_eq!(hear(request.to_string().as_bytes()), Heard::Nothing);
        let log = heard(
            "app.log",
            &json!({ "log": format!("listening on {address}") }),
        );
        assert_eq!(log, said("listening on http://127.0.0.1:52345\n"));
        let words = hear(format!("A debugger is at: {address}").as_bytes());
        assert_eq!(words, said("A debugger is at: http://127.0.0.1:52345\n"));
        // Nor where a colour splits it, nor in a line that is broken as too long.
        assert_eq!(
            hear(b"http://127.0.0.1:5\x1b[0m2/tOkEn"),
            said("http://127.0.0.1:52\n")
        );
        for before in [65_510, 65_520, 65_530, 65_540] {
            let Heard::Text(long) = hear(format!("{} {address}", "x".repeat(before)).as_bytes())
            else {
                panic!("text");
            };
            assert!(!long.contains("tOkEn"));
        }
    }

    #[test]
    fn a_loopback_address_keeps_its_host_and_port_only() {
        for (line, wanted) in [
            ("ws://localhost:1/tok/ws, then", "ws://localhost:1 then"),
            ("(http://[::1]:80/tok)", "(http://[::1]:80)"),
            ("127.0.0.1:9/tok", "127.0.0.1:9"),
            ("http://u:p@127.0.0.1:9/tok", "http://u:p@127.0.0.1:9"),
            (
                "http://127.0.0.1:9100?uri=http://127.0.0.1:52/tok",
                "http://127.0.0.1:9100",
            ),
            (
                "https://x.dev/?uri=http%3A%2F%2F127.0.0.1%3A52%2Ftok",
                "https://x.dev/?uri=http%3A%2F%2F127.0.0.1",
            ),
            (
                "https://x.dev/?uri=ws%3A%2F%2F%5B%3A%3A1%5D%3A52%2Ftok",
                "https://x.dev/?uri=ws%3A%2F%2F%5B%3A%3A1%5D",
            ),
            ("http://LOCALHOST:5/tok", "http://LOCALHOST:5"),
            (
                "http://127.0.0.1:5/a http://127.0.0.1:6/b",
                "http://127.0.0.1:5 http://127.0.0.1:6",
            ),
        ] {
            assert_eq!(Ear::new().unwrap().without_tokens(line), wanted, "{line}");
        }
        for line in [
            "https://example.com/a?b",
            "http://mylocalhost/a",
            "lib/main.dart:3:1",
            "http://127.0.0.1:52 ready",
            "http://localhost.example.com/a",
        ] {
            assert_eq!(Ear::new().unwrap().without_tokens(line), line);
        }
    }
}
