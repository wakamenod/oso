//! Tests of what a project's own preview annotations stand for (ADR 0360).
//!
//! Must not depend on: threads or the file system.

use std::time::Duration;

use oso_core::editor::PreviewNames;
use oso_core::rope::Rope;
use oso_syntax::{Document, Highlighted, Language, Queries};

use super::{Classes, Head, Known};

fn classes(text: &str) -> Classes {
    let text = Rope::from(text);
    let mut document = Document::new(Language::Kotlin, text.clone());
    let slice = Duration::from_secs(60);
    let now = oso_platform::thread_time::now;
    let done = document.highlight(&mut Queries::new(), &[], slice, now);
    assert!(matches!(done, Highlighted::Done));
    Classes::of(&text, document.defuns())
}

fn stands_for(files: &[&str], head: &str, name: &str) -> Option<PreviewNames> {
    let files: Vec<Classes> = files.iter().map(|text| classes(text)).collect();
    let (mut found, _) = Known::of(&files).all(&Head::of(head), [&name.to_owned()]);
    found.remove(name)
}

fn some(names: &[&str]) -> Option<PreviewNames> {
    Some(names.iter().map(|name| Some((*name).to_owned())).collect())
}

const CARDS: &str = "package a.ui\n\nimport androidx.compose.ui.tooling.preview.*\n\n\
    @Preview(name = \"Small\", widthDp = 320)\n@Preview(\"Large\")\n@PreviewLightDark\n\
    @Retention(AnnotationRetention.BINARY)\nannotation class Cards\n";

/// An annotation stands for its `@Preview`s and Google's, in its order, and other annotations on it
/// for nothing. One `@Preview` with no name that can be read counts too.
#[test]
fn an_annotation_stands_for_the_previews_it_has() {
    let import = "import a.ui.Cards";
    let all = some(&["Small", "Large", "Light", "Dark"]);
    assert_eq!(stands_for(&[CARDS], import, "Cards"), all);
    let bare = "package a\n@Preview @Preview(name = NAME) internal annotation class Two\n";
    assert_eq!(
        stands_for(&[bare], "package a", "Two"),
        Some(vec![None, None])
    );
    let none = "package a\n@Preview class No\nclass In { @Preview annotation class Inner }\n";
    for name in ["No", "In", "Inner"] {
        assert_eq!(stands_for(&[none], "package a", name), None);
    }
}

/// A name is what the file imports by it, else the package's own, else that of a package imported
/// whole, or it is written with its package.
#[test]
fn a_name_means_what_kotlin_takes_it_for() {
    let other = "package b\n@Preview(\"other\") annotation class Cards\n";
    let files = [CARDS, other];
    let all = some(&["Small", "Large", "Light", "Dark"]);
    let theirs = some(&["other"]);
    let means = |head, name| stands_for(&files, head, name);
    assert_eq!(means("package c\nimport a.ui.Cards", "Cards"), all);
    assert_eq!(means("package b\nimport a.ui.Cards // x", "Cards"), all);
    assert_eq!(means("package b\nimport a.ui.*", "Cards"), theirs);
    assert_eq!(means("package c;import a.ui.*", "Cards"), all);
    assert_eq!(means("package c\nimport a.`ui`.Cards as Mine", "Mine"), all);
    assert_eq!(means("package c\nimport a.ui.Cards as Mine", "Cards"), None);
    assert_eq!(means("package c", "b.Cards"), theirs);
    assert_eq!(means("package c\n// import b.Cards", "Cards"), None);
    assert_eq!(means("package b\nimport lib.Cards", "Cards"), None);
}

/// A project's own annotation of a name of Google's is its own where the name means it, also inside
/// another annotation, and Google's where Google's is imported.
#[test]
fn a_projects_own_light_dark_is_its_own() {
    let own =
        "package a\n@Preview(\"Day\") @Preview(\"Night\") annotation class PreviewLightDark\n";
    let around = "package a\n@PreviewLightDark annotation class Themes\n";
    let files = [own, around];
    let days = some(&["Day", "Night"]);
    assert_eq!(stands_for(&files, "package a", "PreviewLightDark"), days);
    assert_eq!(stands_for(&files, "import a.Themes", "Themes"), days);
    let google = "package a\nimport androidx.compose.ui.tooling.preview.PreviewLightDark\n";
    assert_eq!(stands_for(&files, google, "PreviewLightDark"), None);
    let around = format!("{google}@PreviewLightDark annotation class Themes\n");
    assert_eq!(
        stands_for(&[own, &around], "package a", "Themes"),
        some(&["Light", "Dark"])
    );
}

/// Two definitions of one name give nothing. A circle ends, and too deep or too many is nothing.
#[test]
fn what_cannot_be_told_stands_for_nothing() {
    assert_eq!(stands_for(&[CARDS, CARDS], "package a.ui", "Cards"), None);
    let circle = "package a\n@B @Preview(\"a\") annotation class A\n\
                  @A @Preview(\"b\") annotation class B\n";
    assert_eq!(stands_for(&[circle], "package a", "A"), some(&["b", "a"]));
    let nested = |depth: usize| {
        let mut text = "package a\n@Preview(\"in\") annotation class A0\n".to_owned();
        for at in 1..depth {
            text += &format!("@A{} annotation class A{at}\n", at - 1);
        }
        stands_for(&[&text], "package a", &format!("A{}", depth - 1))
    };
    assert_eq!(nested(8), some(&["in"]));
    assert_eq!(nested(9), some(&[]));
    let many = |count: usize| {
        let text = format!(
            "package a\n{}annotation class Many\n",
            "@Preview\n".repeat(count)
        );
        stands_for(&[&text], "package a", "Many").map(|names| names.len())
    };
    assert_eq!(many(50), Some(50));
    assert_eq!(many(51), Some(0));
}

/// Annotations on annotations that end in no preview are walked no further than the steps allow, one
/// after the other and for all names together.
#[test]
fn a_walk_that_ends_nowhere_is_cut_short() {
    let mut text = "package a\nannotation class None\n".to_owned();
    for at in 0..8 {
        let inner = if at == 0 {
            "None".to_owned()
        } else {
            format!("A{}", at - 1)
        };
        let uses = format!("@{inner} ").repeat(100);
        text += &format!("{uses}annotation class A{at}\n");
    }
    text += "@Preview(\"in\") annotation class Good\n";
    let file = classes(&text);
    let known = Known::of([&file]);
    let head = Head::of("package a");
    let names: Vec<String> = (0..8).map(|at| format!("A{at}")).collect();
    let good = "Good".to_owned();
    let (found, _) = known.all(&head, [&names[7], &good]);
    assert_eq!(
        (found.get("A7"), found.get("Good")),
        (Some(&vec![]), some(&["in"]).as_ref())
    );
    let mut all: Vec<&String> = names.iter().skip(1).collect();
    all.push(&good);
    let (found, _) = known.all(&head, all);
    assert!(
        !found.contains_key("Good"),
        "the steps of all names are used up"
    );
    let wide = format!("package a\n{}", "import a.x.*\n".repeat(3_000));
    assert_eq!(known.all(&Head::of(&wide), [&"No".to_owned()]).0.len(), 0);
    let long = Head::of(&format!("package {0}\nimport {0}*\n", "a.".repeat(20_000)));
    let name = long.meanings("No").map(|full| full.len()).max();
    assert!(name.is_some_and(|name| name < 500));
}

/// Of a file with more annotation classes, or annotations on them, than are kept, the first count.
#[test]
fn a_file_keeps_only_so_many_classes() {
    let classes_of = |count: usize, uses: usize| {
        let one = |at: usize| format!("{}annotation class A{at}\n", "@Preview ".repeat(uses));
        let file = classes(&(0..count).map(one).collect::<String>());
        let (count, used) = file.size();
        (count, used, file.is_cut())
    };
    assert_eq!(classes_of(500, 1), (500, 500, false));
    assert_eq!(classes_of(501, 1), (500, 500, true));
    assert_eq!(classes_of(20, 100), (20, 2_000, false));
    assert_eq!(classes_of(21, 100), (20, 2_000, true));
}

/// Only a name that can be the project's starts a search.
#[test]
fn known_names_start_no_search() {
    let head = Head::of(
        "package a\nimport androidx.compose.ui.tooling.preview.PreviewLightDark\n\
         import a.b.Cards\nimport androidx.compose.runtime.*\n",
    );
    for name in ["Composable", "Preview", "PreviewLightDark", "java.x.Y"] {
        assert!(!head.may_be_own(name), "{name}");
    }
    for name in ["Cards", "PreviewFontScale", "b.Mine"] {
        assert!(head.may_be_own(name), "{name}");
    }
}

/// Only a name that is none of the project's and has `Preview` in it can be a library's, and so can an
/// own annotation that has one on it, beside its own previews.
#[test]
fn a_librarys_annotation_is_told_by_its_name_and_through_an_own_one() {
    let own = "package a\n@Preview(\"Small\") @BrandPreviews annotation class Cards\n\
        @Retention(X) annotation class PreviewMarker\n@Cards annotation class Outer\n";
    let files = [classes(own)];
    let known = Known::of(&files);
    let names = [
        "BrandPreviews",
        "com.brand.PreviewThemes",
        "Cards",
        "Outer",
        "PreviewMarker",
        "Preview",
        "PreviewTest",
        "PreviewLightDark",
        "Composable",
    ]
    .map(str::to_owned);
    let (own, libraries) = known.all(&Head::of("package a"), &names);
    let libraries: Vec<_> = libraries.iter().map(String::as_str).collect();
    assert_eq!(
        libraries,
        ["BrandPreviews", "Cards", "Outer", "com.brand.PreviewThemes"]
    );
    assert_eq!(own.get("Cards").cloned(), some(&["Small"]));
    assert_eq!(own.get("PreviewMarker").cloned(), some(&[]));
}
