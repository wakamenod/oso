//! Which addresses open, which are copied and which are only said, and how the echo area shows
//! them: one rule for a native session's reply and a terminal's link.
//!
//! Must not depend on: the app; these are the plain functions.

use super::{Act, Plain, act, plain, shown_address, unclear_host};

#[test]
fn only_a_plain_address_opens_http_as_its_https_twin_would() {
    assert_eq!(plain("https://example.com/a?b=c#d"), Some(Plain::Https));
    assert_eq!(plain("http://127.0.0.1:8080/x"), Some(Plain::Http));
    assert_eq!(plain("http://localhost:3000/"), Some(Plain::Http));
    // A user's name hides the host after it; other characters, another scheme or none.
    for not in [
        "https://user@example.com/",
        "http://user:pass@127.0.0.1/",
        "https://exa\u{0430}mple.com/",
        "https://[::1]/",
        "ftp://example.com/",
        "https://",
        "http://-x/",
        "mailto:a@example.com",
    ] {
        assert_eq!(plain(not), None, "{not}");
    }
    assert_eq!(plain(&format!("https://e.com/{}", "a".repeat(2048))), None);
}

#[test]
fn a_hidden_http_target_and_an_unclear_host_are_copied() {
    // Written, both schemes open; a hidden target only as `https`.
    assert_eq!(act("http://127.0.0.1:8080/", false), Act::Open(Plain::Http));
    assert_eq!(act("https://example.com/", true), Act::Open(Plain::Https));
    assert!(matches!(
        act("http://192.168.1.1/apply", true),
        Act::Copy(_)
    ));
    assert_eq!(act("https://user@example.com/", false), Act::Say);
    // A host a browser reads as another, written or hidden, of either scheme.
    for unclear in [
        "http://2130706433/",
        "http://0x7f000001/",
        "http://0x7f.1/",
        "http://0177.0.0.1/",
        "http://127.1/",
        "https://127.0.0.256/",
        "https://m%61il.example/",
        "http://1.2.3.4.5/",
        "http://example.08/",
    ] {
        assert!(unclear_host(unclear), "{unclear}");
        assert!(matches!(act(unclear, false), Act::Copy(_)), "{unclear}");
    }
    for clear in [
        "http://127.0.0.1:8765/problem",
        "http://10.0.0.255/",
        "https://example.com/a%20b",
        "https://a1.example/",
        "https://0x.example/",
        "http://127.0.0.1./",
        "https://example.com?q=1",
    ] {
        assert!(!unclear_host(clear), "{clear}");
    }
}

#[test]
fn the_echo_area_shows_an_address_s_host_whole() {
    let host = format!("github.com.{}.evil.example", "a".repeat(240));
    let address = format!("https://{host}/{}", "p".repeat(400));
    let shown = shown_address(&address);
    assert!(shown.starts_with(&format!("https://{host}/")), "{shown}");
    assert!(shown.len() < address.len());
    assert_eq!(shown_address("https://a.example/x"), "https://a.example/x");
}
