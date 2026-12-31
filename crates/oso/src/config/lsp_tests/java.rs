//! Tests of Java's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use oso_lsp::protocol::ClassText;

use super::*;

/// ADR 0356, step 5: `PATH`'s alone, never the project's, with the limits of its memory and
/// nothing written in the project; not the shell's `JAVA_HOME`.
#[test]
fn jdtls_is_path_s_alone_with_its_memory_limited() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let java = lsp.for_mode(Mode::Java).unwrap();
    assert_eq!(java.name, "jdtls");
    assert_eq!(
        java.command,
        [
            "jdtls",
            "--jvm-arg=-Xms256m",
            "--jvm-arg=-Xmx2G",
            "--jvm-arg=-Djava.import.generatesMetadataFilesAtProjectRoot=false"
        ]
    );
    assert!(java.in_project.is_empty());
    assert_eq!(java.also_in, super::super::lsp::AlsoIn::Nowhere);
    assert_eq!(
        java.env,
        ["GRADLE_USER_HOME", "GRADLE_HOME", "XDG_CACHE_HOME"],
        "not JAVA_HOME"
    );
    assert_eq!(java.section.as_deref(), Some("java"));
    assert!(java.settings_by_section && java.watches);
    assert_eq!(java.keeps_data, Some(crate::config::Keeps::Jdtls));
    let import = oso_lsp::server::Import::Command("java.project.import");
    assert_eq!(java.imports_by, Some(import));
    let wrapped = lsp.servers.iter().filter(|entry| entry.settings_by_section);
    let wrapped: Vec<_> = wrapped.map(|entry| entry.name.as_str()).collect();
    assert_eq!(wrapped, ["lemminx", "jdtls"]);
    for entry in &lsp.servers {
        let way = match entry.name.as_str() {
            "jdtls" => Some(ClassText::Contents),
            "kotlin-lsp" => Some(ClassText::Decompile),
            _ => None,
        };
        assert_eq!(entry.shows_classes, way, "{}", entry.name);
    }
}

/// The lookup of the jars in `lib/` is off, and the Gradle daemon's idle time stays when the
/// person changes another setting beside it.
#[test]
fn jdtls_s_settings_merge_with_the_person_s() {
    let idle = "-Dorg.gradle.daemon.idletimeout=600000";
    let (lsp, _) = parsed("");
    assert_eq!(
        lsp.for_mode(Mode::Java).unwrap().options,
        Some(json!({
            "import": {"gradle": {"arguments": [idle]}},
            "project": {"referencedLibraries": []},
            "search": {"scope": "projectOnly"},
            "completion": {"postfix": {"enabled": false}},
        }))
    );
    let (lsp, said) = parsed(
        "[lsp.servers.jdtls.options.project]\nreferencedLibraries = [\"lib/**/*.jar\"]\n\
         [lsp.servers.jdtls.options.import.gradle]\nenabled = false\n",
    );
    assert!(said.is_empty());
    assert_eq!(
        lsp.for_mode(Mode::Java).unwrap().options,
        Some(json!({
            "import": {"gradle": {"arguments": [idle], "enabled": false}},
            "project": {"referencedLibraries": ["lib/**/*.jar"]},
            "search": {"scope": "projectOnly"},
            "completion": {"postfix": {"enabled": false}},
        }))
    );
}
