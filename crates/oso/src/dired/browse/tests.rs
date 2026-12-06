//! Tests of the names `W` opens and the addresses it writes.
//!
//! Must not depend on: `app`, the browser or the file system.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use proptest::prelude::*;

use super::{ADDRESS_BYTES, file_address, opens_as_page, path_of};

#[test]
fn only_an_html_name_opens_as_a_page() {
    for name in ["a.html", "a.HTM", "b.c.xhtml", ".html.html"] {
        assert!(opens_as_page(OsStr::new(name)), "{name}");
    }
    for name in [
        "a",
        "a.txt",
        "a.html.txt",
        "html",
        ".html",
        "a.shtml",
        "a.html~",
    ] {
        assert!(!opens_as_page(OsStr::new(name)), "{name}");
    }
}

#[test]
fn an_address_writes_every_other_byte_escaped() {
    assert_eq!(
        file_address(Path::new("/tmp/a b/caf\u{e9}#1?.html")).as_deref(),
        Some("file:///tmp/a%20b/caf%C3%A9%231%3F.html")
    );
    assert_eq!(
        file_address(Path::new("/x/100%~_-.htm")).as_deref(),
        Some("file:///x/100%25~_-.htm")
    );
    let odd = Path::new(OsStr::from_bytes(b"/x/\xff\n\t\\.html"));
    assert_eq!(
        file_address(odd).as_deref(),
        Some("file:///x/%FF%0A%09%5C.html")
    );
    assert_eq!(file_address(Path::new("relative.html")), None);
    let long = PathBuf::from(format!("/{}", "a".repeat(ADDRESS_BYTES)));
    assert_eq!(file_address(&long), None);
}

#[test]
fn only_an_address_oso_writes_names_a_path() {
    assert_eq!(
        path_of("file:///a/b.html"),
        Some(PathBuf::from("/a/b.html"))
    );
    for refused in [
        "file://host/a.html",
        "file:///a b.html",
        "file:///a#b",
        "file:///a%2",
        "file:///a%zz",
        "http:///a",
    ] {
        assert_eq!(path_of(refused), None, "{refused}");
    }
}

proptest! {
    #[test]
    fn every_absolute_path_goes_and_comes_back(bytes in proptest::collection::vec(1u8..=255, 0..200)) {
        let mut raw = vec![b'/'];
        raw.extend(bytes);
        let path = Path::new(OsStr::from_bytes(&raw));
        if let Some(address) = file_address(path) {
            prop_assert!(address.bytes().all(|byte| byte.is_ascii_graphic()));
            prop_assert!(!address.contains(['#', '?', '\\']));
            let back = path_of(&address);
            prop_assert_eq!(back.as_deref(), Some(path));
        }
    }
}
