//! Which files hold no implementation a person looks for (ADR 0365): tests, by their path, and
//! generated ones, by what their first lines say.
//!
//! Must not depend on: the file system or the app; the caller gives the path and the bytes.
//!
//! - A path is judged from the project's root, so a project kept in a directory named `tests`
//!   is no test itself.
//! - Go's line is its own rule: `// Code generated … DO NOT EDIT.`, whole. Elsewhere a comment
//!   line that says `@generated`, `do not edit` or `do not modify by hand`, or Java's
//!   `@Generated` annotation.

use std::path::Path;

use oso_syntax::Language;

/// How much of a file's start is read for the line that says it is generated: a licence may
/// stand before it.
pub(super) const HEAD_BYTES: usize = 8 << 10;

/// Whether the file at `path`, from the project's root, holds tests or their stand-ins, by the
/// usual names of `language`.
pub(super) fn is_test(path: &Path, language: Language) -> bool {
    let stem = (path.file_stem()).map_or_else(String::new, |stem| stem.to_string_lossy().into());
    let within = |names: &[&str]| {
        (path.parent().into_iter().flat_map(Path::components))
            .any(|part| (names.iter()).any(|name| part.as_os_str() == *name))
    };
    let ends = |ends: &[&str]| ends.iter().any(|end| stem.ends_with(end));
    match language {
        Language::Go => ends(&["_test"]),
        Language::Rust => within(&["tests"]) || stem == "tests" || ends(&["_test", "_tests"]),
        // `src/test/java`, and Kotlin's `src/commonTest/kotlin`.
        Language::Java | Language::Kotlin => {
            let mut parts = path.components().map(|part| part.as_os_str());
            let set = parts
                .find(|part| *part == "src")
                .and_then(|_| parts.next())
                .map(|set| set.to_string_lossy());
            set.is_some_and(|set| set == "test" || set.ends_with("Test"))
                || ends(&["Test", "Tests"])
        }
        Language::TypeScript | Language::Tsx => {
            ends(&[".test", ".spec"]) || within(&["__tests__", "__mocks__"])
        }
        Language::Php => within(&["tests", "Tests"]) || ends(&["Test"]),
        Language::Swift => within(&["Tests"]) || ends(&["Tests"]),
        Language::Haskell => within(&["test", "tests"]) || ends(&["Spec", "Test"]),
        Language::Cpp => within(&["test", "tests"]) || ends(&["_test", "_tests", "_unittest"]),
        _ => false,
    }
}

/// Whether `head`, the start of a file in `language`, says that the file is generated.
pub(super) fn is_generated(head: &[u8], language: Language) -> bool {
    let head = &head[..head.len().min(HEAD_BYTES)];
    head.split(|&byte| byte == b'\n').any(|line| {
        let line = String::from_utf8_lossy(line);
        let line = line.trim_end_matches('\r');
        if language == Language::Go {
            return line.starts_with("// Code generated ") && line.ends_with(" DO NOT EDIT.");
        }
        let line = line.trim_start();
        if ["//", "/*", "*", "#"]
            .iter()
            .any(|mark| line.starts_with(mark))
        {
            let line = line.to_ascii_lowercase();
            return ["@generated", "do not edit", "do not modify by hand"]
                .iter()
                .any(|says| line.contains(says));
        }
        matches!(language, Language::Java | Language::Kotlin)
            && line.starts_with('@')
            && line.contains("Generated(")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_is_told_by_its_path() {
        let cases = [
            (Language::Go, "store/disk_test.go", true),
            (Language::Go, "test/disk.go", false),
            (Language::Rust, "crates/a/tests/it.rs", true),
            (Language::Rust, "src/store/tests.rs", true),
            (Language::Rust, "src/store.rs", false),
            (Language::Java, "app/src/test/java/p/Fake.java", true),
            (Language::Java, "app/src/main/java/p/DiskTest.java", true),
            (Language::Java, "app/src/main/java/test/Disk.java", false),
            (Language::Kotlin, "src/commonTest/kotlin/Fake.kt", true),
            (Language::Kotlin, "src/commonMain/kotlin/Disk.kt", false),
            (Language::Php, "tests/Fake.php", true),
            (Language::Php, "src/DiskTest.php", true),
            (Language::Php, "src/Disk.php", false),
            (Language::Haskell, "test/Disk.hs", true),
            (Language::Haskell, "src/DiskSpec.hs", true),
            (Language::Haskell, "src/Disk.hs", false),
            (Language::TypeScript, "src/disk.spec.ts", true),
            (Language::Tsx, "src/__mocks__/disk.tsx", true),
            (Language::TypeScript, "src/latest.ts", false),
            (Language::Swift, "Tests/PTests/Fake.swift", true),
            (Language::Swift, "Sources/P/Disk.swift", false),
            (Language::Cpp, "store/disk_unittest.cc", true),
            (Language::Cpp, "store/disk.cc", false),
        ];
        for (language, path, expected) in cases {
            assert_eq!(is_test(Path::new(path), language), expected, "{path}");
        }
    }

    #[test]
    fn a_generated_file_says_so_near_its_start() {
        let go = |text: &str| is_generated(text.as_bytes(), Language::Go);
        assert!(go(
            "// Copyright\n\n// Code generated by mockgen. DO NOT EDIT.\n\npackage p\n"
        ));
        assert!(go("// Code generated by x. DO NOT EDIT.\r\npackage p\r\n"));
        assert!(!go("// Code generated by hand\npackage p\n"));
        assert!(!go("  // Code generated by x. DO NOT EDIT.\n"), "indented");
        let ts = |text: &str| is_generated(text.as_bytes(), Language::TypeScript);
        assert!(ts("/**\n * @generated by protobuf-ts\n */\n"));
        assert!(ts("/* Do not modify by hand */\n"));
        assert!(!ts("const why = \"do not edit\";\n"), "no comment");
        let java = "package p;\n@javax.annotation.Generated(\"x\")\nclass A {}\n";
        assert!(is_generated(java.as_bytes(), Language::Java));
        let late = format!("{}// @generated\n", "\n".repeat(HEAD_BYTES));
        assert!(!ts(&late), "past the start");
    }
}
