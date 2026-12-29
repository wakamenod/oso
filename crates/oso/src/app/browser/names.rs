//! What oso makes of a site's address and title (ADR 0206, B2a, B2c): a page buffer's name after
//! its address's host, in ASCII only, a title as a modeline or a list shows it, and what a page's
//! modeline says of where it is: its site and path (B2c, "A page's address in its modeline").
//!
//! Must not depend on: the pages, CEF or the editor; these read text only.
//!
//! - An address and a title are a site's text (T3): a host other than ASCII letters, digits,
//!   `.`, `-` and `_`, or an IPv6 literal, names nothing, and a title loses its control, bidi and
//!   invisible characters. A modeline's site and path show any character but printable ASCII
//!   as `%XX`, and the site in Unicode only as CEF's spoof checks gave it.
//! - No user or password in an address shows: not in the modeline, the page's buffer or the
//!   list of pages.

use std::fmt::Write as _;

use oso_core::buffer::{PageKeys, PageLine, PageMark, PageSecurity};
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
/// it, `*web: data*` and `*web: about:blank*` for those, and `*web*` when it has no such host or
/// may have been cut.
pub(super) fn buffer_name(address: &str) -> String {
    // A cut address's user could pass for its host (B2c).
    if may_be_cut(address) {
        return "*web*".to_owned();
    }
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
/// [`NOTE_BYTES`], as a terminal's title (ADR 0120).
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

/// [`shown_text`], with no bidi or invisible character either, as `*Pages*` shows a site's text.
pub(super) fn shown_plain(text: &str) -> String {
    let plain: String = text.chars().filter(|&c| !is_invisible(c)).collect();
    shown_text(&plain)
}

/// `address` as a page's buffer and the list of pages show it: without the user and the password
/// before its host, which nothing of oso shows, as the modeline does not: `http://user:pw@host/`
/// is `http://host/`, and a `blob:` address's inner one too. An address that [`may_be_cut`] in
/// its authority, where a user could stand with no host after it, shows its scheme alone.
pub(super) fn without_userinfo(address: &str) -> String {
    let Some(scheme) = scheme_of(address) else {
        return address.to_owned();
    };
    let rest = &address[scheme.len() + 1..];
    if scheme.eq_ignore_ascii_case("blob") {
        return format!("{scheme}:{}", without_userinfo(rest));
    }
    let Some(after) = rest.strip_prefix("//") else {
        return address.to_owned();
    };
    let end = after.find(['/', '?', '#', '\\']).unwrap_or(after.len());
    let (authority, path) = after.split_at(end);
    if path.is_empty() && may_be_cut(address) {
        return format!("{scheme}://…");
    }
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

/// A site's text on one line, as a prompt's label shows it: no control, bidi or invisible
/// character, white space folded, at most [`MOST_SAID`] characters, with `…` past them.
pub(in crate::app) fn one_line(text: &str) -> String {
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

/// What a page buffer's modeline says after `Page` (ADR 0206, B2c): whose it is, whether its
/// address is secure, or that its certificate was refused (B4d); its site and path as
/// [`site_and_path`] gives them, from CEF's `shown` origin, but nothing of where it is if it is
/// `withheld` from agents (ADR 0198) or its address may have been cut; its title, cleaned as a
/// terminal's is; and, while it loads, how far.
pub(super) fn page_line(page: &ShownPage<'_>) -> PageLine {
    let security = if let Some(failed) = page.failed {
        failed
    } else if page.refused {
        PageSecurity::CertificateRefused
    } else {
        match scheme_of(page.address)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("https") => PageSecurity::Https,
            Some("http" | "data") => PageSecurity::NotSecure,
            _ => PageSecurity::Unsaid,
        }
    };
    let (origin, path) = if page.withheld || may_be_cut(page.address) {
        (String::new(), String::new())
    } else {
        site_and_path(page.address, page.shown)
    };
    PageLine {
        mark: page.mark,
        security,
        origin,
        path,
        title: note_title(page.title),
        loading: page.loading,
        keys: PageKeys::Unsaid,
        // The zoom is its caller's (`zoom`); the downloads are the frame's, said by `notes`
        // for the selected window's page (ADR 0313).
        zoom: None,
        downloads: None,
    }
}

/// What [`page_line`] reads of a page.
pub(super) struct ShownPage<'a> {
    pub(super) title: &'a str,
    /// The address its main frame shows.
    pub(super) address: &'a str,
    /// CEF's short form of that address's site (`Cef::origin_for_display`), if it gave one.
    pub(super) shown: Option<&'a str>,
    pub(super) loading: Option<u8>,
    pub(super) mark: PageMark,
    pub(super) refused: bool,
    /// `failed` or `ended` while its last load failed or its renderer ended (ADR 0313), said
    /// before anything else of its security.
    pub(super) failed: Option<PageSecurity>,
    pub(super) withheld: bool,
}

/// The scheme `typed` starts with, as it is written, as `mailto` in `mailto:a@b`: a letter,
/// then letters, digits, `+`, `-` and `.`, then `:`.
pub(super) fn scheme_of(typed: &str) -> Option<&str> {
    let (scheme, _) = typed.split_once(':')?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)))
        .then_some(scheme)
}

/// Whether `address` may be what is left of a longer one: CEF's are cut at [`ADDRESS_UNITS`]
/// UTF-16 units, and a cut one's user could pass for its host.
pub(super) fn may_be_cut(address: &str) -> bool {
    address.len() >= ADDRESS_UNITS && address.encode_utf16().count() >= ADDRESS_UNITS
}

/// The site and the path of `address` as a page's modeline shows them (ADR 0206, B2c), never
/// with a user or a password, each with any character but printable ASCII as `%XX`, so that no
/// control, bidi or invisible one shows, nor a letter that passes for another. Only a host is a
/// site that keeps its end when cut; anything else of the address is in the dim path:
///
/// - `http:` and `https:`: the host and a port that is not the scheme's, and the rest; the
///   host as CEF's `shown` origin has it, in Unicode where Chromium's spoof checks find it safe,
///   if [`shown_host`] finds it of this address, else in ASCII;
/// - `about:` its plain name, as `about:blank`, and the rest in the path; `data:` its media type
///   in the path, never its data; `blob:` its inner host; `file:` its path, and
///   `chrome-extension:` its ID and path. Any other scheme shows nothing.
pub(super) fn site_and_path(address: &str, shown: Option<&str>) -> (String, String) {
    let Some(written) = scheme_of(address) else {
        return (String::new(), String::new());
    };
    let rest = &address[written.len() + 1..];
    let scheme = written.to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" => {
            let Some(after) = rest.strip_prefix("//") else {
                return (String::new(), String::new());
            };
            let end = after.find(['/', '?', '#', '\\']).unwrap_or(after.len());
            let (authority, path) = after.split_at(end);
            let host_port = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            let ascii = ascii_site(&scheme, host_port);
            let site = shown
                .and_then(|shown| shown_host(shown, &scheme, &ascii))
                .unwrap_or(ascii);
            let path = if path == "/" { "" } else { path };
            (site, escaped(path, PATH_BYTES))
        }
        "data" => {
            let kind = rest.split([',', ';']).next().unwrap_or_default();
            let part = |part: &str| {
                (1..=32).contains(&part.len())
                    && (part.bytes()).all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
            };
            let typed = kind
                .split_once('/')
                .is_some_and(|(a, b)| part(a) && part(b));
            let kind = if typed {
                kind.to_ascii_lowercase()
            } else {
                String::new()
            };
            ("data:".to_owned(), kind)
        }
        "about" => {
            let end = rest.find(['?', '#']).unwrap_or(rest.len());
            let (name, more) = rest.split_at(end);
            let plain = (1..=16).contains(&name.len())
                && (name.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'-');
            if plain {
                let name = name.to_ascii_lowercase();
                (format!("about:{name}"), escaped(more, PATH_BYTES))
            } else {
                ("about:".to_owned(), escaped(rest, PATH_BYTES))
            }
        }
        "blob" => {
            let web = scheme_of(rest).is_some_and(|inner| {
                inner.eq_ignore_ascii_case("http") || inner.eq_ignore_ascii_case("https")
            });
            let (inner, _) = site_and_path(rest, None);
            match web && !inner.is_empty() {
                true => (format!("blob:{inner}"), String::new()),
                false => ("blob:".to_owned(), String::new()),
            }
        }
        "file" => {
            let path = rest.strip_prefix("//").unwrap_or(rest);
            ("file://".to_owned(), escaped(path, PATH_BYTES))
        }
        "chrome-extension" => {
            let after = rest.strip_prefix("//").unwrap_or(rest);
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            let (id, path) = after.split_at(end);
            if id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)) {
                (
                    format!("chrome-extension://{id}"),
                    escaped(path, PATH_BYTES),
                )
            } else {
                ("chrome-extension:".to_owned(), escaped(rest, PATH_BYTES))
            }
        }
        _ => (String::new(), String::new()),
    }
}

/// The host and port of CEF's `shown` origin, `scheme://host[:port]`, if it is of `scheme` and
/// plain, no control, bidi, invisible or blank character, and none of `/`, `\`, `@`, `?`, `#`
/// and `%`, and of the same host as `ascii`, the site [`ascii_site`] gave: all ASCII, the same;
/// else the same port and as many labels, each ASCII one the same and each other where
/// `ascii` has punycode (`xn--`).
fn shown_host(shown: &str, scheme: &str, ascii: &str) -> Option<String> {
    let (given, site) = shown.split_once("://")?;
    let odd = |c: char| {
        c.is_control()
            || c.is_whitespace()
            || is_invisible(c)
            || matches!(c, '/' | '\\' | '@' | '?' | '#' | '%')
    };
    if !given.eq_ignore_ascii_case(scheme) || site.is_empty() || site.chars().any(odd) {
        return None;
    }
    if site.is_ascii() {
        return (site.to_ascii_lowercase() == ascii).then(|| ascii.to_owned());
    }
    let split = |site: &str| -> (String, String) {
        match site.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), port.to_owned()),
            None => (site.to_owned(), String::new()),
        }
    };
    let ((host, port), (ascii_host, ascii_port)) = (split(site), split(ascii));
    let (labels, ascii_labels): (Vec<_>, Vec<_>) =
        (host.split('.').collect(), ascii_host.split('.').collect());
    let same = |(label, ascii): (&&str, &&str)| {
        if label.is_ascii() {
            label.eq_ignore_ascii_case(ascii)
        } else {
            ascii.starts_with("xn--")
        }
    };
    let fits = port == ascii_port
        && labels.len() == ascii_labels.len()
        && labels.iter().zip(&ascii_labels).all(same);
    fits.then(|| site.to_owned())
}

/// `host_port`'s host in ASCII, as [`host_of`] gives it, and its port unless it is `scheme`'s;
/// escaped whole if it has no such host.
fn ascii_site(scheme: &str, host_port: &str) -> String {
    let Some(host) = host_of(&format!("{scheme}://{host_port}/")) else {
        return escaped(host_port, SCHEME_BYTES);
    };
    let after_host = if host_port.starts_with('[') {
        host_port.split_once(']').map_or("", |(_, after)| after)
    } else {
        host_port.split_once(':').map_or("", |(_, port)| port)
    };
    let port = after_host.strip_prefix(':').unwrap_or(after_host);
    let default = matches!((scheme, port), ("http", "80") | ("https", "443"));
    if port.is_empty() || default || !port.bytes().all(|b| b.is_ascii_digit()) {
        host
    } else {
        format!("{host}:{port}")
    }
}

/// `text` with each character but printable ASCII as the `%XX` of its UTF-8 bytes, at most
/// `most` bytes, never ending inside an escape.
fn escaped(text: &str, most: usize) -> String {
    let mut out = String::with_capacity(most.min(text.len().saturating_mul(3)));
    for c in text.chars() {
        let needed = if c.is_ascii_graphic() {
            1
        } else {
            3 * c.len_utf8()
        };
        if out.len() + needed > most {
            break;
        }
        if c.is_ascii_graphic() {
            out.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// The UTF-16 units at which CEF's addresses are cut (`oso_browser::Event::Address`).
const ADDRESS_UNITS: usize = 4096;
/// The most bytes of a path a modeline is given: far more than a row shows.
const PATH_BYTES: usize = 512;
/// The most bytes of a host with no plain form.
const SCHEME_BYTES: usize = 64;

#[cfg(test)]
mod tests {
    use oso_core::buffer::{PageLine, PageMark, PageSecurity};

    use super::{
        ShownPage, buffer_name, host_of, one_line, page_line, page_name, site_and_path,
        without_userinfo,
    };

    /// The core cuts a name of this shape around its site (ADR 0313, "A site is never cut, as
    /// amended"): the two keep one shape.
    #[test]
    fn a_page_s_name_is_cut_around_its_site() {
        for address in [
            "https://bank.example.evil.example/a",
            "http://[2001:db8::1]:80/",
        ] {
            let name = page_name(address, false, None);
            assert_eq!(
                oso_core::minibuffer::cut_middle(&name, 12),
                Some(("*web: ", "*")),
                "{name}"
            );
        }
    }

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

    /// The line of a page at `address`, called `title`, that CEF showed as `shown`.
    fn line(title: &str, address: &str, shown: Option<&str>) -> PageLine {
        page_line(&ShownPage {
            title,
            address,
            shown,
            loading: None,
            mark: PageMark::Own,
            refused: false,
            failed: None,
            withheld: false,
        })
    }

    #[test]
    fn a_page_s_modeline_says_whose_it_is_whether_it_is_secure_and_how_far_it_loaded() {
        let page = |address, loading, mark, refused| {
            page_line(&ShownPage {
                title: "T",
                address,
                shown: None,
                loading,
                mark,
                refused,
                failed: None,
                withheld: false,
            })
        };
        let loading = page("https://example.com/", Some(40), PageMark::Own, false);
        assert_eq!(
            (loading.security, loading.loading),
            (PageSecurity::Https, Some(40))
        );
        let security = |address| page(address, None, PageMark::Own, false).security;
        assert_eq!(security("http://example.com/"), PageSecurity::NotSecure);
        assert_eq!(security("data:text/html,x"), PageSecurity::NotSecure);
        assert_eq!(security("about:blank"), PageSecurity::Unsaid);
        let refused = page("HTTPS://x/", None, PageMark::Own, true);
        assert_eq!(refused.security, PageSecurity::CertificateRefused);
        // A failure says so before anything else of its security (ADR 0313).
        for failed in [PageSecurity::Failed, PageSecurity::Ended] {
            let line = page_line(&ShownPage {
                title: "T",
                address: "https://x/",
                shown: None,
                loading: None,
                mark: PageMark::Own,
                refused: true,
                failed: Some(failed),
                withheld: false,
            });
            assert_eq!(line.security, failed);
        }
        let lent = page("https://docs.rs/", None, PageMark::Lent, false);
        assert_eq!(lent.mark, PageMark::Lent);
    }

    #[test]
    fn a_title_loses_its_bidi_invisible_and_control_characters_and_is_cut() {
        assert_eq!(
            line("a\u{202e}b\u{200b}c\nd", "https://x/", None).title,
            "abcd"
        );
        let long = "é".repeat(300);
        assert!(line(&long, "about:blank", None).title.len() <= 256);
    }

    #[test]
    fn a_site_shows_its_host_and_port_and_never_a_user_or_password() {
        let site = |address| site_and_path(address, None);
        assert_eq!(
            site("https://github.com/rust-lang/rust/pull/1?a=b#c"),
            ("github.com".into(), "/rust-lang/rust/pull/1?a=b#c".into())
        );
        assert_eq!(
            site("https://Example.COM/"),
            ("example.com".into(), String::new())
        );
        assert_eq!(
            site("http://user:pw@127.0.0.1:8765/a"),
            ("127.0.0.1:8765".into(), "/a".into())
        );
        assert_eq!(
            site("https://a.example:443/"),
            ("a.example".into(), String::new())
        );
        assert_eq!(
            site("http://a.example:80"),
            ("a.example".into(), String::new())
        );
        assert_eq!(
            site("https://[::1]:8443/x"),
            ("[::1]:8443".into(), "/x".into())
        );
        assert_eq!(
            site("https://a.example#top"),
            ("a.example".into(), "#top".into())
        );
        // A host CEF did not make plain is escaped, never shown as it is.
        assert_eq!(site("https://a\u{202e}b/").0, "a%E2%80%AEb");
    }

    #[test]
    fn a_cut_address_shows_nothing_of_where_it_is() {
        // Cut before its `@`, its user would pass for its host.
        let user = format!("{}accounts.example.com", "a.".repeat(2040));
        let cut = format!("https://{user}");
        assert!(cut.encode_utf16().count() >= 4096);
        let line = line("T", &cut, None);
        assert_eq!((line.origin.as_str(), line.path.as_str()), ("", ""));
        assert_eq!(line.security, PageSecurity::Https);
        assert_eq!(buffer_name(&cut), "*web*");
        let whole = format!("https://{}x.example/", "a.".repeat(100));
        assert_ne!(line_of(&whole).origin, "");
    }

    #[test]
    fn an_address_s_user_and_password_never_show() {
        let shown = |address| without_userinfo(address);
        assert_eq!(
            shown("http://user:pw@127.0.0.1:8765/a?q=1"),
            "http://127.0.0.1:8765/a?q=1"
        );
        assert_eq!(shown("https://user@a.example"), "https://a.example");
        // The last `@` before the path ends the user, as a browser parses it.
        assert_eq!(
            shown("https://a@b@c.example/x@y?z@w#v@u"),
            "https://c.example/x@y?z@w#v@u"
        );
        assert_eq!(
            shown("blob:https://u:p@a.example/1234"),
            "blob:https://a.example/1234"
        );
        assert_eq!(shown("ftp://u:p@a.example/f"), "ftp://a.example/f");
        // Addresses with no authority are as they were.
        for plain in [
            "about:blank",
            "data:text/plain,a@b",
            "mailto:a@b.example",
            "file:///a@b",
        ] {
            assert_eq!(shown(plain), plain);
        }
        assert_eq!(shown("https://a.example/"), "https://a.example/");
        // Cut in its authority, a user may have no host after it: the scheme alone.
        let cut = format!("https://u:{}", "p".repeat(5000));
        assert_eq!(shown(&cut), "https://…");
        let long = format!("https://a.example/{}", "p".repeat(5000));
        assert_eq!(shown(&long), long);
    }

    fn line_of(address: &str) -> PageLine {
        line("T", address, None)
    }

    #[test]
    fn a_path_shows_any_but_printable_ascii_escaped_and_is_cut() {
        let path = |address| site_and_path(address, None).1;
        assert_eq!(path("https://a.example/a b"), "/a%20b");
        assert_eq!(
            path("https://a.example/\u{202e}gpj.exe"),
            "/%E2%80%AEgpj.exe"
        );
        assert_eq!(path("https://a.example/\u{200b}\u{7}"), "/%E2%80%8B%07");
        assert_eq!(
            path("https://a.example/ｐａｙ"),
            "/%EF%BD%90%EF%BD%81%EF%BD%99"
        );
        let long = path(&format!("https://a.example/{}", "\u{e9}".repeat(400)));
        assert!(long.len() <= 512 && long.ends_with("%A9"), "{long}");
    }

    #[test]
    fn other_schemes_show_their_kind_bright_and_the_rest_dim() {
        let site = |address| site_and_path(address, None);
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            site("data:text/html;base64,aHR0cHM6Ly9iYW5rLmNvbQ=="),
            pair("data:", "text/html")
        );
        // A data address's text never shows, nor a media type that is not one.
        assert_eq!(site("data:,https://bank.example/login"), pair("data:", ""));
        assert_eq!(site("data:accounts.example.com,x"), pair("data:", ""));
        assert_eq!(site("about:blank"), pair("about:blank", ""));
        assert_eq!(
            site("about:blank#x/accounts.example.com"),
            pair("about:blank", "#x/accounts.example.com")
        );
        assert_eq!(site("about:a.b/c"), pair("about:", "a.b/c"));
        assert_eq!(
            site("blob:https://a.example/1234-5678"),
            pair("blob:a.example", "")
        );
        assert_eq!(site("blob:null/1234"), pair("blob:", ""));
        assert_eq!(
            site("blob:http://a.example:8080/1"),
            pair("blob:a.example:8080", "")
        );
        assert_eq!(site("blob:about:blank"), pair("blob:", ""));
        assert_eq!(
            site("file:///tmp/a%20b.pdf"),
            pair("file://", "/tmp/a%20b.pdf")
        );
        assert_eq!(
            site("chrome-extension://abcdefghijklmnopabcdefghijklmnop/popup.html"),
            pair(
                "chrome-extension://abcdefghijklmnopabcdefghijklmnop",
                "/popup.html"
            )
        );
        assert_eq!(
            site("chrome-extension://accounts.example.com/x"),
            pair("chrome-extension:", "//accounts.example.com/x")
        );
        assert_eq!(site("view-source:https://a.example/"), pair("", ""));
        assert_eq!(site("accounts.example.com:x"), pair("", ""));
        assert_eq!(site("no scheme"), pair("", ""));
    }

    #[test]
    fn cef_s_site_shows_where_it_is_plain_and_of_this_address() {
        let site = |address, shown| site_and_path(address, Some(shown)).0;
        // Unicode where Chromium found it safe.
        assert_eq!(
            site("https://xn--r8jz45g.jp/", "https://例え.jp"),
            "例え.jp"
        );
        assert_eq!(
            site("https://a.xn--r8jz45g.jp:8443/", "https://a.例え.jp:8443"),
            "a.例え.jp:8443"
        );
        assert_eq!(
            site("http://127.0.0.1:8765/", "http://127.0.0.1:8765"),
            "127.0.0.1:8765"
        );
        // Anything odd, or of another host, and the ASCII host stays.
        for odd in [
            "https://例\u{202e}え.jp",
            "https://例\u{200b}え.jp",
            "https://user@例え.jp",
            "https://例え.jp/path",
            "http://例え.jp",
            "https://例 え.jp",
            "https://",
            "例え.jp",
            "https://other.example",
            "https://例え.com",
            "https://a.例え.jp",
            "https://例え.jp:8443",
            "https://例え",
        ] {
            assert_eq!(
                site("https://xn--r8jz45g.jp/", odd),
                "xn--r8jz45g.jp",
                "{odd}"
            );
        }
    }

    #[test]
    fn a_withheld_page_s_modeline_says_nothing_of_where_it_is() {
        let line = page_line(&ShownPage {
            title: "T",
            address: "https://a.example/secret/path",
            shown: Some("https://a.example"),
            loading: None,
            mark: PageMark::Own,
            refused: false,
            failed: None,
            withheld: true,
        });
        assert_eq!((line.origin.as_str(), line.path.as_str()), ("", ""));
        assert_eq!(
            (line.security, line.title.as_str()),
            (PageSecurity::Https, "T")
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
