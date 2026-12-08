//! The calendar (ADR 0253): which addresses its page opens at, and which it refuses.
//!
//! Must not depend on: CEF, a window or the person's state directory.

use super::calendar_refused;

#[test]
fn the_calendar_opens_at_a_web_address_whose_host_is_not_for_brave() {
    let brave = ["example.org".to_owned()];
    for address in [
        "https://calendar.google.com/",
        "https://127.0.0.1:8123/calendar.html",
        "https://calendar.example.com/r/week",
    ] {
        assert_eq!(calendar_refused(address, &brave), Ok(()), "{address}");
    }
    assert_eq!(
        calendar_refused("https://cal.example.org/", &brave),
        Err("The calendar's host is in [browser] brave_sites, so it opens in no page".into())
    );
    let long = format!("https://example.com/{}", "a".repeat(4096));
    for address in [
        "https://",
        "http://calendar.example.com/",
        "file:///etc/passwd",
        &long,
    ] {
        assert_eq!(
            calendar_refused(address, &brave),
            Err("[browser] calendar is not an address a page opens".into()),
            "{address}"
        );
    }
}
