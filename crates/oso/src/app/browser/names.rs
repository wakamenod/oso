//! What oso makes of a site's address and title (ADR 0206, B2a, B2c): a page buffer's name after
//! its address's host, in ASCII only, and a title as a modeline or a list shows it.
//!
//! Must not depend on: the pages, CEF or the editor; these read text only.
//!
//! - An address and a title are a site's text (T3): a host other than ASCII letters, digits,
//!   `.`, `-` and `_`, or an IPv6 literal, names nothing, and a title loses its control, bidi and
//!   invisible characters.

use oso_core::display_map::cell::is_invisible;

/// The name of a page buffer for `address`: `*web*` alone if the page is `withheld` from agents
/// (ADR 0198), whatever it shows; else `*web: <extension>*` for a loaded extension's page (B5),
/// else after its host, as [`buffer_name`] says.
pub(super) fn page_name(address: &str, withheld: bool, extension: Option<&str>) -> String {
    match extension {
        _ if withheld => "*web*".to_owned(),
        Some(title) => format!("*web: {title}*"),
        None => buffer_name(address),
    }
}

/// The name of a page buffer for `address`: `*web: HOST*` after its host in ASCII, as CEF gives
/// it, `*web: data*` and `*web: about:blank*` for those, and `*web*` when it has no such host.
pub(super) fn buffer_name(address: &str) -> String {
    host_of(address).map_or_else(|| "*web*".to_owned(), |host| format!("*web: {host}*"))
}

/// The host of `address`, lowercased, without its user, its password or its port; only one of
/// ASCII letters, digits, `.`, `-` and `_`, or an IPv6 literal in brackets.
pub(super) fn host_of(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "data" => return Some("data".into()),
        "about" => return Some(address.to_ascii_lowercase()),
        "http" | "https" => {}
        _ => return None,
    }
    let rest = rest.strip_prefix("//")?;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if host_port.starts_with('[') {
        &host_port[..=host_port.find(']')?]
    } else {
        host_port
            .split_once(':')
            .map_or(host_port, |(host, _)| host)
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let ipv6 = |c: char| c.is_ascii_hexdigit() || matches!(c, '[' | ']' | ':' | '.');
    let fits = host.chars().all(plain) || (host.starts_with('[') && host.chars().all(ipv6));
    (!host.is_empty() && fits).then(|| host.to_ascii_lowercase())
}

/// A site's title as a modeline takes it: no control, bidi or invisible characters, at most
/// [`NOTE_BYTES`], as `Editor::set_mode_note` asks.
pub(super) fn note_title(title: &str) -> String {
    let mut out = String::new();
    let kept = title
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible(c));
    for c in kept {
        if out.len() + c.len_utf8() > NOTE_BYTES {
            break;
        }
        out.push(c);
    }
    out.trim().to_owned()
}

/// A site's text as a buffer shows it on one line: control characters become spaces.
pub(super) fn shown_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A site's text on one line, as a prompt's label shows it: no control, bidi or invisible
/// character, white space folded, at most [`MOST_SAID`] characters, with `…` past them.
pub(super) fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for c in text.chars().filter(|&c| !is_invisible(c)) {
        let c = if c.is_control() || c.is_whitespace() {
            ' '
        } else {
            c
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if count == MOST_SAID {
            out.push('…');
            break;
        }
        out.push(c);
        count += 1;
    }
    out.trim_end().to_owned()
}

/// The most characters of a site's text a prompt's label shows.
const MOST_SAID: usize = 300;

/// The most bytes of a title a modeline is given, as of a terminal's (ADR 0120).
const NOTE_BYTES: usize = 256;

/// What a page buffer's modeline says after `Page`: its `title`, cleaned as a terminal's is,
/// whether its `address` is `https` or `not secure`, and, while it loads, how far; first,
/// `mark`, if any: `agent` for an agent's page (B6a), `lent` for one lent to an agent (B6c).
pub(super) fn page_note(title: &str, address: &str, loading: Option<u8>, mark: &str) -> String {
    let mut parts = Vec::new();
    if !mark.is_empty() {
        parts.push(mark.to_owned());
    }
    let title = note_title(title);
    if !title.is_empty() {
        parts.push(title);
    }
    let scheme = address
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https") => parts.push("https".into()),
        Some("http" | "data") => parts.push("not secure".into()),
        _ => {}
    }
    if let Some(percent) = loading {
        parts.push(format!("loading {percent}%"));
    }
    parts.join("  ")
}

#[cfg(test)]
mod tests {
    use super::{buffer_name, host_of, one_line, page_name, page_note};

    #[test]
    fn a_withheld_page_s_name_says_nothing_of_where_it_is() {
        assert_eq!(
            page_name("http://127.0.0.1:8765/", false, None),
            "*web: 127.0.0.1*"
        );
        assert_eq!(page_name("http://127.0.0.1:8765/", true, None), "*web*");
        assert_eq!(
            page_name("chrome-extension://a/", false, Some("Ext")),
            "*web: Ext*"
        );
        assert_eq!(
            page_name("chrome-extension://a/", true, Some("Ext")),
            "*web*"
        );
    }

    #[test]
    fn a_page_s_modeline_says_its_title_whether_it_is_secure_and_how_far_it_loaded() {
        assert_eq!(
            page_note("Example", "https://example.com/", Some(40), ""),
            "Example  https  loading 40%"
        );
        assert_eq!(page_note("", "http://example.com/", None, ""), "not secure");
        assert_eq!(
            page_note("T", "data:text/html,x", None, ""),
            "T  not secure"
        );
        assert_eq!(page_note("", "about:blank", None, ""), "");
        // A site's bidi, invisible and control characters never reach the modeline.
        assert_eq!(
            page_note("a\u{202e}b\u{200b}c\nd", "HTTPS://x/", None, ""),
            "abcd  https"
        );
        let long = "é".repeat(300);
        assert!(page_note(&long, "about:blank", None, "").len() <= 256);
        // An agent's page says so first, and so does one lent to an agent.
        assert_eq!(
            page_note("T", "https://docs.rs/", None, "agent"),
            "agent  T  https"
        );
        assert_eq!(
            page_note("T", "https://docs.rs/", None, "lent"),
            "lent  T  https"
        );
    }

    #[test]
    fn a_site_s_text_shows_on_one_plain_line() {
        assert_eq!(one_line("  Hello\n\tworld\u{7} "), "Hello world");
        assert_eq!(one_line("a\u{202e}b\u{200b}c"), "abc");
        let cut = one_line(&"x".repeat(400));
        assert!(cut.ends_with('…') && cut.chars().count() == 301, "{cut}");
    }

    #[test]
    fn a_page_buffer_is_named_after_its_host_in_ascii() {
        assert_eq!(
            buffer_name("https://Example.COM/a?b#c"),
            "*web: example.com*"
        );
        assert_eq!(
            buffer_name("http://user:pw@example.com:8080/"),
            "*web: example.com*"
        );
        assert_eq!(
            buffer_name("https://xn--r8jz45g.jp/"),
            "*web: xn--r8jz45g.jp*"
        );
        assert_eq!(buffer_name("https://[::1]:8443/"), "*web: [::1]*");
        assert_eq!(buffer_name("data:text/html,<p>hi</p>"), "*web: data*");
        assert_eq!(buffer_name("about:blank"), "*web: about:blank*");
        // A host that is not ASCII waits for the one CEF gives.
        assert_eq!(buffer_name("https://例え.jp/"), "*web*");
        assert_eq!(host_of("https:///path"), None);
        assert_eq!(host_of("https://a b/"), None);
        assert_eq!(
            host_of("https://evil.com\\@good.com/"),
            Some("evil.com".into())
        );
        assert_eq!(host_of("file:///etc"), None);
    }
}
