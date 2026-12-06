//! The tests of `[ui]` in [`parse`](super::parse): `marks`' two values, and what is reported of
//! a bad one (ADR 0231).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use super::Ui;
use super::tests::{Fixture, messages};

#[test]
fn ui_marks_are_images_or_text() {
    let f = Fixture::new();
    let loaded = f.parse("[ui]\nmarks = \"text\"\n");
    assert!(loaded.problems.is_empty());
    assert_eq!(loaded.settings.ui, Ui { marks: Some(false) });
    let loaded = f.parse("[ui]\nmarks = \"images\"\n");
    assert_eq!(loaded.settings.ui, Ui { marks: Some(true) });
    let loaded = f.parse("[ui]\nmarks = \"icons\"\nsize = 2\n");
    assert_eq!(
        messages(&loaded),
        [
            r#"2:9: [ui] marks takes "images" or "text", not "icons""#,
            r#"3:1: unknown name "size" in [ui], skipped"#,
        ]
    );
    assert_eq!(loaded.settings.ui, Ui::default());
}
