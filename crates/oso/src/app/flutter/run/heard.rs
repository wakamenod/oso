//! What a line of `flutter run --machine` says (ADR 0343, `flutter run`): the app started or
//! stopped, an answer, or text for its log, an error or not, cleaned as a shell command's output
//! is.
//!
//! Must not depend on: processes, threads or the editor; these are functions over text.
//!
//! - **The debugger's address never reaches the log:** its events are passed over, and in any text
//!   a loopback address loses all after its port, where the debugger's token is.
//! - A message oso does not know is passed over, never shown as it came.
//! - **An error** is what the tool marks as one, or what Flutter or Dart says of an exception that
//!   nothing caught, as a device's own log comes with no mark.

use std::borrow::Cow;

use regex::Regex;
use serde_json::{Value, json};

use super::super::wire::{self, Said, is_id};
use crate::app::shell_command::text::broken;
use crate::git::printable;
use crate::vcs::commit::{log_lines, log_rest};

/// What a line comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Heard {
    Nothing,
    /// The app of this id is on its way: it can be asked to stop by it, and if `reloads` its
    /// code can be reloaded. It runs in debug mode if `debug`, or the tool does not say in which.
    Begun {
        app: String,
        reloads: bool,
        debug: bool,
    },
    /// It runs.
    Started,
    /// Whole lines for the log.
    Text(String),
    /// Whole lines that are an error.
    Error(String),
    /// The answer to the request of this number: done, or why not, cleaned.
    Answer {
        id: u64,
        result: Result<(), String>,
    },
}

/// The most characters of why a reload failed, as said.
const MAX_WHY: usize = 200;
/// What a line says of an exception that nothing caught.
const EXCEPTIONS: [&str; 2] = ["EXCEPTION CAUGHT BY ", "Unhandled Exception:"];

/// Reads the lines of one run.
pub(super) struct Ear {
    /// A loopback address and what follows its port.
    address: Regex,
}

impl Ear {
    /// What a line says of a stream that holds `messages`, or words alone, as the tool's errors do.
    pub(super) fn hear_of(&self, messages: bool, line: &[u8]) -> Heard {
        if messages {
            self.hear(line)
        } else {
            Heard::Text(self.shown(line))
        }
    }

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
            Said::Answer { id, result } => Heard::Answer {
                id,
                result: (result.and_then(|result| outcome(&result)))
                    .map_err(|why| self.without_tokens(&why).into_owned()),
            },
            // One shaped as a message is one that oso does not know.
            Said::Words if is_message(line) => Heard::Nothing,
            Said::Words => Heard::Text(self.shown(line)),
        }
    }

    fn event(&self, name: &str, params: &Value) -> Heard {
        let word = |key: &str| params[key].as_str().unwrap_or_default();
        match name {
            "app.start" if is_id(word("appId")) => Heard::Begun {
                app: word("appId").to_owned(),
                reloads: params["supportsRestart"] != json!(false),
                debug: params["mode"].as_str().is_none_or(|mode| mode == "debug"),
            },
            "app.started" => Heard::Started,
            "app.log" => {
                let failed = params["error"] == json!(true)
                    || EXCEPTIONS.iter().any(|said| word("log").contains(said));
                self.both(word("log"), word("stackTrace"), failed)
            }
            "app.progress" => self.text(word("message")),
            "app.stop" => self.text(word("error")).into_error(),
            "daemon.logMessage" => {
                let failed = word("level") == "error";
                self.both(word("message"), word("stackTrace"), failed)
            }
            _ => Heard::Nothing,
        }
    }

    fn both(&self, message: &str, trace: &str, failed: bool) -> Heard {
        let heard = match (message.is_empty(), trace.is_empty()) {
            (_, true) => self.text(message),
            (true, false) => self.text(trace),
            (false, false) => self.text(&format!("{message}\n{trace}")),
        };
        if failed { heard.into_error() } else { heard }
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

impl Heard {
    /// The same, text being an error.
    fn into_error(self) -> Self {
        match self {
            Self::Text(text) => Self::Error(text),
            other => other,
        }
    }
}

/// What the answer to a reload comes to: `code` 0 is done, and an answer with none is too.
fn outcome(result: &Value) -> Result<(), String> {
    if result["code"].as_i64().unwrap_or(0) == 0 {
        return Ok(());
    }
    let why = wire::first_line(result["message"].as_str().unwrap_or_default())
        .unwrap_or("Flutter's tool does not say why");
    Err(printable(why, MAX_WHY))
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

    fn failed(text: &str) -> Heard {
        Heard::Error(text.to_owned())
    }

    fn said(text: &str) -> Heard {
        Heard::Text(text.to_owned())
    }

    #[test]
    fn an_app_begins_starts_and_writes() {
        let id = json!({"appId": "a-1", "deviceId": "macos"});
        let begun = |reloads, debug| Heard::Begun {
            app: "a-1".into(),
            reloads,
            debug,
        };
        assert_eq!(heard("app.start", &id), begun(true, true));
        let fixed = json!({"appId": "a-1", "supportsRestart": false});
        assert_eq!(heard("app.start", &fixed), begun(false, true));
        for (mode, debug) in [("debug", true), ("profile", false), ("release", false)] {
            let told = json!({"appId": "a-1", "supportsRestart": true, "mode": mode});
            assert_eq!(heard("app.start", &told), begun(true, debug), "{mode}");
        }
        assert_eq!(heard("app.started", &id), Heard::Started);
        // An id that is no plain one is not one to ask by.
        assert_eq!(heard("app.start", &json!({"appId": "-x"})), Heard::Nothing);
        let log =
            json!({"log": "one\r\n\u{1b}[31mtwo\u{202e}", "error": true, "stackTrace": "#0 f"});
        assert_eq!(heard("app.log", &log), failed("one\ntwo\n#0 f\n"));
        let progress = |message: Value| heard("app.progress", &json!({"message": message}));
        assert_eq!(progress(json!("Launching…")), said("Launching…\n"));
        assert_eq!(progress(json!(null)), Heard::Nothing);
        assert_eq!(heard("app.stop", &json!({"appId": "a-1"})), Heard::Nothing);
        assert_eq!(
            heard("app.stop", &json!({"error": "lost"})),
            failed("lost\n")
        );
        assert_eq!(
            hear(b"Resolving dependencies..."),
            said("Resolving dependencies...\n")
        );
        assert_eq!(hear(b""), said("\n"));
    }

    #[test]
    fn an_answer_says_done_or_why_not() {
        let answered = |line: &[u8]| match hear(line) {
            Heard::Answer { id: 7, result } => result,
            other => panic!("{other:?}"),
        };
        let why = |why: &str| Err(why.to_owned());
        assert_eq!(
            answered(br#"[{"id":7,"error":"no such app"}]"#),
            why("no such app")
        );
        // As a real tool refused a reload: only its first line is said, with no `\u{a}`.
        assert_eq!(
            answered(br#"[{"id":7,"error":"\n Failed to create a directory.\nPlease check"}]"#),
            why("Failed to create a directory.")
        );
        assert_eq!(answered(br#"[{"id":7,"result":true}]"#), Ok(()));
        let result =
            |result: Value| answered(json!([{"id": 7, "result": result}]).to_string().as_bytes());
        assert_eq!(result(json!({"code": 0, "message": "Reloaded"})), Ok(()));
        let failed = json!({"code": 1, "message": "lost http://127.0.0.1:5/tOkEn=/\nmore"});
        assert_eq!(result(failed), why("lost http://127.0.0.1:5"));
        assert_eq!(
            result(json!({"code": 1})),
            why("Flutter's tool does not say why")
        );
    }

    #[test]
    fn an_exception_nothing_caught_is_an_error_with_no_mark() {
        let log = |text: &str| heard("app.log", &json!({ "log": text }));
        let caught = "flutter: ══╡ EXCEPTION CAUGHT BY WIDGETS LIBRARY ╞══";
        assert_eq!(log(caught), failed(&format!("{caught}\n")));
        let unhandled = "[ERROR:x.cc(1)] Unhandled Exception: Bad state";
        assert_eq!(log(unhandled), failed(&format!("{unhandled}\n")));
        assert_eq!(log("an exception"), said("an exception\n"));
        let told = |level: &str| {
            heard(
                "daemon.logMessage",
                &json!({"level": level, "message": "m"}),
            )
        };
        assert_eq!(told("error"), failed("m\n"));
        assert_eq!(told("warning"), said("m\n"));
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
