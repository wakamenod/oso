//! The sites that go to Brave (ADR 0206, "Browsing", B4f): `[browser] brave_sites`, which oso
//! gives with [`crate::Cef::set_brave_sites`]. A page's main frame never loads one, nor does a
//! new window of a page's; CEF is stopped, and oso told, which opens it in Brave after the
//! person's click or key and refuses it otherwise.
//!
//! Must not depend on: `runtime` or CEF's types; this reads only text.
//!
//! - A site is a host in ASCII, lowercased; it takes its subdomains too, as `example.com` does
//!   `www.example.com`, but not `badexample.com`.
//! - Only an `http:` or `https:` address has a host that goes: another scheme stays as the
//!   rest of oso's rules say.

/// The host of `address`, lowercased, if it is an `http:` or `https:` one whose host
/// `sites` list, itself or as a subdomain of one.
pub fn brave_site(address: &str, sites: &[String]) -> Option<String> {
    if sites.is_empty() {
        return None;
    }
    let host = web_host(address)?;
    let listed = sites.iter().any(|site| {
        host == *site
            || (host.len() > site.len()
                && host.ends_with(site.as_str())
                && host.as_bytes()[host.len() - site.len() - 1] == b'.')
    });
    listed.then_some(host)
}

/// The host of an `http:` or `https:` `address`, lowercased, without a user, a port or a
/// trailing dot; an IPv6 one keeps its brackets.
fn web_host(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next()?
    } else {
        authority.split(':').next()?
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::brave_site;

    fn sites(list: &[&str]) -> Vec<String> {
        list.iter().map(|&site| site.to_owned()).collect()
    }

    #[test]
    fn a_listed_host_and_its_subdomains_go_to_brave() {
        let listed = sites(&["example.com", "localhost", "[::1]"]);
        for (address, host) in [
            ("https://example.com/", "example.com"),
            ("http://www.example.com/a?b#c", "www.example.com"),
            ("HTTPS://Mail.Example.COM.", "mail.example.com"),
            ("https://user:pw@example.com:8443/x", "example.com"),
            ("http://localhost:8765/a.html", "localhost"),
            ("http://[::1]:8443/", "[::1]"),
        ] {
            assert_eq!(
                brave_site(address, &listed).as_deref(),
                Some(host),
                "{address}"
            );
        }
        for address in [
            "https://badexample.com/",
            "https://example.com.evil.test/",
            "https://evil.test/example.com",
            "https://evil.test/?u=https://example.com",
            "https://evil.test#@example.com",
            "http://127.0.0.1:8765/",
            "data:text/html,https://example.com/",
            "about:blank",
            "chrome-extension://example.com/",
            "https://",
            "",
        ] {
            assert_eq!(brave_site(address, &listed), None, "{address}");
        }
        assert_eq!(brave_site("https://example.com/", &[]), None);
    }
}
