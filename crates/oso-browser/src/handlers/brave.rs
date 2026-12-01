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
//! - While sites are listed, an `http:` or `https:` address that cannot be checked is refused,
//!   opened neither in oso nor in Brave: one cut before its host ended, or one with a user or
//!   a password.

/// Where an address goes, by `[browser] brave_sites`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Rule {
    /// It stays in oso.
    Oso,
    /// Its host, listed, goes to Brave.
    Brave(String),
    /// It could not be checked, so goes nowhere.
    Unchecked,
}

/// The host of `address`, lowercased, if it is an `http:` or `https:` one whose host
/// `sites` list, itself or as a subdomain of one, and that has no user or password.
pub fn brave_site(address: &str, sites: &[String]) -> Option<String> {
    match rule(address, sites, true) {
        Rule::Brave(host) => Some(host),
        Rule::Oso | Rule::Unchecked => None,
    }
}

/// Where `address` goes; `whole` if it is all of the address, else its start.
pub(crate) fn rule(address: &str, sites: &[String], whole: bool) -> Rule {
    if sites.is_empty() {
        return Rule::Oso;
    }
    let Some((scheme, rest)) = address.split_once("://") else {
        return Rule::Oso;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Rule::Oso;
    }
    let end = rest.find(['/', '?', '#', '\\']);
    if end.is_none() && !whole {
        return Rule::Unchecked;
    }
    let authority = &rest[..end.unwrap_or(rest.len())];
    if authority.contains('@') {
        return Rule::Unchecked;
    }
    let Some(host) = web_host(authority) else {
        return Rule::Oso;
    };
    let listed = sites.iter().any(|site| {
        host == *site
            || (host.len() > site.len()
                && host.ends_with(site.as_str())
                && host.as_bytes()[host.len() - site.len() - 1] == b'.')
    });
    if listed { Rule::Brave(host) } else { Rule::Oso }
}

/// The host of an address's `authority`, which has no user, lowercased, without a port or a
/// trailing dot; an IPv6 one keeps its brackets.
pub(crate) fn web_host(authority: &str) -> Option<String> {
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
    use super::{Rule, brave_site, rule};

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
            ("https://example.com:8443/x", "example.com"),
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

    #[test]
    fn an_address_with_a_user_or_a_password_is_refused_while_sites_are_listed() {
        let listed = sites(&["example.com"]);
        for address in [
            "https://user:pw@example.com:8443/x",
            "https://user@example.com/",
            "https://user@evil.test/",
            "http://example.com@evil.test",
            "https://:@evil.test/?a",
        ] {
            assert_eq!(rule(address, &listed, true), Rule::Unchecked, "{address}");
            assert_eq!(brave_site(address, &listed), None, "{address}");
        }
        assert_eq!(
            rule("https://evil.test/@example.com", &listed, true),
            Rule::Oso
        );
        assert_eq!(
            rule("https://evil.test?@example.com", &listed, true),
            Rule::Oso
        );
        assert_eq!(rule("https://user@example.com/", &[], true), Rule::Oso);
    }

    #[test]
    fn a_start_cut_before_its_host_ended_is_refused() {
        let listed = sites(&["example.com"]);
        let long = "a".repeat(5000);
        for start in [
            format!("https://{long}"),
            "https://www.example.co".to_owned(),
            "https://example.com".to_owned(),
            format!("http://{long}:pw"),
        ] {
            assert_eq!(rule(&start, &listed, false), Rule::Unchecked, "{start}");
        }
        assert_eq!(
            rule(&format!("https://example.com/?q={long}"), &listed, false),
            Rule::Brave("example.com".into())
        );
        assert_eq!(
            rule(&format!("https://evil.test/{long}"), &listed, false),
            Rule::Oso
        );
        assert_eq!(
            rule(&format!("data:text/html,{long}"), &listed, false),
            Rule::Oso
        );
        assert_eq!(rule(&format!("https://{long}"), &[], false), Rule::Oso);
        assert_eq!(
            rule("https://example.com", &listed, true),
            Rule::Brave("example.com".into())
        );
    }

    #[test]
    fn a_typed_address_with_a_user_stays_out_of_brave_and_its_frame_refuses_it() {
        let listed = sites(&["example.com"]);
        // oso's own addresses, typed or from a link, go to Brave only with `brave_site`: this
        // one is left to the page, whose main frame then reads it whole and refuses it.
        let typed = "https://user@example.com/";
        assert_eq!(brave_site(typed, &listed), None);
        assert_eq!(rule(typed, &listed, true), Rule::Unchecked);
    }
}
