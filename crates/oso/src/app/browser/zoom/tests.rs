//! The zoom's steps, its levels, which host keeps it and which pages a zoom sets (ADR 0313,
//! "Zoom").
//!
//! Must not depend on: CEF or the views; these test what decides, not what sets.

use oso_core::editor::PageZoom;

use super::{Open, STEPS, SiteZooms, Zoomed, level, moved_to, stepped, zoom_host, zoom_pages};

fn zoomed(host: Option<&str>, percent: u16) -> Zoomed {
    Zoomed {
        host: host.map(str::to_owned),
        percent: (percent != 100).then_some(percent),
    }
}

#[test]
fn the_steps_are_chromium_s_and_stop_at_their_ends() {
    assert_eq!(stepped(100, PageZoom::In), Some(110));
    assert_eq!(stepped(100, PageZoom::Out), Some(90));
    assert_eq!(stepped(33, PageZoom::Out), Some(25));
    assert_eq!(stepped(400, PageZoom::In), Some(500));
    assert_eq!(stepped(500, PageZoom::In), None);
    assert_eq!(stepped(25, PageZoom::Out), None);
    assert_eq!(stepped(300, PageZoom::Reset), Some(100));
    // A percent between steps, as Chromium may say, goes to the next step that way.
    assert_eq!(stepped(120, PageZoom::In), Some(125));
    assert_eq!(stepped(120, PageZoom::Out), Some(110));
    // Every step in from the least reaches the most, through each step.
    let mut at = STEPS[0];
    let mut seen = vec![at];
    while let Some(next) = stepped(at, PageZoom::In) {
        seen.push(next);
        at = next;
    }
    assert_eq!(seen, STEPS);
}

#[test]
fn a_level_is_a_power_of_1_2() {
    assert!(level(100).abs() < 1e-9);
    assert!((level(120) - 1.0).abs() < 1e-9);
    assert!((level(144) - 2.0).abs() < 1e-9);
    assert!(level(80) < 0.0 && level(125) > 1.0);
}

#[test]
fn only_a_web_page_s_exact_host_keeps_a_zoom() {
    assert_eq!(
        zoom_host("https://Docs.Example.com:8443/a?b#c").as_deref(),
        Some("docs.example.com")
    );
    assert_eq!(
        zoom_host("http://127.0.0.1:8000/").as_deref(),
        Some("127.0.0.1")
    );
    assert_eq!(zoom_host("http://[::1]:80/").as_deref(), Some("[::1]"));
    for address in [
        "data:text/html,x",
        "about:blank",
        "file:///tmp/a",
        "",
        "https://",
    ] {
        assert_eq!(zoom_host(address), None, "{address}");
    }
}

#[test]
fn a_zoom_sets_the_person_s_pages_at_the_same_host_only() {
    let a = zoomed(Some("a.example"), 100);
    let a_already = zoomed(Some("a.example"), 125);
    let b = zoomed(Some("b.example"), 100);
    let agent = zoomed(Some("a.example"), 100);
    let pages = [
        Open {
            id: 1,
            agent: false,
            zoomed: &a,
        },
        Open {
            id: 2,
            agent: false,
            zoomed: &a_already,
        },
        Open {
            id: 3,
            agent: false,
            zoomed: &b,
        },
        Open {
            id: 4,
            agent: true,
            zoomed: &agent,
        },
    ];
    assert_eq!(zoom_pages(pages, "a.example", 125), [(1, 125)]);
}

#[test]
fn a_page_that_comes_to_another_host_shows_that_host_s_zoom() {
    let mut zooms = SiteZooms::default();
    zooms.keep("a.example", 150);
    // A new page at a host with a zoom, and at one with none.
    let new = Zoomed::default();
    assert_eq!(moved_to(&new, Some("a.example"), &zooms), Some(150));
    // Set at 100% too, over a level Chromium may keep for the host itself.
    assert_eq!(moved_to(&new, Some("b.example"), &zooms), Some(100));
    // Within its host, nothing changes, even if the person zoomed it alone.
    let at_a = zoomed(Some("a.example"), 150);
    assert_eq!(moved_to(&at_a, Some("a.example"), &zooms), None);
    // To another host, back to 100%.
    assert_eq!(moved_to(&at_a, Some("b.example"), &zooms), Some(100));
    // A page with no site zoomed alone goes back to 100% at its next address.
    let alone = zoomed(None, 125);
    assert_eq!(moved_to(&alone, None, &zooms), Some(100));
    // 100% is no entry: resetting forgets the host.
    zooms.keep("a.example", 100);
    assert_eq!(moved_to(&new, Some("a.example"), &zooms), Some(100));
}

#[test]
fn the_modeline_says_the_zoom_only_when_it_is_not_100() {
    assert_eq!(Zoomed::default().shown(), None);
    assert_eq!(zoomed(Some("a.example"), 100).shown(), None);
    assert_eq!(zoomed(Some("a.example"), 90).shown(), Some(90));
}
