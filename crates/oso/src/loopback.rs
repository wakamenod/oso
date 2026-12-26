//! Calls to an HTTP service on this machine's loopback, as runs of curl started through
//! `oso-platform::process` (ADR 0191, from ADR 0175): the address and what a call carries, the
//! configuration curl reads it from, what an answer means, and the [`Transport`] that makes a
//! call. Dictation's TypeWhisper calls go through it, and enghi's will.
//!
//! Must not depend on: `app` or any feature; this makes one call and says what came back.
//!
//! - curl gets `-q --config -` and nothing else: the address, the headers, any token and the
//!   body are in the configuration on its standard input, never in an argument, which other
//!   users can read. `-q` first keeps it from reading a `.curlrc`.
//! - The host is `127.0.0.1`, fixed here; only the [`Port`] comes from a feature. No proxy, no
//!   protocol but `http`, no redirect, no globbing, HTTP/1.1, a time limit for each call and at
//!   most [`MAX_ANSWER`] bytes, with the status written after the body.
//! - A [`Call`]'s path is checked, and its query's names and values and a path's segments
//!   ([`encode_segment`]) are percent-encoded, so nothing a feature is given leaves its place
//!   in the address, nor the address's line in the configuration.
//! - A body is JSON oso wrote, its quotes and backslashes escaped again for curl. A
//!   configuration over a pipe's size is written from a thread of its own while the answer is
//!   read, so a large body blocks neither curl nor the caller; one over [`MAX_CONFIG`] is
//!   refused. Its limits come before the address, so a configuration cut short keeps them.
//! - curl gets no variable beyond `oso-platform::process`'s base set, no terminal, and a session
//!   of its own.
//! - What a service says is cut and cleaned ([`cleaned`]) before the echo area shows it.

use std::ffi::OsString;
use std::fmt;
use std::io::{Read, Write as _};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use oso_platform::process::{Child, Executable, Signal, Sink, Source, Spawn, spawn};
use serde_json::Value;

/// The most bytes of an answer read, curl's `max-filesize` for every call.
pub const MAX_ANSWER: usize = 1 << 20;

/// The most characters of what a service says that the echo area shows.
const MAX_SAID: usize = 120;

/// The longest bearer token taken.
const MAX_BEARER: usize = 1024;

/// The most bytes of curl's configuration written on the caller's thread: no pipe holds less,
/// so writing it does not wait for curl to read.
const PIPE_SIZE: usize = 4096;

/// The most bytes of curl's configuration: well below the 10 MiB curl takes on one line, past
/// which an older curl goes on without the line.
const MAX_CONFIG: usize = 4 << 20;

/// How long past a call's limit its answer is waited for, for a curl that does not keep its own.
#[cfg(not(test))]
const BACKSTOP: Duration = Duration::from_secs(2);
/// How long past a call's limit its answer is waited for in a test. No stand-in answers near
/// its limit, and a test of one that never reads waits all of it.
#[cfg(test)]
const BACKSTOP: Duration = Duration::from_millis(200);

/// curl's exit when it could not connect: nothing listens on the port.
const CANNOT_CONNECT: i32 = 7;
/// curl's exit when the call took longer than its limit.
const TIMED_OUT: i32 = 28;
/// curl's exits when the server closed the connection with no answer, or broke it off.
const NO_REPLY: [i32; 3] = [52, 55, 56];
/// curl's exit when the answer was larger than its limit.
const TOO_LARGE: i32 = 63;

/// A port on `127.0.0.1`, from 1 to 65535.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port(u16);

impl Port {
    /// `port`, unless it is 0.
    pub fn new(port: u16) -> Option<Self> {
        (port != 0).then_some(Self(port))
    }

    /// The port's number.
    pub fn get(self) -> u16 {
        self.0
    }
}

/// A bearer token a service takes. Its `Debug` gives nothing of it, and it has no `Display`:
/// it goes only into curl's configuration on curl's standard input.
#[derive(Clone, PartialEq, Eq)]
pub struct Bearer(String);

impl fmt::Debug for Bearer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Bearer(withheld)")
    }
}

impl Bearer {
    /// `text` as a token, if it is 1 to [`MAX_BEARER`] characters from
    /// `A-Z a-z 0-9 . _ ~ + / = -`, which go in curl's configuration with no quoting.
    pub fn of(text: &str) -> Option<Self> {
        let holds = (1..=MAX_BEARER).contains(&text.len())
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~+/=-".contains(&b));
        holds.then(|| Self(text.to_owned()))
    }

    /// The token, for the one line of curl's configuration that carries it.
    fn reveal(&self) -> &str {
        &self.0
    }
}

/// A call's HTTP method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

/// A call to a service on the loopback: its method, its path and query, already encoded, any
/// body, and how long it may take. Its `Debug` gives the method, the path and the limit, never
/// the query or the body, which carry the person's words.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    method: Method,
    path: String,
    query: String,
    body: Option<String>,
    limit: Duration,
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("method", &self.method)
            .field("path", &self.path)
            .field(
                "query",
                &format_args!("{} bytes withheld", self.query.len()),
            )
            .field(
                "body",
                &format_args!(
                    "{} bytes withheld",
                    self.body.as_ref().map_or(0, String::len)
                ),
            )
            .field("limit", &self.limit)
            .finish()
    }
}

impl Call {
    /// A call of `method` to `path`, within `limit`; none if `path` does not start with `/`, or
    /// holds anything but a path's own characters (letters, digits, `- . _ ~`, `! $ & ' ( ) *
    /// + , ; = : @`, `/` and `%` with two hexadecimal digits), or an empty, `.` or `..` segment.
    /// So no `?`, `#`, space, quote, backslash or control gets in; a segment made of what a
    /// service gave goes through [`encode_segment`] first.
    pub fn new(method: Method, path: &str, limit: Duration) -> Option<Self> {
        is_path(path).then(|| Self {
            method,
            path: path.to_owned(),
            query: String::new(),
            body: None,
            limit,
        })
    }

    /// The call with `name=value` added to its query, both percent-encoded.
    #[must_use]
    pub fn query(mut self, name: &str, value: &str) -> Self {
        self.query
            .push(if self.query.is_empty() { '?' } else { '&' });
        self.query.push_str(&encode(name));
        self.query.push('=');
        self.query.push_str(&encode(value));
        self
    }

    /// The call with `body` as its JSON body. JSON never starts with `@`, which would have curl
    /// read a file, and holds no line break, which serde writes as `\n`.
    #[must_use]
    pub fn json(mut self, body: &Value) -> Self {
        self.body = Some(body.to_string());
        self
    }
}

/// `segment` percent-encoded for a path, every byte but letters, digits and `- . _ ~` as `%XX`;
/// none if it is empty, `.` or `..`, which would not stay one segment of its own.
pub fn encode_segment(segment: &str) -> Option<String> {
    (!matches!(segment, "" | "." | "..")).then(|| encode(segment))
}

/// `text` percent-encoded: every byte but letters, digits and `- . _ ~` as `%XX`.
fn encode(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(text.len());
    for b in text.bytes() {
        if is_unreserved(b) {
            encoded.push(char::from(b));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(b >> 4)]));
            encoded.push(char::from(HEX[usize::from(b & 0xf)]));
        }
    }
    encoded
}

/// Whether `b` stands for itself anywhere in an address (RFC 3986's unreserved characters).
fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~".contains(&b)
}

/// Whether `path` is one [`Call::new`] takes: `/` alone, or `/`-led segments, none empty, `.`
/// or `..` (also as `%2e`), each of RFC 3986's path characters only, with `%` only before two
/// hexadecimal digits.
fn is_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    path == "/" || rest.split('/').all(is_segment)
}

/// Whether `segment` is one segment of a path [`is_path`] takes.
fn is_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    let mut at = 0;
    let mut dots = 0;
    let mut length = 0;
    while let Some(&b) = bytes.get(at) {
        if b == b'%' {
            let digits = bytes.get(at + 1..at + 3);
            if !digits.is_some_and(|d| d.iter().all(u8::is_ascii_hexdigit)) {
                return false;
            }
            if digits.is_some_and(|d| d.eq_ignore_ascii_case(b"2e")) {
                dots += 1;
            }
            at += 3;
        } else if is_unreserved(b) || b"!$&'()*+,;=:@".contains(&b) {
            dots += usize::from(b == b'.');
            at += 1;
        } else {
            return false;
        }
        length += 1;
    }
    // Empty, or only one or two dots, however written.
    length != 0 && !(dots == length && length <= 2)
}

/// curl's configuration for `call` to `127.0.0.1:port`, with `token` if any, read from its
/// standard input. Every value in it is oso's own or checked: the port is a number, the path
/// and query are checked or encoded ([`Call`]), the token's characters need no quoting
/// ([`Bearer`]), and a body is JSON oso wrote, with its quotes and backslashes escaped again for
/// curl. The rules and limits come first, so that a configuration cut short still has them, and
/// one cut before its `request` is a `GET`.
pub fn config(port: Port, token: Option<&Bearer>, call: &Call) -> String {
    let mut config = format!(
        "noproxy = \"*\"\n\
         proto = \"=http\"\n\
         max-redirs = 0\n\
         max-time = {limit}\n\
         max-filesize = {MAX_ANSWER}\n\
         globoff\n\
         silent\n\
         http1.1\n\
         write-out = \"\\n%{{http_code}}\"\n\
         url = \"http://127.0.0.1:{port}{path}{query}\"\n\
         request = \"{method}\"\n",
        port = port.get(),
        path = call.path,
        query = call.query,
        method = call.method.name(),
        limit = seconds(call.limit),
    );
    if let Some(token) = token {
        config.push_str("header = \"Authorization: Bearer ");
        config.push_str(token.reveal());
        config.push_str("\"\n");
    }
    if let Some(body) = &call.body {
        config.push_str("header = \"Content-Type: application/json\"\n");
        config.push_str("data-binary = \"");
        config.push_str(&body.replace('\\', "\\\\").replace('"', "\\\""));
        config.push_str("\"\n");
    }
    config
}

/// `limit` in whole seconds for curl's `max-time`, rounded up and at least 1, as curl takes 0 for
/// no limit.
fn seconds(limit: Duration) -> u64 {
    let whole = limit.as_secs();
    if whole == 0 || limit.subsec_nanos() != 0 {
        whole.saturating_add(1)
    } else {
        whole
    }
}

/// curl's arguments: it reads its configuration, and only that, from its standard input.
pub fn arguments() -> Vec<OsString> {
    ["-q", "--config", "-"]
        .into_iter()
        .map(OsString::from)
        .collect()
}

/// What came back from a call that reached the service: the HTTP status and the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Why a call brought back no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing listens on the port.
    NotRunning,
    /// No answer within the call's limit.
    NoAnswer,
    /// The server closed the connection, or broke it off, with no answer.
    Hung,
    /// The answer was over [`MAX_ANSWER`].
    TooLarge,
    /// curl could not be started or read, or ended with another exit, for this reason.
    Curl(String),
}

/// Reads curl's output: the body, then a line with the status, which `write-out` adds.
///
/// # Errors
///
/// When there is no status at the end, as when curl ended early.
fn split_status(output: &[u8]) -> Result<Answer, Failure> {
    let at = output
        .iter()
        .rposition(|&b| b == b'\n')
        .ok_or_else(|| Failure::Curl("curl wrote no status".to_owned()))?;
    let status = std::str::from_utf8(&output[at + 1..])
        .ok()
        .and_then(|status| status.trim().parse::<u16>().ok())
        .filter(|&status| status != 0)
        .ok_or_else(|| Failure::Curl("curl wrote no status".to_owned()))?;
    Ok(Answer {
        status,
        body: output[..at].to_vec(),
    })
}

/// What curl's `exit` code says of a call that wrote no answer.
fn failure_of(exit: Option<i32>) -> Failure {
    match exit {
        Some(CANNOT_CONNECT) => Failure::NotRunning,
        Some(TIMED_OUT) => Failure::NoAnswer,
        Some(code) if NO_REPLY.contains(&code) => Failure::Hung,
        Some(TOO_LARGE) => Failure::TooLarge,
        Some(code) => Failure::Curl(format!("curl ended with exit {code}")),
        None => Failure::Curl("curl was stopped by a signal".to_owned()),
    }
}

/// What a service wrote, `text`, as the echo area shows it: its controls as spaces, cut to
/// [`MAX_SAID`] characters and trimmed; nothing if that leaves nothing.
pub fn cleaned(text: &str) -> Option<String> {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_SAID)
        .collect();
    let cleaned = cleaned.trim();
    (!cleaned.is_empty()).then(|| cleaned.to_owned())
}

/// Makes calls to a service on the loopback. A feature's thread holds one; tests fake it.
pub trait Transport: Send {
    /// Makes `call` to `127.0.0.1:port`, with `token` if any, and waits for its answer, within
    /// the call's limit.
    ///
    /// # Errors
    ///
    /// Why no answer came.
    fn call(&mut self, port: Port, token: Option<&Bearer>, call: &Call) -> Result<Answer, Failure>;

    /// Starts `call` and does not wait for it, as oso exits: it goes on once oso has gone.
    fn call_and_go(&mut self, port: Port, token: Option<&Bearer>, call: &Call);
}

/// The transport through curl.
pub struct Curl {
    executable: Executable,
}

impl Curl {
    /// curl at `path`, which must be an absolute path to an executable file; `setting` names
    /// where the path came from, for the error.
    ///
    /// # Errors
    ///
    /// When it is not.
    pub fn at(path: &Path, setting: &str) -> Result<Self, String> {
        Executable::absolute(path)
            .map(|executable| Self { executable })
            .map_err(|_| format!("curl is not an executable file at {setting}'s path"))
    }

    /// Starts curl with `call`'s configuration on its standard input, which is closed after it,
    /// and its output to `output`. A configuration over a pipe's size is written from a thread
    /// of its own when the caller then reads the answer (`in_thread`), else here.
    fn start(
        &self,
        port: Port,
        token: Option<&Bearer>,
        call: &Call,
        output: Sink,
        in_thread: bool,
    ) -> Result<Child, Failure> {
        let config = config(port, token, call);
        if config.len() > MAX_CONFIG {
            return Err(Failure::Curl("the call is too large to send".to_owned()));
        }
        let args = arguments();
        let mut child = spawn(&Spawn {
            executable: &self.executable,
            args: &args,
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Piped,
            stdout: output,
            stderr: Sink::Null,
            own_process_group: false,
            // No terminal to ask on, and it outlives oso when it goes on after an exit.
            own_session: true,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .map_err(|e| Failure::Curl(format!("curl did not start: {e}")))?;
        let Some(mut stdin) = child.stdin.take() else {
            return Ok(child);
        };
        if config.len() <= PIPE_SIZE || !in_thread {
            // It fits in the pipe, or curl writes nowhere but reads it all first: this does not
            // wait for long, and a call at exit is not cut short by oso's end.
            let _ = stdin.write_all(config.as_bytes());
            return Ok(child);
        }
        // curl may write before it has read it all, and the caller reads only once this is
        // back: a thread writes it, and ends when it is written or curl has gone.
        let writer = thread::Builder::new()
            .name("oso-loopback-write".into())
            .spawn(move || {
                let _ = stdin.write_all(config.as_bytes());
            });
        if let Err(e) = writer {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Curl(format!("curl could not be written to: {e}")));
        }
        Ok(child)
    }
}

impl Transport for Curl {
    fn call(&mut self, port: Port, token: Option<&Bearer>, call: &Call) -> Result<Answer, Failure> {
        let mut child = self.start(port, token, call, Sink::Piped, true)?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Curl("curl could not be read".to_owned()));
        };
        // curl keeps its own limit; this one, past it, is for a curl that does not.
        let (sent, got) = mpsc::channel();
        let reader = thread::Builder::new()
            .name("oso-loopback-read".into())
            .spawn(move || {
                let mut bytes = Vec::new();
                let read = stdout
                    .take(MAX_ANSWER as u64 + 64)
                    .read_to_end(&mut bytes)
                    .map(|_| bytes);
                let _ = sent.send(read);
            });
        if reader.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::Curl("curl could not be read".to_owned()));
        }
        let output = match got.recv_timeout(call.limit.saturating_add(BACKSTOP)) {
            Ok(Ok(output)) => output,
            _ => {
                let _ = child.signal_group(Signal::Kill);
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::NoAnswer);
            }
        };
        let status = child
            .wait()
            .map_err(|e| Failure::Curl(format!("curl could not be waited for: {e}")))?;
        match split_status(&output) {
            Ok(answer) if status.success() => Ok(answer),
            _ if status.success() => Err(Failure::Curl("curl wrote no status".to_owned())),
            _ => Err(failure_of(status.code())),
        }
    }

    fn call_and_go(&mut self, port: Port, token: Option<&Bearer>, call: &Call) {
        // Its own session lets it finish after oso; nothing waits for it.
        if let Err(e) = self.start(port, token, call, Sink::Null, false) {
            log::warn!("loopback: a call at exit did not start: {e:?}");
        }
    }
}

#[cfg(all(test, unix))]
pub(crate) mod script;
#[cfg(test)]
mod tests;
