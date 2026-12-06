//! Tests of what a file page may load and ask.
//!
//! Must not depend on: `runtime` or CEF; these are the rules alone.

use super::{FilePages, main_frame_refusal, may_open, may_request};
use crate::handlers::PageId;

const ALLOWED: &str = "file:///tmp/a%20b/page.html";

#[test]
fn an_allowed_address_is_a_file_one_of_plain_bytes_and_escapes() {
    assert!(may_open(ALLOWED));
    assert!(may_open("file:///x/caf%C3%A9~-_.html"));
    for refused in [
        "file://host/x.html",
        "http:///x.html",
        "file:///a b.html",
        "file:///a#b.html",
        "file:///a?b.html",
        "file:///a%2.html",
        "file:///a%zz.html",
        "file:///a\\b.html",
        "file:///a\nb.html",
        "file:///caf\u{e9}.html",
        "FILE:///a.html",
    ] {
        assert!(!may_open(refused), "{refused:?}");
    }
    let long = format!("file:///{}", "a".repeat(4096));
    assert!(!may_open(&long));
}

#[test]
fn its_main_frame_loads_its_address_and_about_blank_only() {
    assert_eq!(main_frame_refusal(ALLOWED, ALLOWED, true, false), None);
    assert_eq!(
        main_frame_refusal(ALLOWED, &format!("{ALLOWED}#part"), true, false),
        None,
        "back and forward to a fragment"
    );
    assert_eq!(
        main_frame_refusal(ALLOWED, "about:blank", true, false),
        None
    );
    let refused = |address: &str, whole: bool, redirect: bool| {
        main_frame_refusal(ALLOWED, address, whole, redirect)
    };
    assert_eq!(
        refused(ALLOWED, true, true),
        Some("another address"),
        "a redirect"
    );
    assert_eq!(
        refused(ALLOWED, false, false),
        Some("another address"),
        "cut"
    );
    assert_eq!(
        refused("file:///tmp/a%20b/page.html%23part", true, false),
        Some("another address"),
        "an escaped `#` is part of the path"
    );
    assert_eq!(
        refused("file:///tmp/a%20b/other.html", true, false),
        Some("another address")
    );
    assert_eq!(
        refused("file:///tmp/a%20b/page.HTML", true, false),
        Some("another address")
    );
    assert_eq!(
        refused("https://example.invalid/", true, false),
        Some("a site")
    );
    assert_eq!(
        refused("HTTP://example.invalid/", true, false),
        Some("a site")
    );
    assert_eq!(
        refused("about:srcdoc", true, false),
        Some("another address")
    );
    assert_eq!(
        refused("data:text/html,x", true, false),
        Some("another address")
    );
}

#[test]
fn its_requests_are_its_address_and_inline_data_only() {
    assert!(may_request(ALLOWED, ALLOWED, true));
    assert!(may_request(ALLOWED, "data:image/png;base64,AA", false));
    assert!(may_request(ALLOWED, "blob:null/1", true));
    for refused in [
        "file:///tmp/a%20b/style.css",
        "file:///tmp/a%20b/favicon.ico",
        "http://127.0.0.1:9/x",
        "https://example.invalid/x",
        "ws://127.0.0.1:9/",
        "",
    ] {
        assert!(!may_request(ALLOWED, refused, true), "{refused:?}");
    }
    assert!(!may_request(ALLOWED, ALLOWED, false), "cut");
}

#[test]
fn a_page_is_a_file_page_from_its_registration_until_it_closes() {
    let pages = FilePages::default();
    let (one, two) = (PageId(1), PageId(2));
    assert_eq!(pages.allowed(Some(one)), None);
    pages.register(one, ALLOWED.to_owned());
    assert_eq!(pages.allowed(Some(one)).as_deref(), Some(ALLOWED));
    assert_eq!(pages.allowed(Some(two)), None);
    assert_eq!(pages.allowed(None), None);
    pages.forget(one);
    assert_eq!(pages.allowed(Some(one)), None);
}
