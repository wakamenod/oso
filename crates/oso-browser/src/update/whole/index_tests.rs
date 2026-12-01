//! The tests of reading the index of dists, on sample text.
//!
//! Must not depend on: the network, the keychain or the file system.

use super::{LIMIT, parse};

const CEF: &str = "146.0.6+gabcdef0+chromium-146.0.7680.65";

fn sha() -> String {
    "a".repeat(64)
}

fn line(n: u32) -> String {
    format!("dist {n} 0.1.0 {CEF} 157286400 {} 123456 2026-12-02", sha())
}

fn index(lines: &[String]) -> Vec<u8> {
    let mut text = String::from("oso-dists 1\n");
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.into_bytes()
}

#[test]
fn an_index_lists_its_builds_in_rising_n() {
    let builds = parse(&index(&[line(3), line(7)])).unwrap();
    let numbers: Vec<u32> = builds.iter().map(|b| b.number).collect();
    assert_eq!(numbers, [3, 7]);
    let last = &builds[1];
    assert_eq!(last.version, "0.1.0");
    assert_eq!(last.cef.as_str(), CEF);
    assert_eq!(last.size, 157_286_400);
    assert_eq!(last.sha256, sha());
    assert_eq!(last.asset, 123_456);
    assert_eq!(parse(b"oso-dists 1\n").unwrap(), []);
}

#[test]
fn the_largest_size_and_asset_are_taken() {
    let text = format!(
        "dist 1 0.1.0 {CEF} 629145600 {} 18446744073709551615 2026-12-02",
        sha()
    );
    let builds = parse(&index(&[text])).unwrap();
    assert_eq!(builds[0].size, 629_145_600);
    assert_eq!(builds[0].asset, u64::MAX);
}

#[test]
fn one_line_that_does_not_fit_makes_the_whole_index_unread() {
    let bad = [
        // N
        format!("dist 05 0.1.0 {CEF} 1 {} 1 2026-12-02", sha()),
        format!("dist 1234567890 0.1.0 {CEF} 1 {} 1 2026-12-02", sha()),
        format!("dist 0 0.1.0 {CEF} 1 {} 1 2026-12-02", sha()),
        // the version, the CEF
        format!("dist 8 0.1.0a {CEF} 1 {} 1 2026-12-02", sha()),
        format!("dist 8 0.1 {CEF} 1 {} 1 2026-12-02", sha()),
        format!("dist 8 0.1.0 146.0.6 1 {} 1 2026-12-02", sha()),
        // the size
        format!("dist 8 0.1.0 {CEF} 629145601 {} 1 2026-12-02", sha()),
        format!("dist 8 0.1.0 {CEF} 0 {} 1 2026-12-02", sha()),
        // the SHA-256
        format!("dist 8 0.1.0 {CEF} 1 {} 1 2026-12-02", "A".repeat(64)),
        format!("dist 8 0.1.0 {CEF} 1 abc 1 2026-12-02"),
        // the asset, the date
        format!("dist 8 0.1.0 {CEF} 1 {} 0 2026-12-02", sha()),
        format!(
            "dist 8 0.1.0 {CEF} 1 {} 18446744073709551616 2026-12-02",
            sha()
        ),
        format!("dist 8 0.1.0 {CEF} 1 {} 1 2026/12/02", sha()),
        // the fields
        format!("{} x", line(8)),
        format!("dist  8 0.1.0 {CEF} 1 {} 1 2026-12-02", sha()),
        format!("build 8 0.1.0 {CEF} 1 {} 1 2026-12-02", sha()),
        String::new(),
    ];
    for bad in bad {
        let result = parse(&index(&[line(3), bad.clone()]));
        assert_eq!(
            result,
            Err("line 3 of the index does not fit".to_owned()),
            "{bad:?}"
        );
    }
}

#[test]
fn an_index_out_of_order_or_with_an_n_twice_is_unread() {
    assert_eq!(
        parse(&index(&[line(7), line(3)])),
        Err("dist-3 is not above the line before it in the index".to_owned())
    );
    assert_eq!(
        parse(&index(&[line(3), line(3)])),
        Err("dist-3 is not above the line before it in the index".to_owned())
    );
}

#[test]
fn an_index_of_another_form_is_unread() {
    let refused = |text: &[u8], why: &str| assert_eq!(parse(text), Err(why.to_owned()));
    refused(
        format!("{}\n", line(3)).as_bytes(),
        "the index does not start with `oso-dists 1`",
    );
    refused(b"", "the index does not end with a newline");
    refused(
        format!("oso-dists 1\n{}", line(3)).as_bytes(),
        "the index does not end with a newline",
    );
    refused(
        b"oso-dists 1\r\n",
        "the index holds a byte that is not printable ASCII",
    );
    refused(
        format!("oso-dists 1\n{}\t\n", line(3)).as_bytes(),
        "the index holds a byte that is not printable ASCII",
    );
    refused(
        "oso-dists 1\n\u{e9}\n".as_bytes(),
        "the index holds a byte that is not printable ASCII",
    );
    refused(
        b"oso-dists 2\n",
        "the index does not start with `oso-dists 1`",
    );
    let huge = vec![b'x'; usize::try_from(LIMIT).unwrap() + 1];
    refused(&huge, "the index is too large");
}
