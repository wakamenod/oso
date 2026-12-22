//! Which top-level domains make a typed name an address (ADR 0206, B4a): those in the DNS root
//! zone, from IANA's list as `third-party.md` keeps it, and those kept out of the root zone for
//! private or special use, so that such a name is never sent to a search engine.
//!
//! Must not depend on: the app or CEF; this reads text only.

/// IANA's list, byte for byte: a comment line with its version, then one domain a line.
const ROOT_ZONE: &str = include_str!("tlds-alpha-by-domain.txt");

/// The top-level domains of IANA's "Special-Use Domain Names" registry (RFC 6761).
const SPECIAL_USE: [&str; 7] = [
    "alt",
    "example",
    "invalid",
    "local",
    "localhost",
    "onion",
    "test",
];

/// Those private networks use, as RFC 6762's appendix G lists them. ICANN's board reserved
/// `internal` for it (resolution 2024.07.29.06).
const PRIVATE_NETWORKS: [&str; 6] = ["corp", "home", "internal", "intranet", "lan", "private"];

/// Whether `label`, a name's last, is in the root zone, in either case. One typed in Unicode is
/// not matched with its `xn--` form.
pub(super) fn in_root_zone(label: &str) -> bool {
    (ROOT_ZONE.lines().filter(|line| !line.starts_with('#')))
        .any(|domain| domain.eq_ignore_ascii_case(label))
}

/// Whether `label`, a name's last, is kept out of the root zone for private or special use, in
/// either case: such a name is never searched for.
pub(super) fn is_reserved(label: &str) -> bool {
    (SPECIAL_USE.iter().chain(&PRIVATE_NETWORKS)).any(|domain| domain.eq_ignore_ascii_case(label))
}

#[cfg(test)]
mod tests {
    use super::{PRIVATE_NETWORKS, ROOT_ZONE, SPECIAL_USE, in_root_zone, is_reserved};

    #[test]
    fn the_list_is_a_version_line_and_one_domain_a_line() {
        let mut lines = ROOT_ZONE.lines();
        assert!(lines.next().unwrap().starts_with("# Version "));
        let domains: Vec<&str> = lines.collect();
        assert!(domains.len() > 1000, "{}", domains.len());
        for domain in domains {
            let plain = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-';
            assert!(!domain.is_empty() && domain.bytes().all(plain), "{domain}");
        }
    }

    #[test]
    fn listed_and_reserved_domains_match_in_either_case() {
        for label in ["com", "COM", "rs", "xn--q9jyb4c", "XN--Q9JYB4C"] {
            assert!(in_root_zone(label) && !is_reserved(label), "{label}");
        }
        for label in SPECIAL_USE.into_iter().chain(PRIVATE_NETWORKS) {
            assert!(is_reserved(label) && !in_root_zone(label), "{label}");
            assert!(is_reserved(&label.to_uppercase()), "{label}");
        }
        for label in ["", "el", "ts", "xn--nosuch", "みんな", "# Version"] {
            assert!(!in_root_zone(label) && !is_reserved(label), "{label}");
        }
    }
}
