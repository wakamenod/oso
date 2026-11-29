//! TypeWhisper's API as oso calls it (ADR 0175): the calls, what an answer means, and the
//! [`TypeWhisper`] seam a dictation's thread makes them through, which [`Curl`] fills with
//! `crate::loopback`'s transport, through `/usr/bin/curl` or the person's `[dictation] curl`
//! (ADR 0191).
//!
//! Must not depend on: `app` or the state of a dictation; this makes one call and says what came
//! back.
//!
//! - Each call is a [`loopback::Call`], so the transport's rules hold: the host is `127.0.0.1`,
//!   only the port and the token come from the discovery file, and they reach curl on its
//!   standard input only.
//! - What TypeWhisper says in an error is cut and cleaned before the echo area shows it.

use std::time::Duration;

use serde_json::{Value, json};

use super::discovery::Discovery;
use crate::loopback::{self, Answer, Curl, Failure, Method, cleaned};

/// The dictionary's paths.
const TERMS: &str = "/v1/dictionary/terms";
const CORRECTIONS: &str = "/v1/dictionary/corrections";

/// A dictation's id, as TypeWhisper gave it: a UUID, checked to be one, so that it can go in
/// an address as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictationId(String);

impl DictationId {
    /// `text` as an id, if it is a UUID in its usual form.
    pub fn of(text: &str) -> Option<Self> {
        is_uuid(text).then(|| Self(text.to_owned()))
    }
}

/// Whether `text` is a UUID in its usual form: 32 hexadecimal digits in groups of 8, 4, 4, 4
/// and 12, joined by hyphens.
pub fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A call to TypeWhisper's API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// `POST /v1/dictation/start`, in the workflow named, if any (a UUID, checked).
    Start { workflow: Option<String> },
    /// `POST /v1/dictation/stop`.
    Stop,
    /// `GET /v1/dictation/transcription?id=ID`: where the dictation is, and its text once it is
    /// done.
    Transcription(DictationId),
    /// `GET /v1/dictionary/terms`: the person's terms, for a fix (step 2) and a pass (step 4).
    Terms,
    /// `GET /v1/dictionary/corrections`: the person's corrections, for a fix.
    Corrections,
    /// `PUT /v1/dictionary/terms`: adds a term (step 4).
    PutTerm(String),
    /// `DELETE /v1/dictionary/terms`: removes a term.
    DeleteTerm(String),
    /// `PUT /v1/dictionary/corrections`: adds a correction that matches case.
    PutCorrection {
        original: String,
        replacement: String,
    },
    /// `DELETE /v1/dictionary/corrections`: removes the correction of an original.
    DeleteCorrection(String),
}

impl Call {
    /// The call as the loopback makes it: its method, path, query and body; none only if a
    /// path below were not one the loopback takes, which a test rules out.
    pub fn request(&self) -> Option<loopback::Call> {
        let call = |method, path: &str| loopback::Call::new(method, path, self.limit());
        Some(match self {
            Self::Start { workflow } => {
                let start = call(Method::Post, "/v1/dictation/start")?;
                match workflow.as_deref().filter(|workflow| is_uuid(workflow)) {
                    Some(workflow) => start.json(&json!({ "workflow_id": workflow })),
                    None => start,
                }
            }
            Self::Stop => call(Method::Post, "/v1/dictation/stop")?,
            Self::Transcription(DictationId(id)) => {
                call(Method::Get, "/v1/dictation/transcription")?.query("id", id)
            }
            Self::Terms => call(Method::Get, TERMS)?,
            Self::Corrections => call(Method::Get, CORRECTIONS)?,
            Self::PutTerm(term) => {
                call(Method::Put, TERMS)?.json(&json!({ "terms": [term], "replace": false }))
            }
            Self::DeleteTerm(term) => call(Method::Delete, TERMS)?.json(&json!({ "term": term })),
            Self::PutCorrection {
                original,
                replacement,
            } => call(Method::Put, CORRECTIONS)?.json(&json!({
                "original": original,
                "replacement": replacement,
                "caseSensitive": true,
            })),
            Self::DeleteCorrection(original) => {
                call(Method::Delete, CORRECTIONS)?.json(&json!({ "original": original }))
            }
        })
    }

    /// How long it may take: a start waits for the microphone to be ready.
    pub fn limit(&self) -> Duration {
        match self {
            Self::Start { .. } => Duration::from_secs(10),
            Self::Stop
            | Self::Transcription(_)
            | Self::Terms
            | Self::Corrections
            | Self::PutTerm(_)
            | Self::DeleteTerm(_)
            | Self::PutCorrection { .. }
            | Self::DeleteCorrection(_) => Duration::from_secs(3),
        }
    }
}

/// What TypeWhisper's error `body` says, `{"error": {"message": ...}}`, [`cleaned`] and cut
/// for the echo area, or nothing.
pub fn said(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    cleaned(value.get("error")?.get("message")?.as_str()?)
}

/// Makes calls to TypeWhisper. The dictation's thread holds one; the tests give it a fake.
pub trait TypeWhisper: Send {
    /// Makes `call` to the server `discovery` names, and waits for its answer, within the
    /// call's limit.
    ///
    /// # Errors
    ///
    /// Why no answer came.
    fn call(&mut self, discovery: &Discovery, call: &Call) -> Result<Answer, Failure>;

    /// Starts `call` and does not wait for it, as oso exits: it goes on once oso has gone.
    fn call_and_go(&mut self, discovery: &Discovery, call: &Call);
}

impl TypeWhisper for Curl {
    fn call(&mut self, discovery: &Discovery, call: &Call) -> Result<Answer, Failure> {
        let Some(request) = call.request() else {
            return Err(Failure::Curl("a call oso does not make".to_owned()));
        };
        let bearer = Some(&discovery.token);
        loopback::Transport::call(self, discovery.port, bearer, &request)
    }

    fn call_and_go(&mut self, discovery: &Discovery, call: &Call) {
        if let Some(request) = call.request() {
            let bearer = Some(&discovery.token);
            loopback::Transport::call_and_go(self, discovery.port, bearer, &request);
        }
    }
}

/// curl at `path`, the person's `[dictation] curl` or `/usr/bin/curl`.
///
/// # Errors
///
/// When it is not an absolute path to an executable file.
pub fn curl_at(path: &std::path::Path) -> Result<Curl, String> {
    Curl::at(path, "[dictation] curl")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictation::discovery;

    const TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";
    const ID: &str = "0F3C2B1A-1234-4ABC-9DEF-0123456789AB";

    fn found() -> Discovery {
        let file = format!(r#"{{"port": 8978, "token": "{TOKEN}", "version": 1}}"#);
        discovery::parse(file.as_bytes()).unwrap()
    }

    /// curl's configuration for `call`, as the transport writes it.
    fn config(call: &Call) -> String {
        let found = found();
        let request = call
            .request()
            .expect("every call's path is one the loopback takes");
        loopback::config(found.port, Some(&found.token), &request)
    }

    /// Every call, one of each.
    fn every_call() -> Vec<Call> {
        vec![
            Call::Start { workflow: None },
            Call::Start {
                workflow: Some(ID.to_owned()),
            },
            Call::Stop,
            Call::Transcription(DictationId::of(ID).unwrap()),
            Call::Terms,
            Call::Corrections,
            Call::PutTerm("oso".into()),
            Call::DeleteTerm("oso".into()),
            Call::PutCorrection {
                original: "a".into(),
                replacement: "b".into(),
            },
            Call::DeleteCorrection("a".into()),
        ]
    }

    #[test]
    fn every_call_goes_to_the_loopback_with_the_token_and_no_proxy() {
        for call in every_call() {
            let config = config(&call);
            for line in [
                "noproxy = \"*\"",
                "proto = \"=http\"",
                "max-redirs = 0",
                "max-filesize = 1048576",
                &format!("header = \"Authorization: Bearer {TOKEN}\""),
            ] {
                assert!(config.lines().any(|l| l == line), "{line} in\n{config}");
            }
            assert!(
                config.contains("url = \"http://127.0.0.1:8978/v1/"),
                "{config}"
            );
        }
    }

    #[test]
    fn a_start_is_a_post_with_a_long_limit() {
        let config = config(&Call::Start { workflow: None });
        for line in [
            "url = \"http://127.0.0.1:8978/v1/dictation/start\"",
            "request = \"POST\"",
            "max-time = 10",
        ] {
            assert!(config.lines().any(|l| l == line), "{line} in\n{config}");
        }
        assert!(!config.contains("data"), "no body without a workflow");
        let config = super::tests::config(&Call::Stop);
        assert!(config.contains("url = \"http://127.0.0.1:8978/v1/dictation/stop\""));
        assert!(config.contains("request = \"POST\""));
        assert!(config.contains("max-time = 3"));
    }

    #[test]
    fn a_workflow_goes_in_the_body_only_as_a_uuid() {
        let call = Call::Start {
            workflow: Some(ID.to_owned()),
        };
        let config = config(&call);
        assert!(config.contains(&format!(
            "data-binary = \"{{\\\"workflow_id\\\":\\\"{ID}\\\"}}\""
        )));
        assert!(config.contains("Content-Type: application/json"));
        let forged = Call::Start {
            workflow: Some("x\"\nurl = \"http://elsewhere/".to_owned()),
        };
        let forged = super::tests::config(&forged);
        assert!(!forged.contains("elsewhere"));
        assert!(!forged.contains("data"));
    }

    #[test]
    fn a_transcription_names_its_id_and_has_a_short_limit() {
        let id = DictationId::of(ID).unwrap();
        let config = config(&Call::Transcription(id));
        assert!(config.contains(&format!(
            "url = \"http://127.0.0.1:8978/v1/dictation/transcription?id={ID}\""
        )));
        assert!(config.contains("request = \"GET\""));
        assert!(config.contains("max-time = 3"));
        assert_eq!(DictationId::of("../x"), None);
        assert_eq!(DictationId::of(&ID.replace('-', "")), None);
        assert_eq!(DictationId::of(&format!("{ID}&x=1")), None);
    }

    #[test]
    fn the_dictionarys_reads_are_gets_with_a_short_limit() {
        for (call, path) in [
            (Call::Terms, "/v1/dictionary/terms"),
            (Call::Corrections, "/v1/dictionary/corrections"),
        ] {
            let config = config(&call);
            assert!(config.contains(&format!("url = \"http://127.0.0.1:8978{path}\"")));
            assert!(config.contains("request = \"GET\""));
            assert!(config.contains("max-time = 3"));
            assert!(!config.contains("data"));
        }
    }

    #[test]
    fn the_dictionarys_changes_carry_their_words_in_an_escaped_json_body() {
        let wrong = "a\"\nurl = \"http://elsewhere/\\";
        let call = Call::PutCorrection {
            original: wrong.to_owned(),
            replacement: "ビート".to_owned(),
        };
        let config = config(&call);
        assert!(config.contains("url = \"http://127.0.0.1:8978/v1/dictionary/corrections\""));
        assert!(config.contains("request = \"PUT\""));
        assert_eq!(config.lines().filter(|l| l.starts_with("url")).count(), 1);
        let body = config
            .lines()
            .find_map(|line| line.strip_prefix("data-binary = \"")?.strip_suffix('"'))
            .unwrap();
        assert!(body.starts_with('{'), "never a file's name to curl");
        // As curl reads it: a backslash and what follows it are one character.
        let mut read = String::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            read.push(if c == '\\' { chars.next().unwrap() } else { c });
        }
        assert_eq!(
            serde_json::from_str::<Value>(&read).unwrap(),
            json!({"original": wrong, "replacement": "ビート", "caseSensitive": true})
        );
        for (call, method, path, sent) in [
            (
                Call::PutTerm("oso".into()),
                "PUT",
                TERMS,
                r#"{\"replace\":false,\"terms\":[\"oso\"]}"#,
            ),
            (
                Call::DeleteTerm("oso".into()),
                "DELETE",
                TERMS,
                r#"{\"term\":\"oso\"}"#,
            ),
            (
                Call::DeleteCorrection("x".into()),
                "DELETE",
                CORRECTIONS,
                r#"{\"original\":\"x\"}"#,
            ),
        ] {
            let config = super::tests::config(&call);
            assert!(config.contains(&format!("url = \"http://127.0.0.1:8978{path}\"")));
            assert!(config.contains(&format!("request = \"{method}\"")));
            assert!(config.contains("max-time = 3"));
            assert!(
                config.contains(&format!("data-binary = \"{sent}\"\n")),
                "{config}"
            );
        }
    }

    #[test]
    fn what_typewhisper_says_is_cleaned_and_cut() {
        let body =
            br#"{"error": {"code": "conflict", "message": "Dictation\u001b[31m is not idle"}}"#;
        assert_eq!(said(body).as_deref(), Some("Dictation [31m is not idle"));
        let long = format!(r#"{{"error": {{"message": "{}"}}}}"#, "x".repeat(500));
        assert_eq!(said(long.as_bytes()), cleaned(&"x".repeat(500)));
        assert_eq!(said(long.as_bytes()).unwrap().chars().count(), 120);
        assert_eq!(said(b"{}"), None);
        assert_eq!(said(b"not json"), None);
    }

    #[test]
    fn curl_at_a_path_that_is_not_one_names_dictations_setting() {
        let Err(e) = curl_at(std::path::Path::new("/no/such/curl")) else {
            panic!("taken");
        };
        assert_eq!(
            e,
            "curl is not an executable file at [dictation] curl's path"
        );
    }
}
