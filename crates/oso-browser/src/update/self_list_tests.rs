//! The tests of reading `self-builds.txt` and `cef-self.txt`.
//!
//! Must not depend on: the network or the disk.

use super::{COMPILED, Published, anchor, find, parse, parse_index};

const VERSION: &str = "160.0.2+g958fac9+chromium-160.0.8195.7";
const SHA: &str = "76160fa44b473f65193dc5a607b0aa73c74322739ddefbec8ee0f7cd4c0eee47";

fn line(version: &str, size: u64, sha: &str, built: &str, expires: &str) -> String {
    format!(
        "self {version} 13300 15800 cef_binary_{version}_macosarm64_minimal.tar.bz2 {size} {sha} {built} {expires}"
    )
}

fn good() -> String {
    line(
        VERSION,
        143_729_714,
        SHA,
        "2026-12-11T05:17:54Z",
        "2027-01-10",
    )
}

#[test]
fn the_file_compiled_in_parses() {
    parse(COMPILED).unwrap();
}

#[test]
fn a_line_is_read_strictly() {
    let lines = parse(&format!("# a comment\n\n{}\n", good())).unwrap();
    assert_eq!(lines.len(), 1);
    let read = &lines[0];
    assert_eq!(read.version.as_str(), VERSION);
    assert_eq!(read.size, 143_729_714);
    assert!(read.serves(15800) && !read.serves(15801));
    // 2027-01-10 is day 20_828: still taken that day, not the next.
    assert_eq!(read.expires, 20_828);
    assert!(!read.expired(20_828) && read.expired(20_829));
    assert_eq!(read.entry().listed, read.built);
    assert_eq!(anchor(&lines, VERSION, SHA), Some(read));
    assert_eq!(anchor(&lines, VERSION, &"0".repeat(64)), None);

    let other = "161.0.1+gabcdef0+chromium-161.0.8200.1";
    for broken in [
        good().replace("self ", "cef "),
        good().replace("13300 15800", "15800 13300"),
        good().replace("13300", "1330"),
        good().replace("_minimal.tar.bz2", ".tar.bz2"),
        good().replace(
            &format!("cef_binary_{VERSION}"),
            &format!("cef_binary_{other}"),
        ),
        good().replace("143729714", "0"),
        good().replace("143729714", "0143729714"),
        good().replace("143729714", "419430401"),
        good().replace(SHA, &SHA.to_uppercase()),
        good().replace("2027-01-10", "2027-01-11"),
        good().replace("2027-01-10", "2026-12-10"),
        good().replace("2027-01-10", "2027-1-10"),
        good().replace("05:17:54Z", "05:17:54"),
        format!("{} ", good()),
        format!("{}\u{e9}", good()),
    ] {
        assert!(parse(&broken).is_err(), "{broken}");
    }
    let twice = format!("{}\n{}\n", good(), good().replace(SHA, &"a".repeat(64)));
    assert!(parse(&twice).unwrap_err().contains("two lines"));
}

#[test]
fn the_index_is_read_strictly_and_must_agree_with_the_compiled_line() {
    let lines = parse(&good()).unwrap();
    let published = format!("self {VERSION} 143729714 {SHA} 555 2026-12-12");
    let index = parse_index(&format!("oso-cef-self 1\n{published}\n")).unwrap();
    assert_eq!(
        index,
        [Published {
            version: VERSION.to_owned(),
            size: 143_729_714,
            sha256: SHA.to_owned(),
            asset: 555,
        }]
    );
    assert_eq!(find(&index, &lines[0]).unwrap().asset, 555);
    assert_eq!(
        find(&[], &lines[0]).unwrap_err(),
        format!("CEF {VERSION} is not published in the private repository yet")
    );
    let other_size = parse_index(&format!(
        "oso-cef-self 1\n{}\n",
        published.replace("143729714", "143729715")
    ))
    .unwrap();
    assert!(
        find(&other_size, &lines[0])
            .unwrap_err()
            .contains("is not the line compiled into oso")
    );

    assert_eq!(parse_index("oso-cef-self 1\n").unwrap(), []);
    for broken in [
        String::new(),
        format!("{published}\n"),
        format!("oso-cef-self 2\n{published}\n"),
        format!("oso-cef-self 1\n{published}\n{published}\n"),
        format!("oso-cef-self 1\n{published}\n\n"),
        format!("oso-cef-self 1\n{}\n", published.replace(" 555 ", " 0555 ")),
        format!(
            "oso-cef-self 1\n{}\n",
            published.replace(" 555 ", " 123456789012345678901 ")
        ),
        format!(
            "oso-cef-self 1\n{}\n",
            published.replace("2026-12-12", "2026-12-1")
        ),
        format!("oso-cef-self 1\n{published} extra\n"),
        format!("oso-cef-self 1\n{}\n", "#".repeat(70_000)),
    ] {
        assert!(parse_index(&broken).is_err(), "{broken}");
    }
}
