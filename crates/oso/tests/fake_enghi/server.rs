//! oso's fake enghi, for tests only (ADR 0191): an HTTP server on the loopback that checks each
//! request's `Host` and `Content-Type` as enghi does, answers its JSON API from a script, and
//! records what it was asked. A binary of dev builds only, so it never ships (`just
//! release-safety`). Not `main.rs`, so that cargo does not take its directory for a test. No
//! test ever calls the person's own enghi: this stands in for it.
//!
//! Must not depend on: anything of oso's; its answers are written by hand, so a test of oso's
//! client can check the client.
//!
//! Run as `fake-enghi <script.json> <port-file> <requests.jsonl>`. It listens on a port the
//! system picks on `127.0.0.1`, writes the port's number to the port file once it listens, and
//! adds one JSON line to the requests file for each request: `{"method", "path", "host",
//! "content_type", "body"}`. A script it cannot read ends it with 64.
//!
//! The script is a JSON object:
//!
//! ```json
//! {
//!   "routes": {
//!     "GET /api/status": [{"status": 200, "body": {"ok": true, "version": "0.3.13"}}]
//!   },
//!   "exit_after": 3
//! }
//! ```
//!
//! As enghi's `secure` does, before any route: a `Host` that is not `127.0.0.1`, `localhost`
//! or `::1` (with any port) is a 403, as is a `Sec-Fetch-Site` other than `same-origin` or
//! `none` and an `Origin` of another host; a `POST` without a JSON `Content-Type`, and a `PUT`,
//! `PATCH` or `DELETE` with a body or a `Content-Type` but not JSON, are a 415. Each route's
//! answers are given in order, the last again once they run out; `GET /api/status` answers
//! `{"ok": true, "version": "fake"}` unless the script gives it; a request with no route gets
//! a 404. `delay_ms` in an answer waits before it. `version` in an answer is the version the
//! item is at: a request whose JSON body carries another `version`, or none, gets a 409
//! `version_conflict` in its place, as enghi answers a change to an item changed meanwhile. `exit_after` ends the server once it has
//! answered that many requests. A server that has heard nothing for [`IDLE`] ends too, so that
//! a flow that was cut short leaves no listener behind.

#![expect(
    clippy::disallowed_types,
    reason = "a fake of enghi's loopback server, in tests only, needs a TCP listener; oso itself has no network code (ADR 0010, ADR 0191)"
)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{Value, json};

/// How long the server waits for a request before it ends.
const IDLE: Duration = Duration::from_secs(60);

/// The most bytes of a request read.
const MAX_REQUEST: u64 = 1 << 20;

/// One answer of a route.
#[derive(Clone)]
struct Answer {
    status: u16,
    body: String,
    delay: Duration,
    /// The version a change must carry to get this answer, as enghi's item is at it.
    version: Option<u64>,
}

/// What the script says.
struct Script {
    routes: HashMap<String, Vec<Answer>>,
    exit_after: Option<usize>,
}

/// A request's line and the headers enghi's checks read.
#[derive(Default)]
struct Request {
    method: String,
    target: String,
    host: String,
    content_type: Option<String>,
    sec_fetch_site: Option<String>,
    origin: Option<String>,
    length: usize,
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [script, port_file, requests] = &args[..] else {
        return ExitCode::from(64);
    };
    let Some(mut script) = std::fs::read_to_string(script)
        .ok()
        .and_then(|text| parse(&text))
    else {
        return ExitCode::from(64);
    };
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return ExitCode::from(70);
    };
    let Ok(port) = listener.local_addr().map(|address| address.port()) else {
        return ExitCode::from(70);
    };
    if write_port(Path::new(port_file), port).is_err() {
        return ExitCode::from(73);
    }
    let heard = std::sync::Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
    let last = std::sync::Arc::clone(&heard);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let idle = last.lock().map_or(IDLE, |at| at.elapsed());
            if idle >= IDLE {
                std::process::exit(0);
            }
        }
    });
    let mut answered = 0;
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if let Ok(mut at) = heard.lock() {
            *at = std::time::Instant::now();
        }
        if serve(stream, &mut script, Path::new(requests)).is_ok() {
            answered += 1;
        }
        if script.exit_after.is_some_and(|after| answered >= after) {
            return ExitCode::SUCCESS;
        }
    }
    ExitCode::SUCCESS
}

fn parse(text: &str) -> Option<Script> {
    let value: Value = serde_json::from_str(text).ok()?;
    let mut routes = HashMap::new();
    for (route, answers) in value.get("routes")?.as_object()? {
        let answers = answers
            .as_array()?
            .iter()
            .map(|answer| {
                Some(Answer {
                    status: u16::try_from(answer.get("status")?.as_u64()?).ok()?,
                    body: answer
                        .get("body")
                        .map_or_else(String::new, Value::to_string),
                    delay: Duration::from_millis(
                        answer.get("delay_ms").and_then(Value::as_u64).unwrap_or(0),
                    ),
                    version: answer.get("version").and_then(Value::as_u64),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        routes.insert(route.clone(), answers);
    }
    let exit_after = value
        .get("exit_after")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    Some(Script { routes, exit_after })
}

/// Writes the port's number whole, so a test that sees the file reads all of it.
fn write_port(path: &Path, port: u16) -> std::io::Result<()> {
    let partial = path.with_extension("partial");
    std::fs::write(&partial, port.to_string())?;
    std::fs::rename(&partial, path)
}

/// Reads one request from `stream`, records it, and answers it as enghi and the script say.
fn serve(stream: TcpStream, script: &mut Script, requests: &Path) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new((&stream).take(MAX_REQUEST));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let mut request = Request {
        method: parts.next().unwrap_or("").to_owned(),
        target: parts.next().unwrap_or("").to_owned(),
        ..Request::default()
    };
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header == "\r\n" || header == "\n" {
            break;
        }
        let (name, value) = header.split_once(':').unwrap_or((&header, ""));
        let value = value.trim().to_owned();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => request.length = value.parse().unwrap_or(0),
            "host" => request.host = value,
            "content-type" => request.content_type = Some(value),
            "sec-fetch-site" => request.sec_fetch_site = Some(value),
            "origin" => request.origin = Some(value),
            _ => {}
        }
    }
    let mut body = vec![0; request.length.min(MAX_REQUEST as usize)];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).into_owned();
    let record = json!({
        "method": request.method,
        "path": request.target,
        "host": request.host,
        "content_type": request.content_type,
        "body": body,
    });
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(requests)?;
    // In one write, as a flow reads the file meanwhile.
    log.write_all(format!("{record}\n").as_bytes())?;
    let answer = refusal(&request).unwrap_or_else(|| {
        let path = request.target.split('?').next().unwrap_or("");
        answer_for(script, &format!("{} {path}", request.method), &body)
    });
    std::thread::sleep(answer.delay);
    let reason = if answer.status < 400 { "OK" } else { "Error" };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        answer.status,
        answer.body.len(),
        answer.body
    )?;
    stream.flush()
}

/// enghi's refusal of `request`, before any route, if it gets one (enghi's `secure`): a host
/// that is not a loopback name, a cross-site fetch, or a write without JSON.
fn refusal(request: &Request) -> Option<Answer> {
    let refused = |status: u16, error: &str, message: String| {
        Some(Answer {
            status,
            body: json!({"error": error, "message": message}).to_string(),
            delay: Duration::ZERO,
            version: None,
        })
    };
    if !is_loopback_name(&host_name(&request.host)) {
        return refused(
            403,
            "forbidden",
            format!("Host not allowed: {}", request.host),
        );
    }
    if let Some(site) = &request.sec_fetch_site
        && site != "same-origin"
        && site != "none"
    {
        return refused(403, "forbidden", format!("Cross-site request: {site}"));
    }
    if let Some(origin) = &request.origin {
        let host = origin
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        if !is_loopback_name(&host_name(host)) {
            return refused(403, "forbidden", format!("Origin not allowed: {origin}"));
        }
    }
    let json = request
        .content_type
        .as_deref()
        .is_some_and(|kind| media_type(kind) == "application/json");
    let needs_json = match request.method.as_str() {
        "POST" => true,
        "PUT" | "PATCH" | "DELETE" => request.length != 0 || request.content_type.is_some(),
        _ => false,
    };
    if needs_json && !json {
        return refused(
            415,
            "unsupported_media_type",
            "Content-Type must be application/json".to_owned(),
        );
    }
    None
}

/// A `Host` value in lower case, with its port and brackets dropped, as enghi reads it.
fn host_name(host: &str) -> String {
    let mut name = host.to_ascii_lowercase();
    if let Some(at) = name.rfind(':')
        && !name[at..].contains(']')
    {
        name.truncate(at);
    }
    name.trim_matches(['[', ']']).to_owned()
}

/// Whether `name` is one of the loopback names enghi takes.
fn is_loopback_name(name: &str) -> bool {
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

/// A `Content-Type`'s media type, in lower case, without its parameters.
fn media_type(kind: &str) -> String {
    kind.split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// The answer to a request on `route` with `body`: the route's next, unless that one names a
/// version and `body`'s `version` is another or none, which enghi answers with a 409
/// `version_conflict`, as an item changed meanwhile.
fn answer_for(script: &mut Script, route: &str, body: &str) -> Answer {
    let answer = next_answer(script, route);
    let Some(version) = answer.version else {
        return answer;
    };
    let carried = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|body| body.get("version")?.as_u64());
    if carried == Some(version) {
        return answer;
    }
    Answer {
        status: 409,
        body: json!({"error": "version_conflict", "message": "changed meanwhile"}).to_string(),
        delay: Duration::ZERO,
        version: None,
    }
}

/// The route's next answer: the first left, or its last again; the status unless scripted; a
/// 404 with no route.
fn next_answer(script: &mut Script, route: &str) -> Answer {
    match script.routes.get_mut(route) {
        Some(answers) if answers.len() > 1 => answers.remove(0),
        Some(answers) if !answers.is_empty() => answers[0].clone(),
        _ if route == "GET /api/status" => Answer {
            status: 200,
            body: json!({"ok": true, "version": "fake"}).to_string(),
            delay: Duration::ZERO,
            version: None,
        },
        _ => Answer {
            status: 404,
            body: json!({"error": "not_found", "message": format!("Not found: {route}")})
                .to_string(),
            delay: Duration::ZERO,
            version: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, answer_for, next_answer, parse, refusal};

    fn request(method: &str, host: &str, content_type: Option<&str>, length: usize) -> Request {
        Request {
            method: method.to_owned(),
            target: "/api/tasks".to_owned(),
            host: host.to_owned(),
            content_type: content_type.map(str::to_owned),
            length,
            ..Request::default()
        }
    }

    fn status(request: &Request) -> Option<u16> {
        refusal(request).map(|answer| answer.status)
    }

    #[test]
    fn only_a_loopback_host_is_taken() {
        for host in [
            "127.0.0.1:7777",
            "localhost:1",
            "[::1]:7777",
            "LOCALHOST",
            "127.0.0.1",
        ] {
            assert_eq!(status(&request("GET", host, None, 0)), None, "{host}");
        }
        for host in ["", "evil.example:7777", "127.0.0.2:7777", "rebind.example"] {
            assert_eq!(status(&request("GET", host, None, 0)), Some(403), "{host}");
        }
        let mut cross = request("GET", "127.0.0.1:7777", None, 0);
        cross.sec_fetch_site = Some("cross-site".into());
        assert_eq!(status(&cross), Some(403));
        let mut origin = request("GET", "127.0.0.1:7777", None, 0);
        origin.origin = Some("http://evil.example".into());
        assert_eq!(status(&origin), Some(403));
    }

    #[test]
    fn a_write_must_be_json_as_enghi_asks() {
        let host = "127.0.0.1:7777";
        assert_eq!(status(&request("POST", host, None, 0)), Some(415));
        assert_eq!(
            status(&request("POST", host, Some("text/plain"), 2)),
            Some(415)
        );
        assert_eq!(
            status(&request(
                "POST",
                host,
                Some("application/json; charset=utf-8"),
                2
            )),
            None
        );
        assert_eq!(status(&request("PATCH", host, None, 2)), Some(415));
        assert_eq!(
            status(&request("PATCH", host, Some("application/json"), 2)),
            None
        );
        // A body-less PUT, PATCH or DELETE needs no type, as a preflight guards it.
        assert_eq!(status(&request("DELETE", host, None, 0)), None);
        assert_eq!(status(&request("GET", host, None, 0)), None);
    }

    #[test]
    fn a_route_gives_its_answers_in_order_and_the_status_has_its_own() {
        let mut script = parse(
            r#"{"routes": {"GET /a": [{"status": 200, "body": {"n": 1}}, {"status": 409}]}}"#,
        )
        .unwrap();
        assert_eq!(next_answer(&mut script, "GET /a").body, r#"{"n":1}"#);
        assert_eq!(next_answer(&mut script, "GET /a").status, 409);
        assert_eq!(next_answer(&mut script, "GET /a").status, 409);
        assert_eq!(next_answer(&mut script, "GET /b").status, 404);
        let status = next_answer(&mut script, "GET /api/status");
        assert_eq!(status.body, r#"{"ok":true,"version":"fake"}"#);
        assert!(parse("[]").is_none());
    }

    #[test]
    fn a_change_at_another_version_is_a_conflict_as_enghi_answers() {
        const SCRIPT: &str = r#"{"routes": {"PATCH /api/tasks/42": [{"status": 200, "body": {"id": 42}, "version": 3}]}}"#;
        let at = |body: &str| answer_for(&mut parse(SCRIPT).unwrap(), "PATCH /api/tasks/42", body);
        assert_eq!(at(r#"{"title": "t", "version": 3}"#).status, 200);
        let stale = at(r#"{"title": "t", "version": 2}"#);
        assert_eq!(stale.status, 409);
        assert!(stale.body.contains("version_conflict"), "{}", stale.body);
        assert_eq!(at(r#"{"title": "t"}"#).status, 409, "no version");
        // An answer that names no version takes any.
        let status = answer_for(&mut parse(SCRIPT).unwrap(), "GET /api/status", "");
        assert_eq!(status.status, 200);
    }
}
