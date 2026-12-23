//! Tests of the names pictures are kept under.
//!
//! Must not depend on: files or threads.

use super::is_kept_name;

#[test]
fn only_names_file_name_makes_are_kept_names() {
    for name in ["toolu_1-0.png", "a-12.jpg", "x_y-3.webp", "m-0.gif"] {
        assert!(is_kept_name(name), "{name}");
    }
    for name in [
        "a-0.tiff",
        "a-0",
        "a-.png",
        "-0.png",
        "a-x.png",
        "../a-0.png",
        "a/b-0.png",
        ".png",
        "a-0.png/",
    ] {
        assert!(!is_kept_name(name), "{name}");
    }
}
