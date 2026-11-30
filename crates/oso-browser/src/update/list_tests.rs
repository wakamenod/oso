//! The tests of reading the list and choosing from it.
//!
//! Must not depend on: the network; nothing here is fetched.

use super::{Version, behind, beyond, newer, parse, the_one, timestamp};

const A158_6: &str = "cef 158.0.6+g23f1736+chromium-158.0.8127.89 13300 15800 https://cef-builds.spotifycdn.com/cef_binary_158.0.6%2Bg23f1736%2Bchromium-158.0.8127.89_macosarm64_minimal.tar.bz2 140851604 53f687e1a662820c352ceb884e342ddcf5ff1610bc166c4ae09f1e0cbb278d9d 2026-11-25T05:31:04Z 2026-11-30T14:02:40Z";
const A156_32: &str = "cef 156.0.32+g3d1f4ab+chromium-156.0.8078.109 13300 15600 https://cef-builds.spotifycdn.com/cef_binary_156.0.32%2Bg3d1f4ab%2Bchromium-156.0.8078.109_macosarm64_minimal.tar.bz2 134988518 43848b43b76f4d27a177be18576e8cd94db5efa87009a6b7b07c6a4be91e15f9 2026-11-24T05:31:54Z 2026-11-30T14:02:56Z";
const A158_3: &str = "cef 158.0.3+g8c29be2+chromium-158.0.8127.18 13300 15800 https://cef-builds.spotifycdn.com/cef_binary_158.0.3%2Bg8c29be2%2Bchromium-158.0.8127.18_macosarm64_minimal.tar.bz2 140226159 eb4877f894615c0f1b806b699c74d19c476696f7716daee22811b883a9e8441f 2026-11-20T05:16:29Z 2026-11-30T14:03:13Z";

fn the_list() -> String {
    format!("# oso's CEF builds list, format 1\n{A158_6}\n{A156_32}\n\n{A158_3}\n")
}

#[test]
fn the_real_lists_lines_are_read_in_its_order() {
    let (entries, broken) = parse(&the_list());
    assert_eq!(broken, 0);
    let versions: Vec<&str> = entries.iter().map(|e| e.version.as_str()).collect();
    assert_eq!(
        versions,
        [
            "158.0.6+g23f1736+chromium-158.0.8127.89",
            "156.0.32+g3d1f4ab+chromium-156.0.8078.109",
            "158.0.3+g8c29be2+chromium-158.0.8127.18",
        ]
    );
    let first = &entries[0];
    assert_eq!(
        (first.api_min, first.api_last, first.size),
        (13300, 15800, 140_851_604)
    );
    // 2026-11-30T14:02:40Z.
    assert_eq!(first.listed, 1_796_047_360);
    assert_eq!(first.line, A158_6);
    assert_eq!(
        first.file_name(),
        "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_macosarm64_minimal.tar.bz2"
    );
}

#[test]
fn the_builds_to_fetch_go_newest_first_by_version_not_by_place() {
    let (entries, _) = parse(&the_list());
    let versions = |api, bad: &[String], kept: Option<&Version>| -> Vec<String> {
        newer(&entries, api, bad, kept)
            .iter()
            .map(|e| e.version.to_string())
            .collect()
    };
    let (v158_6, v156, v158_3) = (
        entries[0].version.clone(),
        entries[1].version.clone(),
        entries[2].version.clone(),
    );
    assert_eq!(
        versions(15800, &[], None),
        [v158_6.to_string(), v158_3.to_string()]
    );
    assert_eq!(beyond(&entries, 15800), None);
    // 156 does not serve 15800; 158 also serves 15600, and is newer.
    assert_eq!(versions(15600, &[], None)[0], v158_6.to_string());
    assert!(versions(15600, &[], None).contains(&v156.to_string()));
    // Only those newer than the one kept; a bad one is passed over.
    assert_eq!(versions(15800, &[], Some(&v158_3)), [v158_6.to_string()]);
    assert_eq!(versions(15800, &[], Some(&v158_6)), Vec::<String>::new());
    let bad = [v158_6.to_string()];
    assert_eq!(versions(15800, &bad, None), [v158_3.to_string()]);
    assert_eq!(versions(13299, &[], None), Vec::<String>::new());
}

#[test]
fn a_newer_major_that_no_longer_serves_the_api_says_oso_needs_updating() {
    let later = |major: u32, min: u32, appeared: &str| {
        let version = format!("{major}.0.1+gabcdef0+chromium-{major}.0.9000.1");
        format!(
            "cef {version} {min} {min} https://cef-builds.spotifycdn.com/cef_binary_{}_macosarm64_minimal.tar.bz2 1 {} {appeared} {appeared}",
            version.replace('+', "%2B"),
            "0".repeat(64)
        )
    };
    let text = format!(
        "{}\n{}\n{}\n",
        the_list(),
        later(161, 16100, "2026-12-20T00:00:00Z"),
        later(160, 16000, "2026-12-10T00:00:00Z")
    );
    let (entries, broken) = parse(&text);
    assert_eq!(broken, 0);
    assert_eq!(
        newer(&entries, 15800, &[], None)[0].version,
        entries[0].version
    );
    // The newest by version, though not last in the list.
    let beyond = beyond(&entries, 15800).unwrap();
    assert!(beyond.version.as_str().starts_with("161."));
}

#[test]
fn a_build_left_behind_counts_from_when_the_first_newer_one_in_range_was_listed() {
    let (entries, _) = parse(&the_list());
    let v = |text: &str| Version::parse(text).unwrap();
    let newest = v("158.0.6+g23f1736+chromium-158.0.8127.89");
    let older = v("158.0.3+g8c29be2+chromium-158.0.8127.18");
    let oldest = v("156.0.32+g3d1f4ab+chromium-156.0.8078.109");
    // The newest has nothing newer; 156 serves 15800 only through 158's builds.
    assert_eq!(behind(&entries, 15800, &[], &newest), None);
    let (to, since) = behind(&entries, 15800, &[], &older).unwrap();
    assert_eq!(
        (to.version.as_str(), since),
        (newest.as_str(), 1_796_047_360)
    );
    // From 156, both 158s are newer: the count starts at the first of them listed.
    let (to, since) = behind(&entries, 15800, &[], &oldest).unwrap();
    assert_eq!(to.version, newest);
    assert_eq!(since, 1_796_047_360);
    // A newer build marked bad does not count.
    let bad = [newest.as_str().to_owned()];
    assert_eq!(behind(&entries, 15800, &bad, &older), None);
}

#[test]
fn versions_order_by_their_numbers() {
    let v = |text| Version::parse(text).unwrap();
    assert!(
        v("158.0.10+g0000000+chromium-158.0.8127.9") > v("158.0.9+g0000000+chromium-158.0.8127.99")
    );
    assert!(
        v("158.0.6+g0000000+chromium-158.0.8127.100")
            > v("158.0.6+g0000000+chromium-158.0.8127.99")
    );
    assert!(v("200.0.0+g0000000+chromium-1.0.0.0") > v("158.9.9+g0000000+chromium-999.0.0.0"));
}

#[test]
fn strange_versions_are_refused() {
    for text in [
        "",
        "158.0.6",
        "158.0.6+g23f1736",
        "158.0+g23f1736+chromium-158.0.8127.89",
        "158.0.6.1+g23f1736+chromium-158.0.8127.89",
        "158.0.06+g23f1736+chromium-158.0.8127.89",
        "158.0.-6+g23f1736+chromium-158.0.8127.89",
        "158.0.6+G23f1736+chromium-158.0.8127.89",
        "158.0.6+g23F1736+chromium-158.0.8127.89",
        "158.0.6+g23f17+chromium-158.0.8127.89",
        "158.0.6+g23f1736+chromium-158.0.8127",
        "158.0.6+g23f1736+chromium-158.0.8127.89+x",
        "158.0.6+g23f1736+chromium-158.0.8127.89/../x",
        "158.0.6+g23f1736+chromium-158.0.8127.89 ",
        "1234567890.0.6+g23f1736+chromium-158.0.8127.89",
    ] {
        assert_eq!(Version::parse(text), None, "{text:?}");
    }
}

#[test]
fn a_line_that_breaks_the_format_is_skipped_and_counted() {
    let swap = |from: &str, to: &str| A158_6.replacen(from, to, 1);
    let broken = [
        // Another host, or an address not made from the version.
        swap("cef-builds.spotifycdn.com", "example.com"),
        swap("https://", "http://"),
        swap("%2Bg23f1736", "+g23f1736"),
        swap("_minimal.tar.bz2", ".tar.bz2"),
        // Sizes and hashes.
        swap(" 140851604 ", " 0 "),
        swap(" 140851604 ", " 419430401 "),
        swap(" 140851604 ", " -1 "),
        swap("53f687e1", "53F687E1"),
        swap("53f687e1", "53f687e"),
        // API versions, dates, fields.
        swap(" 13300 15800 ", " 15900 15800 "),
        swap(" 13300 ", " x "),
        swap("2026-11-25T05:31:04Z", "2026-13-25T05:31:04Z"),
        swap("2026-11-30T14:02:40Z", "2026-11-30 14:02:40"),
        swap(" 2026-11-30T14:02:40Z", ""),
        format!("{A158_6} extra"),
        swap(" ", "  "),
        swap(" ", "\t"),
    ];
    let text = broken.join("\n");
    let (entries, count) = parse(&text);
    assert_eq!(entries, []);
    // The tab makes a line of another kind, which is not counted.
    assert_eq!(count, broken.len() - 1);
    // Other kinds and comments are not broken lines.
    let (entries, count) = parse("# x\nublock 1.0 - - a 1 b c d\n\n");
    assert_eq!((entries.len(), count), (0, 0));
}

#[test]
fn timestamps_count_from_the_epoch() {
    assert_eq!(timestamp("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(timestamp("2000-03-01T00:00:00Z"), Some(951_868_800));
    assert_eq!(timestamp("2026-11-25T05:31:04Z"), Some(1_795_584_664));
    for bad in [
        "1969-12-31T23:59:59Z",
        "2026-11-25T24:00:00Z",
        "2026-11-25T05:31:04",
        "2026-11-25T05:31:04+00:00",
        "2026-00-25T05:31:04Z",
        "+026-11-25T05:31:04Z",
    ] {
        assert_eq!(timestamp(bad), None, "{bad}");
    }
}

#[test]
fn an_install_reads_the_list_strictly_and_takes_exactly_one_line() {
    const V: &str = "158.0.6+g23f1736+chromium-158.0.8127.89";
    let one = the_one(&the_list(), V, 15800).unwrap();
    assert_eq!(one.line, A158_6);
    // An address browser-bundle.sh's looser pattern admits, but not the one made from the
    // version: both refuse it, the shell by comparing the address to that one.
    let elsewhere = A158_6.replace("cef_binary_158.0.6%2B", "cef_binary_158.0.6+");
    let other_host = A158_6.replace("cef-builds.spotifycdn.com", "cef-builds.example.com");
    for (text, why) in [
        (format!("{}\n{elsewhere}", the_list()), "not in its format"),
        (format!("{}\n{other_host}", the_list()), "not in its format"),
        (
            format!("{}\next 1 something", the_list()),
            "not in its format",
        ),
        (format!("{}\n{A158_6}", the_list()), "2 lines"),
        (format!("{}\r\n", the_list()), "printable ASCII"),
        ("# nothing\n".to_owned(), "0 lines"),
    ] {
        let error = the_one(&text, V, 15800).unwrap_err();
        assert!(error.contains(why), "{why}: {error}");
    }
    let error = the_one(
        &the_list(),
        "156.0.32+g3d1f4ab+chromium-156.0.8078.109",
        15800,
    )
    .unwrap_err();
    assert!(error.contains("not oso's 15800"), "{error}");
}
