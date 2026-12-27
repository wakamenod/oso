//! Tests on a small project in scratch.
//!
//! Must not depend on: a compiler or a real project.

use super::*;
use crate::saver::tests::Scratch;

const CARD: &str = "import SwiftUI\n\nstruct Card: View { var body: some View { Text(\"a\") } }\n\n#Preview(\"card\") {\n    Card()\n}\n\n#Preview(\"card\") {\n    Card()\n}\n";
const PREVIEW: &str = "#Preview(\"card\") {\n    Card()\n}";

struct Project {
    scratch: Scratch,
    copies: PrivateDir,
}

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let scratch = Scratch::new(&format!("preview-copies-{name}"));
        let copies = PrivateDir::open(scratch.path().join("copies")).unwrap();
        let project = Self { scratch, copies };
        for (file, text) in files {
            project.write(file, text);
        }
        project
    }

    fn root(&self) -> PathBuf {
        self.scratch.path().join("app")
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.root().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn make(&self, file: &str, text: &str, nth: usize) -> Result<Made, Not> {
        let wanted = Wanted {
            file: file.into(),
            text: text.into(),
            nth,
        };
        make(&self.root(), &wanted, &self.copies, &|| false)
    }

    fn copy(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.copies.path().join(format!("{}.swift", hash_of(file)))).ok()
    }
}

fn because<T>(why: &str) -> Result<T, Not> {
    Err(Not::Because(why.into()))
}

#[test]
fn each_file_with_previews_gets_a_copy_with_functions_of_its_own() {
    let project = Project::new(
        "each",
        &[
            ("Card.swift", CARD),
            ("Views/Row.swift", "#Preview { Row() }\n"),
            ("Model.swift", "struct Model {}\n"),
            ("Said.swift", "// #Preview is only named here\n"),
        ],
    );
    let made = project.make("Card.swift", PREVIEW, 1).unwrap();
    assert_eq!(
        made.function,
        copy::function_name(&hash_of("Card.swift"), 1)
    );
    let card = project.copy("Card.swift").unwrap();
    assert!(card.contains(&format!("\"{}\"", made.function)) && !card.contains("#Preview"));
    let row = copy::function_name(&hash_of("Views/Row.swift"), 0);
    assert!(project.copy("Views/Row.swift").unwrap().contains(&row));
    assert_eq!(project.copy("Model.swift"), None);
    assert_eq!(project.copy("Said.swift"), None);

    let overlay: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&made.overlay).unwrap()).unwrap();
    let real = fs::canonicalize(project.root()).unwrap().join("Card.swift");
    let its = (overlay["roots"].as_array().unwrap().iter())
        .find(|root| root["name"] == real.to_str().unwrap())
        .unwrap();
    let copy = fs::read_to_string(its["external-contents"].as_str().unwrap()).unwrap();
    assert_eq!(copy, card);
    assert_eq!(overlay["use-external-names"], "false");
}

#[test]
fn a_copy_is_written_again_only_as_its_file_changes() {
    let project = Project::new(
        "again",
        &[("A.swift", CARD), ("B.swift", "#Preview { B() }\n")],
    );
    let written = |file: &str| {
        let path = (project.copies.path()).join(format!("{}.swift", hash_of(file)));
        std::os::unix::fs::MetadataExt::ino(&fs::metadata(path).unwrap())
    };
    let made = project.make("A.swift", PREVIEW, 0).unwrap();
    let before = (written("A.swift"), written("B.swift"));
    project.write("A.swift", &CARD.replace("\"a\"", "\"b\""));
    // Another file's preview needs no other option of the compiler's.
    assert_eq!(
        project
            .make("B.swift", "#Preview { B() }", 0)
            .unwrap()
            .overlay,
        made.overlay
    );
    assert_ne!(written("A.swift"), before.0);
    assert_eq!(written("B.swift"), before.1);
    project.write("A.swift", "struct A {}\n");
    project.make("B.swift", "#Preview { B() }", 0).unwrap();
    assert_eq!(project.copy("A.swift"), None);
}

#[test]
fn a_changed_added_or_removed_file_with_previews_is_seen() {
    let project = Project::new(
        "seen",
        &[("A.swift", CARD), ("Model.swift", "struct M {}\n")],
    );
    let texts = project.make("A.swift", PREVIEW, 0).unwrap().texts;
    let same = || unchanged(&project.root(), &texts);
    project.write("Model.swift", "struct M { var a = 1 }\n");
    assert!(same(), "the compiler reads that one itself");
    // As large as before, whatever its time says.
    project.write("A.swift", &CARD.replace("\"a\"", "\"b\""));
    assert!(!same());
    project.write("A.swift", CARD);
    assert!(same());
    project.write("Model.swift", "#Preview { M() }\n");
    assert!(!same());
    project.write("Model.swift", "struct M {}\n");
    fs::remove_file(project.root().join("A.swift")).unwrap();
    assert!(!same());
}

#[test]
fn a_preview_not_in_the_saved_file_is_not_guessed() {
    let project = Project::new("saved", &[("Card.swift", CARD)]);
    let edited = PREVIEW.replace("Card()", "Card().padding()");
    assert_eq!(project.make("Card.swift", &edited, 0), because(NOT_SAVED));
    assert_eq!(project.make("Card.swift", PREVIEW, 2), because(NOT_SAVED));
    assert_eq!(project.make("None.swift", PREVIEW, 0), because(NOT_SAVED));
    // Line breaks of another system are the buffer's own.
    project.write(
        "Card.swift",
        &format!("\u{feff}{}", CARD.replace('\n', "\r\n")),
    );
    assert!(project.make("Card.swift", PREVIEW, 0).is_ok());
}

#[test]
fn why_one_is_not_drawn_is_said_and_the_others_files_stop_nothing() {
    let arguments = "#Preview(\"a\", arguments: [1]) { n in Card(n) }";
    let project = Project::new(
        "why",
        &[
            ("Card.swift", CARD),
            ("Arguments.swift", arguments),
            (
                "Nested.swift",
                "struct Outer {\n  struct In: PreviewProvider {\n    static var previews: some View { Card() }\n  }\n}\n",
            ),
            (
                "Large.swift",
                &format!("#Preview {{ L() }}\n{}", "// x\n".repeat(300_000)),
            ),
        ],
    );
    fs::write(project.root().join("Bytes.swift"), b"#Preview { \xff }").unwrap();
    assert!(project.make("Card.swift", PREVIEW, 0).is_ok());
    let failed = |file, text| project.make(file, text, 0);
    let told = failed("Arguments.swift", arguments);
    assert!(
        matches!(&told, Err(Not::Because(why)) if why.contains("`arguments:`")),
        "{told:?}"
    );
    let nested = "struct In: PreviewProvider {\n    static var previews: some View { Card() }\n  }";
    assert_eq!(failed("Nested.swift", nested), because(NESTED));
    assert_eq!(
        failed("Large.swift", "#Preview { L() }"),
        because(TOO_LARGE)
    );
    assert_eq!(failed("Bytes.swift", "#Preview { }"), because(UNREADABLE));
}

#[test]
fn a_stop_and_a_link_are_kept_to() {
    let project = Project::new("stop", &[("Card.swift", CARD)]);
    let outside = project.scratch.path().join("Outside.swift");
    fs::write(&outside, "#Preview { Secret() }").unwrap();
    std::os::unix::fs::symlink(&outside, project.root().join("Link.swift")).unwrap();
    project.make("Card.swift", PREVIEW, 0).unwrap();
    assert_eq!(project.copy("Link.swift"), None);
    let wanted = Wanted {
        file: "Card.swift".into(),
        text: PREVIEW.into(),
        nth: 0,
    };
    let made = make(&project.root(), &wanted, &project.copies, &|| true);
    assert_eq!(made, Err(Not::Stopped));
}

#[test]
fn a_file_with_no_line_break_at_its_end_is_drawn_whole() {
    let project = Project::new("end", &[("Card.swift", CARD.trim_end())]);
    // What the editor's own parse gives of the last one: the call without its closure.
    let made = project.make("Card.swift", "#Preview(\"card\")", 0).unwrap();
    assert_eq!(
        made.function,
        copy::function_name(&hash_of("Card.swift"), 1)
    );
    let copy = project.copy("Card.swift").unwrap();
    assert!(!copy.contains("#Preview"), "{copy}");
    assert!(project.make("Card.swift", PREVIEW, 1).is_ok());
}
