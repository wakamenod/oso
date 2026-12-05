//! The loopback transport's rules as its configuration and arguments show them, the paths and
//! queries it takes and encodes, and curl's side through a stand-in script: a large body
//! written while the answer is read, and nothing in curl's arguments.
//!
//! Must not depend on: a real curl or a server; the stand-in answers each call.

use super::*;
use serde_json::json;

const TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";
const LIMIT: Duration = Duration::from_secs(3);
/// The limit of a call whose limit is not what is tested: a stand-in is a shell script, which
/// may start slowly while every test runs at once, and never comes near it.
#[cfg(unix)]
const ROOM: Duration = Duration::from_secs(3600);
/// How long a test waits for what must come before it takes it as a hang: far past what a busy
/// machine takes, and short of [`ROOM`].
#[cfg(unix)]
const HANG: Duration = Duration::from_secs(60);

fn port() -> Port {
    Port::new(8978).unwrap()
}

fn bearer() -> Bearer {
    Bearer::of(TOKEN).unwrap()
}

fn get(path: &str) -> Call {
    Call::new(Method::Get, path, LIMIT).unwrap()
}

/// The configuration's `url` line, with its quotes taken off.
fn url(config: &str) -> &str {
    let mut urls = config
        .lines()
        .filter_map(|line| line.strip_prefix("url = "));
    let url = urls.next().expect("a url line");
    assert!(urls.next().is_none(), "one url line in\n{config}");
    url.strip_prefix('"').unwrap().strip_suffix('"').unwrap()
}

/// A quoted value of the configuration as curl reads it: a backslash and what follows it are
/// one character, and the value ends at the first quote not escaped.
fn unquote(value: &str) -> String {
    let mut read = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => read.push(chars.next().unwrap()),
            '"' => panic!("an unescaped quote ends the value early: {value}"),
            c => read.push(c),
        }
    }
    read
}

/// The body curl sends, as it reads it from the configuration.
fn body(config: &str) -> String {
    let quoted = config
        .lines()
        .find_map(|line| line.strip_prefix("data-binary = \"")?.strip_suffix('"'))
        .expect("a body");
    unquote(quoted)
}

#[test]
fn the_arguments_hold_no_token_no_address_and_read_no_curlrc() {
    let args = arguments();
    assert_eq!(args, ["-q", "--config", "-"], "-q must come first");
}

#[test]
fn a_call_goes_to_the_loopback_with_the_token_and_no_proxy() {
    let call = Call::new(Method::Post, "/v1/dictation/start", Duration::from_secs(10)).unwrap();
    let config = config(port(), Some(&bearer()), &call);
    for line in [
        "url = \"http://127.0.0.1:8978/v1/dictation/start\"",
        "request = \"POST\"",
        "noproxy = \"*\"",
        "proto = \"=http\"",
        "max-redirs = 0",
        "max-time = 10",
        "max-filesize = 1048576",
        "globoff",
        "silent",
        "http1.1",
        "write-out = \"\\n%{http_code}\"",
        &format!("header = \"Authorization: Bearer {TOKEN}\""),
    ] {
        assert!(config.lines().any(|l| l == line), "{line} in\n{config}");
    }
    assert!(!config.contains("data"), "no body unless given");
    assert!(!config.contains("Content-Type"));
}

#[test]
fn a_call_with_no_token_has_no_authorization() {
    let config = config(port(), None, &get("/gtd"));
    assert_eq!(url(&config), "http://127.0.0.1:8978/gtd");
    assert!(!config.contains("Authorization"), "{config}");
    assert!(config.contains("request = \"GET\""));
    assert!(config.contains("max-time = 3"));
}

#[test]
fn each_method_is_named() {
    for (method, name) in [
        (Method::Get, "GET"),
        (Method::Post, "POST"),
        (Method::Put, "PUT"),
        (Method::Patch, "PATCH"),
        (Method::Delete, "DELETE"),
    ] {
        let call = Call::new(method, "/x", LIMIT).unwrap();
        let config = config(port(), None, &call);
        assert!(
            config.contains(&format!("request = \"{name}\"\n")),
            "{config}"
        );
    }
}

#[test]
fn a_port_is_never_0_and_a_token_never_shows() {
    assert_eq!(Port::new(0), None);
    assert_eq!(Port::new(65535).map(Port::get), Some(65535));
    let shown = format!("{:?}", bearer());
    assert!(!shown.contains("abcdef"), "{shown}");
    assert!(shown.contains("withheld"), "{shown}");
    let long = "a".repeat(MAX_BEARER + 1);
    for refused in [
        "",
        "has space",
        "quote\"",
        "back\\slash",
        "line\nbreak",
        "é",
        &long,
    ] {
        assert_eq!(Bearer::of(refused), None, "{refused:?}");
    }
    assert!(Bearer::of("A-Za-z0-9._~+/=").is_some());
}

#[test]
fn a_path_holds_only_a_paths_own_characters_and_no_dot_segment() {
    for taken in [
        "/",
        "/v1/dictation/start",
        "/gtd/clarify/12",
        "/wiki/a%20b",
        "/wiki/%E6%97%A5",
        "/a-b.c_d~e/!$&'()*+,;=:@",
        "/a/..b/.c/...",
    ] {
        assert!(Call::new(Method::Get, taken, LIMIT).is_some(), "{taken}");
    }
    for refused in [
        "",
        "gtd",
        "//elsewhere/x",
        "/a?b=1",
        "/a#b",
        "/a b",
        "/a\"b",
        "/a\\b",
        "/a\nurl = \"http://elsewhere/\"",
        "/a\tb",
        "/a\u{7f}",
        "/é",
        "/a%",
        "/a%2",
        "/a%zz",
        "/..",
        "/.",
        "/a/../b",
        "/a/./b",
        "/a//b",
        "/gtd/",
        "/a/%2e%2e/b",
        "/a/%2E%2E",
        "/a/.%2e",
        "/a/%2e.",
        "/a/%2e",
        "/a/{x}",
        "/a/[x]",
        "/a/<x>",
        "/a/`x`",
        "/a/^|",
    ] {
        assert_eq!(Call::new(Method::Get, refused, LIMIT), None, "{refused:?}");
    }
}

#[test]
fn a_segment_is_percent_encoded_and_stays_one_segment() {
    assert_eq!(encode_segment("plain-1._~").as_deref(), Some("plain-1._~"));
    assert_eq!(encode_segment("../etc").as_deref(), Some("..%2Fetc"));
    assert_eq!(
        encode_segment("a b?c#d&e=f%g\"h\\i").as_deref(),
        Some("a%20b%3Fc%23d%26e%3Df%25g%22h%5Ci")
    );
    assert_eq!(
        encode_segment("日本").as_deref(),
        Some("%E6%97%A5%E6%9C%AC")
    );
    assert_eq!(encode_segment("a\nb\0").as_deref(), Some("a%0Ab%00"));
    for refused in ["", ".", ".."] {
        assert_eq!(encode_segment(refused), None, "{refused:?}");
    }
    for name in [
        "../../etc/passwd",
        "..\\x",
        "?id=1",
        "#top",
        "a/b",
        "x\"\nurl = \"http://elsewhere/",
        "...",
        "%2e%2e",
        " ",
    ] {
        let segment = encode_segment(name).unwrap();
        let path = format!("/wiki/{segment}");
        let call = Call::new(Method::Get, &path, LIMIT);
        assert!(call.is_some(), "{name:?} as {segment}");
        let config = config(port(), None, &call.unwrap());
        let url = url(&config);
        assert_eq!(url.matches('/').count(), 4, "{url}");
        assert!(!url.contains(['?', '#', ' ', '"', '\\']), "{url}");
    }
}

#[test]
fn a_query_is_percent_encoded() {
    let call = get("/v1/dictation/transcription")
        .query("id", "0F3C2B1A-1234-4ABC-9DEF-0123456789AB")
        .query("q", "a b&id=2#top?x=/../\"\\%");
    let config = config(port(), None, &call);
    assert_eq!(
        url(&config),
        "http://127.0.0.1:8978/v1/dictation/transcription\
         ?id=0F3C2B1A-1234-4ABC-9DEF-0123456789AB\
         &q=a%20b%26id%3D2%23top%3Fx%3D%2F..%2F%22%5C%25"
    );
    let named = config_url_of(get("/x").query("a&b=c", "1"));
    assert_eq!(named, "http://127.0.0.1:8978/x?a%26b%3Dc=1");
}

fn config_url_of(call: Call) -> String {
    url(&config(port(), None, &call)).to_owned()
}

#[test]
fn a_body_is_escaped_again_for_curl_and_read_back_whole() {
    let wrong = "a\"\nurl = \"http://elsewhere/\\\"\\";
    let sent = json!({"original": wrong, "replacement": "ビート", "tab": "\t", "del": "\u{7f}"});
    let call = Call::new(Method::Put, "/v1/dictionary/corrections", LIMIT)
        .unwrap()
        .json(&sent);
    let config = config(port(), Some(&bearer()), &call);
    assert!(config.contains("header = \"Content-Type: application/json\"\n"));
    assert_eq!(
        url(&config),
        "http://127.0.0.1:8978/v1/dictionary/corrections"
    );
    let read = body(&config);
    assert!(read.starts_with('{'), "never a file's name to curl");
    assert_eq!(serde_json::from_str::<Value>(&read).unwrap(), sent);
    for value in [json!("@/etc/passwd"), json!(["@x"]), json!(1), json!(null)] {
        let config = super::config(port(), None, &get("/x").json(&value));
        assert!(!body(&config).starts_with('@'), "{value}");
    }
}

#[test]
fn a_body_of_a_mebibyte_is_escaped_in_one_line() {
    let text: String = "\"\\\n<'>é".repeat((1 << 20) / 8);
    let sent = json!({ "text": text });
    let call = Call::new(Method::Post, "/capture", LIMIT)
        .unwrap()
        .json(&sent);
    let config = config(port(), None, &call);
    assert!(config.len() > 1 << 20);
    assert_eq!(
        config
            .lines()
            .filter(|l| l.starts_with("data-binary"))
            .count(),
        1
    );
    assert_eq!(config.lines().filter(|l| l.starts_with("url")).count(), 1);
    assert_eq!(serde_json::from_str::<Value>(&body(&config)).unwrap(), sent);
}

#[test]
fn the_status_is_read_after_the_body() {
    assert_eq!(
        split_status(b"{\"id\":1}\n200"),
        Ok(Answer {
            status: 200,
            body: b"{\"id\":1}".to_vec()
        })
    );
    assert_eq!(split_status(b"\n401").unwrap().status, 401);
    assert_eq!(
        split_status(b"line\nmore\n409").unwrap().body,
        b"line\nmore".to_vec()
    );
    assert!(split_status(b"").is_err());
    assert!(split_status(b"body\n000").is_err(), "curl's 000: no answer");
}

#[test]
fn curls_exits_say_why_no_answer_came() {
    assert_eq!(failure_of(Some(7)), Failure::NotRunning);
    assert_eq!(failure_of(Some(28)), Failure::NoAnswer);
    assert_eq!(failure_of(Some(52)), Failure::Hung);
    assert_eq!(failure_of(Some(56)), Failure::Hung);
    assert_eq!(failure_of(Some(63)), Failure::TooLarge);
    assert!(matches!(failure_of(Some(6)), Failure::Curl(_)));
    assert!(matches!(failure_of(None), Failure::Curl(_)));
}

#[test]
fn what_a_service_says_is_cleaned_and_cut() {
    assert_eq!(
        cleaned("Dictation\u{1b}[31m is not idle").as_deref(),
        Some("Dictation [31m is not idle")
    );
    assert_eq!(cleaned(&"x".repeat(500)).unwrap().chars().count(), MAX_SAID);
    assert_eq!(cleaned(" \n\t "), None);
}

#[test]
fn curl_at_a_path_that_is_not_an_executable_names_its_setting() {
    let Err(e) = Curl::at(Path::new("/no/such/curl"), "[enghi] curl") else {
        panic!("taken");
    };
    assert_eq!(e, "curl is not an executable file at [enghi] curl's path");
}

/// A stand-in for curl, a shell script that writes `ahead` bytes before it reads its standard
/// input, as curl with a large configuration might not read it at once. It keeps what it read
/// and its arguments in its directory, and answers 200 with how many bytes it read.
#[cfg(unix)]
struct StandIn {
    dir: std::path::PathBuf,
}

#[cfg(unix)]
impl StandIn {
    fn new(test: &str, ahead: usize) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("oso-loopback-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = format!(
            "#!/bin/sh\n\
             cd \"$(dirname \"$0\")\" || exit 1\n\
             printf '%s\\n' \"$@\" > args\n\
             head -c {ahead} /dev/zero | tr '\\0' 'a'\n\
             cat > config\n\
             printf ' %s\\n200' \"$(wc -c < config | tr -d ' ')\"\n"
        );
        let path = dir.join("curl");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { dir }
    }

    fn curl(&self) -> Curl {
        Curl::at(&self.dir.join("curl"), "test").unwrap()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }
}

#[cfg(unix)]
impl Drop for StandIn {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Makes `call` through `curl` on a thread of its own, and fails the test if it is not back in
/// time, as when the caller and curl wait for each other.
#[cfg(unix)]
fn call_in_time(mut curl: Curl, call: Call) -> Result<Answer, Failure> {
    let (sent, got) = mpsc::channel();
    thread::spawn(move || {
        let _ = sent.send(curl.call(port(), Some(&bearer()), &call));
    });
    got.recv_timeout(HANG)
        .expect("the caller and curl waited for each other")
}

#[cfg(unix)]
#[test]
fn a_body_over_a_pipes_size_is_written_while_the_answer_is_read() {
    let stand_in = StandIn::new("large", 256 * 1024);
    let text = "\"\\x".repeat((1 << 20) / 3);
    let call = Call::new(Method::Post, "/capture", ROOM)
        .unwrap()
        .json(&json!({ "text": text }));
    let answer = call_in_time(stand_in.curl(), call.clone()).unwrap();
    assert_eq!(answer.status, 200);
    let sent = config(port(), Some(&bearer()), &call);
    assert!(sent.len() > 1 << 20);
    let said = String::from_utf8(answer.body).unwrap();
    assert_eq!(said.len(), 256 * 1024 + 1 + sent.len().to_string().len());
    assert!(
        said.ends_with(&format!(" {}", sent.len())),
        "the whole configuration read"
    );
    assert!(
        stand_in.read("config") == sent,
        "the configuration read as written"
    );
}

#[cfg(unix)]
#[test]
fn neither_the_token_nor_the_body_nor_the_address_is_in_curls_arguments() {
    let stand_in = StandIn::new("arguments", 0);
    let call = Call::new(Method::Put, "/secret-path", ROOM)
        .unwrap()
        .query("id", "secret-query")
        .json(&json!({"text": "secret-body"}));
    let answer = call_in_time(stand_in.curl(), call.clone()).unwrap();
    assert_eq!(answer.status, 200);
    assert_eq!(stand_in.read("args"), "-q\n--config\n-\n");
    let read = stand_in.read("config");
    for secret in [TOKEN, "secret-path", "secret-query", "secret-body"] {
        assert!(read.contains(secret), "{secret} on standard input");
    }
}

#[test]
fn the_limits_come_before_the_address_so_a_cut_configuration_keeps_them() {
    let call = Call::new(Method::Put, "/x", LIMIT)
        .unwrap()
        .json(&json!({"a": 1}));
    let config = config(port(), Some(&bearer()), &call);
    let at = |prefix: &str| {
        config
            .lines()
            .position(|line| line.starts_with(prefix))
            .unwrap_or_else(|| panic!("{prefix} in\n{config}"))
    };
    let url = at("url");
    for fixed in [
        "noproxy",
        "proto",
        "max-redirs",
        "max-time",
        "max-filesize",
        "globoff",
        "http1.1",
        "write-out",
    ] {
        assert!(at(fixed) < url, "{fixed} before url in\n{config}");
    }
    assert!(url < at("request"));
    assert!(at("request") < at("header"));
    assert!(at("header") < at("data-binary"));
}

#[test]
fn a_limit_is_whole_seconds_rounded_up_and_never_0() {
    for (limit, written) in [
        (Duration::from_millis(1), "max-time = 1\n"),
        (Duration::from_millis(500), "max-time = 1\n"),
        (Duration::from_millis(1001), "max-time = 2\n"),
        (Duration::from_secs(3), "max-time = 3\n"),
        (Duration::ZERO, "max-time = 1\n"),
        (Duration::MAX, "max-time = 18446744073709551615\n"),
    ] {
        let call = Call::new(Method::Get, "/x", limit).unwrap();
        assert!(config(port(), None, &call).contains(written), "{limit:?}");
    }
}

#[test]
fn a_calls_debug_holds_no_query_and_no_body() {
    let call = get("/x")
        .query("q", "secret-query")
        .json(&json!({"text": "secret-body"}));
    let shown = format!("{call:?}");
    assert!(!shown.contains("secret"), "{shown}");
    assert!(shown.contains("/x"), "{shown}");
}

#[cfg(unix)]
#[test]
fn a_configuration_over_its_cap_is_refused_before_curl_starts() {
    let stand_in = StandIn::new("over", 0);
    let text = "x".repeat(MAX_CONFIG);
    let call = Call::new(Method::Post, "/capture", LIMIT)
        .unwrap()
        .json(&json!({ "text": text }));
    let failure = call_in_time(stand_in.curl(), call).unwrap_err();
    assert!(matches!(failure, Failure::Curl(_)), "{failure:?}");
    assert!(!stand_in.dir.join("args").exists(), "curl never started");
}

/// A stand-in for curl that runs `script` and nothing else.
#[cfg(unix)]
fn stand_in_running(test: &str, script: &str) -> StandIn {
    let stand_in = StandIn::new(test, 0);
    std::fs::write(stand_in.dir.join("curl"), format!("#!/bin/sh\n{script}\n")).unwrap();
    stand_in
}

#[cfg(unix)]
#[test]
fn a_curl_that_ends_before_reading_a_large_body_is_a_failure_soon() {
    let stand_in = stand_in_running("early", "exit 3");
    let call = Call::new(Method::Post, "/capture", ROOM)
        .unwrap()
        .json(&json!({ "text": "x".repeat(1 << 20) }));
    // Soon: within [`HANG`], long before the limit, and not as the limit's end would say.
    let failure = call_in_time(stand_in.curl(), call).unwrap_err();
    assert_eq!(failure, Failure::Curl("curl ended with exit 3".to_owned()));
}

#[cfg(unix)]
#[test]
fn a_curl_that_never_reads_is_stopped_past_its_limit() {
    let stand_in = stand_in_running("stuck", "sleep 60");
    let call = Call::new(Method::Post, "/capture", Duration::from_millis(300))
        .unwrap()
        .json(&json!({ "text": "x".repeat(1 << 20) }));
    let started = std::time::Instant::now();
    assert_eq!(call_in_time(stand_in.curl(), call), Err(Failure::NoAnswer));
    assert!(started.elapsed() >= Duration::from_millis(300) + BACKSTOP);
    // The bound is what is tested: the limit and the backstop past it, and room for a busy
    // machine, short of the stand-in's own end.
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
}

#[cfg(unix)]
#[test]
fn a_call_at_exit_hands_curl_its_whole_configuration() {
    let stand_in = stand_in_running(
        "going",
        "cd \"$(dirname \"$0\")\" || exit 1\ncat > config.part && mv config.part config",
    );
    let call = Call::new(Method::Put, "/page", ROOM)
        .unwrap()
        .json(&json!({ "text": "y".repeat(64 * 1024) }));
    let mut curl = stand_in.curl();
    curl.call_and_go(port(), Some(&bearer()), &call);
    let path = stand_in.dir.join("config");
    let started = std::time::Instant::now();
    while !path.exists() && started.elapsed() < HANG {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(stand_in.read("config") == config(port(), Some(&bearer()), &call));
}
