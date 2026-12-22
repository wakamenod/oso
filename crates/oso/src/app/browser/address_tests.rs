//! What is made of a typed address or words.
//!
//! Must not depend on: the app or CEF; these read text only.

use super::{BOOKMARKS, HISTORY, MAX_TYPED, OPEN_PAGES, encoded, grouped, page_address, resolve};

const SEARCH: &str = "https://search.example/?q=%s";

fn made(typed: &str) -> Result<String, String> {
    resolve(typed, SEARCH)
}

#[test]
fn an_address_with_a_page_s_scheme_is_taken_as_it_is() {
    for typed in [
        "https://example.com/a?b#c",
        "HTTP://example.com",
        "data:text/html,<p>hi</p>",
        "about:blank",
    ] {
        assert_eq!(made(typed), Ok(typed.to_owned()), "{typed}");
    }
    assert_eq!(made("  https://x.org/ "), Ok("https://x.org/".into()));
}

#[test]
fn a_host_opens_over_https_and_this_machine_over_http() {
    for (typed, address) in [
        ("example.com", "https://example.com"),
        ("docs.rs/regex/latest", "https://docs.rs/regex/latest"),
        ("example.com:8443/a?b", "https://example.com:8443/a?b"),
        ("192.168.0.1", "https://192.168.0.1"),
        ("xn--r8jz45g.xn--q9jyb4c", "https://xn--r8jz45g.xn--q9jyb4c"),
        ("例え.jp", "https://例え.jp"),
        ("localhost", "http://localhost"),
        ("localhost:8080/x", "http://localhost:8080/x"),
        ("127.0.0.1:3000", "http://127.0.0.1:3000"),
        ("[::1]:8000/", "http://[::1]:8000/"),
    ] {
        assert_eq!(made(typed), Ok(address.to_owned()), "{typed}");
    }
}

#[test]
fn a_name_is_a_host_only_under_a_top_level_domain_or_with_a_port() {
    for typed in [
        "Example.COM",
        "main.rs",
        "XN--R8JZ45G.XN--Q9JYB4C",
        "printer.local",
        "wiki.internal/start",
        "app.test?x",
        "app.localhost",
        "nas.home.arpa",
        "router.lan",
        "my_nas.local",
        "Printer.LOCAL./jobs",
        "opencode.el:8080/a",
        "例え.みんな:8080",
    ] {
        assert_eq!(made(typed), Ok(format!("https://{typed}")), "{typed}");
    }
    for (typed, words) in [
        ("opencode.el", "opencode.el"),
        ("Opencode.EL", "Opencode.EL"),
        ("opencode.el/a", "opencode.el%2Fa"),
        ("index.ts", "index.ts"),
        ("snake_case.rs", "snake_case.rs"),
        ("example.com.", "example.com."),
        ("a.xn--nosuch", "a.xn--nosuch"),
        (
            "例え.みんな",
            "%E4%BE%8B%E3%81%88.%E3%81%BF%E3%82%93%E3%81%AA",
        ),
    ] {
        let address = format!("https://search.example/?q={words}");
        assert_eq!(made(typed), Ok(address), "{typed}");
    }
    assert_eq!(
        made("https://例え.みんな"),
        Ok("https://例え.みんな".into())
    );
}

#[test]
fn words_and_what_is_no_host_go_to_the_search_engine_encoded_whole() {
    for (typed, address) in [
        ("rust lifetimes", "https://search.example/?q=rust+lifetimes"),
        ("rust", "https://search.example/?q=rust"),
        ("1.5", "https://search.example/?q=1.5"),
        ("a@example.com", "https://search.example/?q=a%40example.com"),
        ("x&y=%s#z", "https://search.example/?q=x%26y%3D%25s%23z"),
        ("日本", "https://search.example/?q=%E6%97%A5%E6%9C%AC"),
        ("what is: this", "https://search.example/?q=what+is%3A+this"),
        ("-bad.com", "https://search.example/?q=-bad.com"),
        ("example.c0m", "https://search.example/?q=example.c0m"),
    ] {
        assert_eq!(made(typed), Ok(address.to_owned()), "{typed}");
    }
    assert_eq!(encoded("a-b._~"), "a-b._~");
}

#[test]
fn other_schemes_are_refused_and_named() {
    assert_eq!(
        made("mailto:a@example.com"),
        Err("The browser does not open mailto: addresses".into())
    );
    assert_eq!(
        made("FILE:///etc/passwd"),
        Err("The browser does not open file: addresses".into())
    );
    assert_eq!(
        made("javascript:alert(1)"),
        Err("The browser does not open javascript: addresses".into())
    );
    assert_eq!(
        made("about:settings"),
        Err("The browser does not open about: addresses".into())
    );
    assert_eq!(
        made("chrome://version"),
        Err("The browser does not open chrome: addresses".into())
    );
    let long = format!("{}:x", "a".repeat(40));
    assert_eq!(
        made(&long),
        Err("The browser opens http:, https:, data: and about:blank only".into())
    );
}

#[test]
fn nothing_or_too_much_opens_nothing() {
    assert_eq!(made("   "), Err("No address was read".into()));
    let long = "a ".repeat(MAX_TYPED);
    assert!(made(&long).unwrap_err().contains("at most 4096 bytes"));
}

#[test]
fn a_page_takes_web_inline_and_blank_addresses_only() {
    for taken in [
        "https://example.com/",
        "HTTP://example.com",
        "data:text/html,<p>hi</p>",
        "about:blank",
    ] {
        assert!(page_address(taken), "{taken}");
    }
    for refused in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "about:settings",
        "chrome://version",
        "mailto:a@b",
        "example.com",
        "https:example.com",
        "",
    ] {
        assert!(!page_address(refused), "{refused}");
    }
}

#[test]
fn the_prompt_s_rows_are_grouped_each_address_once_in_its_first_group() {
    let rows = [
        ("https://a.example/", "A", OPEN_PAGES),
        ("", "Blank", OPEN_PAGES),
        ("https://b.example/", "B", BOOKMARKS),
        ("https://a.example/", "A again", BOOKMARKS),
        ("https://c.example/", "C", HISTORY),
        ("https://b.example/", "B again", HISTORY),
    ];
    let items = grouped(rows.into_iter());
    let shown: Vec<(&str, &str, Option<&str>)> = (items.iter())
        .map(|item| (item.text(), item.annotation(), item.group()))
        .collect();
    assert_eq!(
        shown,
        [
            ("https://a.example/", "A", Some(OPEN_PAGES)),
            ("https://b.example/", "B", Some(BOOKMARKS)),
            ("https://c.example/", "C", Some(HISTORY)),
        ]
    );
}
