//! Tests of a rename's names and paths (ADR 0138, step 14): the identifier at point, a path as
//! the preview shows it, and the Java file that keeps a class's old name (ADR 0356).
//!
//! Must not depend on: the window system or the servers' threads.

use std::path::Path;

use oso_core::rope::Rope;

use super::names::{NEW_NAME_MAX, file_named_after, identifier_at, shown_path};

#[test]
fn the_identifier_at_point_is_its_letters_digits_and_underscores() {
    let text = "let value_2 = other(x);";
    assert_eq!(identifier_at(text, 4).as_deref(), Some("value_2"));
    assert_eq!(identifier_at(text, 8).as_deref(), Some("value_2"));
    assert_eq!(
        identifier_at(text, 11).as_deref(),
        Some("value_2"),
        "just past it"
    );
    assert_eq!(identifier_at(text, 12), None, "on a blank");
    assert_eq!(identifier_at("名前 = 1", 3).as_deref(), Some("名前"));
    // A combining mark joins the identifier it follows.
    assert_eq!(
        identifier_at("cafe\u{301} = 1", 2).as_deref(),
        Some("cafe\u{301}")
    );
    assert_eq!(identifier_at("", 0), None);
    assert_eq!(identifier_at("abc", 99).as_deref(), Some("abc"));
    let long = "a".repeat(NEW_NAME_MAX + 1);
    assert_eq!(identifier_at(&long, 1), None, "longer than a name may be");
}

#[test]
fn a_path_is_shown_from_the_root_with_slashes() {
    let root = Path::new("/p/proj");
    assert_eq!(
        shown_path(Some(Path::new("/p/proj/src/lib.rs")), root, "lib.rs"),
        "src/lib.rs"
    );
    assert_eq!(
        shown_path(Some(Path::new("/elsewhere/a.rs")), root, "a.rs"),
        "/elsewhere/a.rs"
    );
    assert_eq!(shown_path(None, root, "*scratch*"), "*scratch*");
}

/// ADR 0356, step 5: only a type renamed where the file named after it declares it.
#[test]
fn a_java_file_keeps_the_old_name_of_the_type_it_declares() {
    let kept = |path: &str, text: &str| {
        let starts: Vec<_> = text.match_indices("App").map(|(at, _)| at).collect();
        file_named_after(
            "App",
            Path::new(path),
            &Rope::from(text),
            starts.into_iter(),
        )
        .map(str::to_owned)
    };
    for text in [
        "public class App {}",
        "// App\nfinal class\n    App<T> {}",
        "sealed interface App permits B {}",
        "public @interface App {}",
        "enum App { A }",
        "record App(int a) {}",
    ] {
        assert_eq!(
            kept("/p/src/App.java", text).as_deref(),
            Some("App.java"),
            "{text}"
        );
        assert_eq!(kept("/p/src/Main.java", text), None, "another file");
        assert_eq!(kept("/p/src/App.kt", text), None, "no Java file");
    }
    for text in [
        "int App = 1;",
        "class B extends App {}",
        "my_class App;",
        "class/**/App {}",
        "App a;",
        "",
    ] {
        assert_eq!(kept("/p/src/App.java", text), None, "{text}");
    }
}
