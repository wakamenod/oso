//! Tests of where a site is named: whole or `…` at every width, in a notice on a row or over two,
//! with more than one site, and in an address of a list.
//!
//! Must not depend on: the app or CEF; words in, words out.

use oso_core::minibuffer::cells_of;

use super::{Label, Room, padded_address, padded_site, site_in};

const SITE: &str = "bank.example.evil.example";

fn row(columns: usize) -> Room {
    Room {
        columns,
        wraps: false,
    }
}

/// What of `said` shows in a row of `columns` cells.
fn shown(said: &str, columns: usize) -> String {
    said.chars().take(columns).collect()
}

#[test]
fn a_notice_shows_a_site_whole_or_not_at_all_at_every_width() {
    let label = (Label::default().say("Could not open ").site(SITE)).say(": refused");
    for columns in 0..80 {
        let said = label.fitted(row(columns));
        let seen = shown(&said, columns);
        assert!(
            seen.contains(SITE) || !seen.contains("bank"),
            "{columns}: {seen}"
        );
    }
    let least = "Could not open ".len() + SITE.len() + 1;
    assert_eq!(label.fitted(row(least)), label.text);
    assert_eq!(
        label.fitted(row(least - 1)),
        "Could not open …: refused",
        "a cell is the cut's"
    );
}

#[test]
fn each_of_two_sites_has_its_own_room() {
    let note = (Label::default().say(" in place of "))
        .site("*web: b.example*")
        .say(": no room for another page");
    let label = Label::default().say("Opening ").site(SITE).then(&note);
    assert_eq!(label.fitted(row(200)), label.text);
    assert_eq!(
        label.fitted(row(40)),
        format!("Opening {SITE} in place of …: no room for another page")
    );
    // A long first one leaves the second its room.
    assert_eq!(
        label.fitted(row(38)),
        format!("Opening {SITE} in place of …: no room for another page")
    );
    assert_eq!(
        label.fitted(row(30)),
        "Opening … in place of …: no room for another page"
    );
}

#[test]
fn a_toast_s_second_row_takes_a_site_the_first_has_no_room_for() {
    let toast = Room {
        columns: 28,
        wraps: true,
    };
    let label = (Label::default().say("Could not open ").site(SITE)).say(": refused");
    assert_eq!(label.fitted(toast), label.text);
    let narrow = Room {
        columns: 25,
        ..toast
    };
    assert_eq!(label.fitted(narrow), "Could not open …: refused");
    // What is joined to the site goes to the second row with it.
    let joined = Label::default().say("From the page (").site(SITE).say(")");
    assert_eq!(
        joined.fitted(Room {
            columns: 26,
            ..toast
        }),
        "From the page (…)"
    );
}

#[test]
fn an_address_in_a_list_is_cut_after_its_site_or_names_none() {
    let address = format!("https://{SITE}:8443/a/long/path");
    for width in 0..60 {
        let said = padded_address(&address, width);
        assert_eq!(cells_of(&said), width, "{said}");
        assert!(
            said.contains(&format!("{SITE}:8443")) || !said.contains("bank"),
            "{width}: {said}"
        );
    }
    assert_eq!(padded_address(&address, 20), "https://…           ");
    assert_eq!(
        padded_address("https://a.example/", 18),
        "https://a.example/"
    );
    assert_eq!(padded_address("data:text/html,long", 10), "data:text…");
    assert_eq!(padded_site(SITE, 30), format!("{SITE}     "));
    assert_eq!(padded_site(SITE, 10), "…         ");
}

#[test]
fn an_address_s_site_is_its_host_and_port() {
    let site = |address: &'static str| &address[site_in(address)];
    assert_eq!(site("https://a.example/x://b.example"), "a.example");
    assert_eq!(site("http://127.0.0.1:8041"), "127.0.0.1:8041");
    assert_eq!(site("http://[::1]:80?q"), "[::1]:80");
    assert_eq!(site("about:blank"), "");
    let label = Label::default()
        .say("Bookmarked ")
        .address("https://a.example/x");
    assert_eq!(label.text, "Bookmarked https://a.example/x");
    assert_eq!(&label.text[label.sites[0].clone()], "a.example");
}
