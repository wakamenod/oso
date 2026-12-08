//! The hosts' icons: the keys, the parents, the cache's order, the plate's redraw, the
//! downscale, and `browser/icons`' lines, caps and writes.
//!
//! Must not depend on: the app, CEF or the person's state directory; the files are a test's
//! own.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::Arc;

use super::super::plate::Backdrop;
use super::{
    Handed, HostIcons, Icon, IconFile, MOST_HOSTS, MOST_KEPT, capped, host_key, icon_value,
    lookups, parse, smaller,
};
use crate::carry::icons::IconEntry;

const DARK: Backdrop = Backdrop {
    background: [0x18, 0x1a, 0x22],
    dark: true,
};
const LIGHT: Backdrop = Backdrop {
    background: [0xef, 0xf0, 0xf5],
    dark: false,
};

/// A `side` x `side` icon all of `rgba`.
fn icon(side: u32, rgba: [u8; 4]) -> Icon {
    Icon {
        width: side,
        height: side,
        pixels: (0..side * side)
            .flat_map(|_| rgba)
            .collect::<Vec<_>>()
            .into(),
    }
}

/// A directory of the test's own, private as the state directory's `browser/` is.
fn directory(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-icons-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a test directory");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("private");
    dir
}

#[test]
fn a_hosts_key_is_its_host_with_a_port_other_than_its_schemes() {
    let key = |address| host_key(address);
    assert_eq!(
        key("https://Docs.GitHub.com/x?y#z").as_deref(),
        Some("docs.github.com")
    );
    assert_eq!(
        key("http://127.0.0.1:8767/").as_deref(),
        Some("127.0.0.1:8767")
    );
    assert_eq!(
        key("https://example.com:443/").as_deref(),
        Some("example.com")
    );
    assert_eq!(key("http://example.com:80").as_deref(), Some("example.com"));
    assert_eq!(
        key("http://example.com:0080/").as_deref(),
        Some("example.com")
    );
    assert_eq!(
        key("https://example.com:8443/").as_deref(),
        Some("example.com:8443")
    );
    assert_eq!(
        key("http://user:pw@example.com:81/").as_deref(),
        Some("example.com:81")
    );
    assert_eq!(key("http://[::1]:3000/").as_deref(), Some("[::1]:3000"));
    assert_eq!(key("http://[::1]/").as_deref(), Some("[::1]"));
    assert_eq!(
        key("http://example.com:99999/").as_deref(),
        Some("example.com")
    );
    for none in [
        "data:image/png;base64,AA",
        "about:blank",
        "file:///x",
        "chrome://x",
        "x",
    ] {
        assert_eq!(key(none), None, "{none}");
    }
}

#[test]
fn a_host_falls_back_to_its_parents_down_to_two_labels() {
    let all = |key| lookups(key).collect::<Vec<_>>();
    assert_eq!(
        all("a.docs.github.com"),
        ["a.docs.github.com", "docs.github.com", "github.com"]
    );
    assert_eq!(
        all("docs.example.com:8443"),
        ["docs.example.com:8443", "example.com:8443"]
    );
    assert_eq!(all("github.com"), ["github.com"]);
    assert_eq!(all("localhost:3000"), ["localhost:3000"]);
    assert_eq!(all("10.0.0.1"), ["10.0.0.1"]);
    assert_eq!(all("10.0.0.1:8080"), ["10.0.0.1:8080"]);
    assert_eq!(all("[fe80::1]:80"), ["[fe80::1]:80"]);
}

#[test]
fn a_page_shows_its_hosts_icon_else_its_parents() {
    let mut icons = HostIcons::default();
    icons.put("github.com".into(), icon(2, [1, 2, 3, 255]));
    icons.put("docs.github.com".into(), icon(2, [4, 5, 6, 255]));
    let first = |key: &str| icons.find(key).map(|picture| picture.pixels[0]);
    assert_eq!(first("docs.github.com"), Some(4));
    assert_eq!(first("gist.github.com"), Some(1));
    assert_eq!(first("a.docs.github.com"), Some(4));
    assert_eq!(first("github.com:8080"), None);
    assert_eq!(first("gitlab.com"), None);
    assert_eq!(icons.source("x.github.com").as_deref(), Some("github.com"));
}

#[test]
fn past_the_most_the_host_used_least_recently_goes() {
    let mut icons = HostIcons::default();
    for at in 0..MOST_HOSTS {
        icons.put(format!("h{at}.example"), icon(1, [0, 0, 0, 255]));
    }
    // The first is used again, so the second is the oldest.
    assert!(icons.find("h0.example").is_some());
    icons.put("new.example".into(), icon(1, [0, 0, 0, 255]));
    assert!(icons.find("h0.example").is_some());
    assert!(icons.find("h1.example").is_none());
    assert!(icons.find("new.example").is_some());
    assert_eq!(icons.by_recency()[0], "new.example");
    assert_eq!(icons.by_recency().len(), MOST_HOSTS);
}

#[test]
fn each_icon_has_its_own_picture_and_a_new_version_when_its_plate_changes() {
    let mut icons = HostIcons::default();
    icons.put("black.example".into(), icon(16, [0, 0, 0, 255]));
    icons.put("white.example".into(), icon(16, [255, 255, 255, 255]));
    let look = |icons: &HostIcons, key| {
        let picture = icons.find(key).expect("kept");
        (picture.id, picture.version, picture.width)
    };
    let (black, white) = (look(&icons, "black.example"), look(&icons, "white.example"));
    assert_ne!(black.0, white.0);
    assert_eq!((black.1, black.2), (1, 16));
    icons.set_backdrop(0, DARK);
    // The black one is on a plate now, the white one as it was.
    assert_eq!(look(&icons, "black.example"), (black.0, 2, 20));
    assert_eq!(look(&icons, "white.example"), white);
    icons.set_backdrop(1, LIGHT);
    assert_eq!(look(&icons, "black.example"), (black.0, 3, 16));
    assert_eq!(look(&icons, "white.example"), (white.0, 2, 20));
    // One put once the theme is known is drawn for it at once.
    icons.put("grey.example".into(), icon(4, [250, 250, 250, 255]));
    assert_eq!(look(&icons, "grey.example").2, 6);
}

#[test]
fn an_icon_given_back_fills_only_a_host_memory_lacks() {
    let mut icons = HostIcons::default();
    icons.put("a.example".into(), icon(1, [9, 9, 9, 255]));
    icons.put_back("a.example".into(), icon(1, [1, 1, 1, 255]));
    icons.put_back("b.example".into(), icon(1, [2, 2, 2, 255]));
    assert_eq!(icons.find("a.example").map(|p| p.pixels[0]), Some(9));
    assert_eq!(icons.find("b.example").map(|p| p.pixels[0]), Some(2));
    assert_eq!(icons.changes(), 2);
    let hosts = ["b.example", "none.example", "a.example"].map(str::to_owned);
    let of: Vec<String> = (icons.icons_of(&hosts).into_iter())
        .map(|(host, _)| host)
        .collect();
    assert_eq!(of, ["b.example", "a.example"]);
}

#[test]
fn an_icon_is_brought_down_to_32_pixels_each_the_mean_of_those_it_covers() {
    // 64 x 64, its left half black, its right half white.
    let pixels: Vec<u8> = (0..64 * 64)
        .flat_map(|at| {
            if at % 64 < 32 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        })
        .collect();
    let big = Icon {
        width: 64,
        height: 64,
        pixels: pixels.into(),
    };
    let small = smaller("example.com", &big);
    assert_eq!(
        (small.width, small.height, small.rgba.len()),
        (32, 32, 32 * 32 * 4)
    );
    assert_eq!(small.rgba[..4], [0, 0, 0, 255]);
    assert_eq!(small.rgba[31 * 4..32 * 4], [255, 255, 255, 255]);
    // 48 x 24 is 32 x 16; 3 x 3 of one colour stays that colour.
    let wide = Icon {
        width: 48,
        height: 24,
        pixels: Arc::from(vec![100u8; 48 * 24 * 4]),
    };
    let small = smaller("example.com", &wide);
    assert_eq!((small.width, small.height), (32, 16));
    assert!(small.rgba.iter().all(|&c| c == 100));
    // One already small enough is as it was.
    let tiny = icon(16, [1, 2, 3, 4]);
    assert_eq!(smaller("example.com", &tiny).rgba, tiny.pixels.to_vec());
}

/// A 1 x 1 icon of `host` as the file keeps one.
fn entry(host: &str) -> IconEntry {
    IconEntry {
        host: host.to_owned(),
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 255],
    }
}

#[test]
fn the_file_keeps_the_needed_hosts_in_order_at_most_its_most() {
    let kept = (0..MOST_KEPT + 5)
        .map(|at| {
            (
                format!("h{at}.example"),
                (None, entry(&format!("h{at}.example"))),
            )
        })
        .collect();
    let needed: Vec<String> = (0..MOST_KEPT + 5)
        .rev()
        .map(|at| format!("h{at}.example"))
        .chain(["missing.example".to_owned()])
        .collect();
    let text = capped(&needed, &kept);
    let read = parse(text.as_bytes());
    assert_eq!(read.len(), MOST_KEPT);
    assert_eq!(read[0].host, format!("h{}.example", MOST_KEPT + 4));
}

#[test]
fn a_bad_or_repeated_line_is_left_out() {
    let good = icon_value(&entry("a.example")).to_string();
    let text = format!("{good}\nnot json\n{{\"host\": \"b.example\"}}\n\n{good}\n");
    let read = parse(text.as_bytes());
    assert_eq!(read, [entry("a.example")]);
}

#[test]
fn a_write_keeps_the_needed_hosts_the_file_had_and_those_handed_and_no_other() {
    let dir = directory("write");
    let lines = ["old.example", "gone.example"]
        .map(|host| icon_value(&entry(host)).to_string())
        .join("\n");
    fs::write(dir.join("icons"), lines).expect("a file");
    let (mut file, read) = IconFile::read(&dir);
    assert_eq!(read.len(), 2);
    // Nothing is written before a hand-over.
    file.write(&dir);
    assert!(
        fs::read_to_string(dir.join("icons"))
            .expect("kept")
            .contains("gone.example")
    );
    file.hand(Handed {
        needed: ["new.example", "old.example", "new.example", "none.example"]
            .map(str::to_owned)
            .to_vec(),
        icons: vec![
            ("new.example".into(), icon(64, [7, 7, 7, 255])),
            ("other.example".into(), icon(2, [8, 8, 8, 255])),
        ],
    });
    assert!(file.dirty());
    file.write(&dir);
    assert!(!file.dirty());
    let written = fs::read(dir.join("icons")).expect("written");
    let hosts: Vec<String> = parse(&written).into_iter().map(|icon| icon.host).collect();
    assert_eq!(hosts, ["new.example", "old.example"]);
    assert_eq!(parse(&written)[0].width, 32);
    let mode = fs::metadata(dir.join("icons"))
        .expect("written")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!dir.join("icons.part").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_over_its_most_is_not_read() {
    let dir = directory("big");
    fs::write(dir.join("icons"), vec![b' '; (4 << 20) + 1]).expect("a file");
    let (_, read) = IconFile::read(&dir);
    assert!(read.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
