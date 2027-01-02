//! Which icon says what a file or another thing is, and in which colour (ADR 0355): a file's by the
//! mode its name gives it.
//!
//! Must not depend on: a file's contents or the disk; a name says all of it.

use std::path::Path;

use oso_core::buffer::{Buffer, Mode};
use oso_core::complete::PickedKind;
use oso_core::syntax::Highlight;
use oso_render::{Face, Icon};

use crate::dired::Row;
use crate::dispatch::picked_kind;

/// The icon of what a row that picks a file or a buffer stands for, whose text is `name`: a
/// buffer's name, or a path.
pub(super) fn of_picked(kind: PickedKind, name: &str) -> (Icon, Face) {
    match kind {
        PickedKind::File => of_file(file_name(name)),
        PickedKind::Directory => (Icon::Folder, Face::IconBlue),
        PickedKind::Page => (Icon::WebPage, Face::IconCyan),
        PickedKind::Terminal => (Icon::Terminal, Face::IconGreen),
        PickedKind::Session => (Icon::Session, Face::IconSky),
        PickedKind::Changes => (Icon::Branch, Face::IconBlue),
        PickedKind::List => (Icon::List, Face::CompletionAnnotation),
    }
}

/// The icon of what `buffer` shows, as a list of buffers says it.
pub(super) fn of_buffer(buffer: &Buffer) -> (Icon, Face) {
    of_picked(picked_kind(buffer), buffer.name())
}

/// A buffer's name without what tells it from another of its file's name, `mod.rs<forecast>` (ADR
/// 0088).
fn file_name(name: &str) -> &str {
    (name.strip_suffix('>'))
        .and_then(|name| name.rsplit_once('<'))
        .map_or(name, |(file, _)| file)
}

/// The icon of the file at `path`: its language's, else a shape of oso's own, a document's where
/// nothing more is known, in the annotation's quiet colour.
pub(in crate::app) fn of_file(path: &str) -> (Icon, Face) {
    let path = Path::new(path);
    match Mode::for_path(path) {
        Mode::Rust => (Icon::Rust, Face::IconOrange),
        Mode::Markdown => (Icon::Markdown, Face::IconBlue),
        Mode::Toml => (Icon::Toml, Face::IconYellow),
        Mode::Yaml => (Icon::Yaml, Face::IconMagenta),
        Mode::Json => (Icon::Json, Face::IconYellow),
        Mode::Go => (Icon::Go, Face::IconCyan),
        Mode::TypeScript => (Icon::TypeScript, Face::IconBlue),
        Mode::Tsx => (Icon::React, Face::IconCyan),
        Mode::JavaScript => (Icon::JavaScript, Face::IconYellow),
        Mode::Html => (Icon::Html, Face::IconOrange),
        Mode::Xml => (Icon::Xml, Face::IconBlue),
        Mode::Vue => (Icon::Vue, Face::IconGreen),
        // Blade's is PHP's for now (ADR 0372).
        Mode::Php | Mode::Blade => (Icon::Php, Face::IconMagenta),
        Mode::Css => (Icon::Css, Face::IconBlue),
        Mode::Scss => (Icon::Css, Face::IconMagenta),
        Mode::Terraform => (Icon::Terraform, Face::IconMagenta),
        Mode::Graphql => (Icon::Graphql, Face::IconMagenta),
        Mode::Perl => (Icon::Perl, Face::IconBlue),
        Mode::C => (Icon::C, Face::IconBlue),
        Mode::Cpp => (Icon::Cpp, Face::IconBlue),
        Mode::Ruby => (Icon::Ruby, Face::IconRed),
        Mode::Bash => (Icon::Bash, Face::IconGreen),
        Mode::Dart => (Icon::Dart, Face::IconCyan),
        Mode::Python => (Icon::Python, Face::IconBlue),
        Mode::Java => (Icon::Java, Face::IconRed),
        Mode::CSharp => (Icon::CSharp, Face::IconMagenta),
        Mode::Kotlin => (Icon::Kotlin, Face::IconMagenta),
        Mode::Groovy => (Icon::Groovy, Face::IconCyan),
        Mode::ObjectiveC => (Icon::ObjectiveC, Face::IconBlue),
        Mode::Haskell | Mode::LiterateHaskell | Mode::Cabal => (Icon::Haskell, Face::IconMagenta),
        Mode::Ocaml | Mode::Dune | Mode::Opam | Mode::Ocamllex | Mode::Menhir => {
            (Icon::Ocaml, Face::IconOrange)
        }
        Mode::Dotenv => (Icon::Dotenv, Face::IconYellow),
        Mode::Dockerfile => (Icon::Docker, Face::IconSky),
        Mode::EmacsLisp => (Icon::Emacs, Face::IconMagenta),
        Mode::Lua => (Icon::Lua, Face::IconBlue),
        Mode::Swift => (Icon::Swift, Face::IconOrange),
        Mode::Makefile | Mode::Just => (Icon::Settings, Face::CompletionAnnotation),
        Mode::Csv => (Icon::Table, Face::IconGreen),
        Mode::Org => (Icon::Document, Face::IconGreen),
        Mode::Latex => (Icon::Latex, Face::IconGreen),
        Mode::Pdf => (Icon::Document, Face::IconRed),
        Mode::Image(_) => (Icon::Document, Face::IconMagenta),
        // oso does not colour Svelte's text yet, so it has no mode.
        _ if has_extension(path, "svelte") => (Icon::Svelte, Face::IconRed),
        _ => (Icon::Document, Face::CompletionAnnotation),
    }
}

/// The icon of a directory listing's row (ADR 0134): a folder where `RET` lists, `.` and `..` among
/// them, the quiet document of a pipe, a socket or a device, whose name says nothing of it, and a
/// file's by its own name, a link's too.
pub(super) fn of_listed(row: &Row) -> (Icon, Face) {
    if row.enters {
        (Icon::Folder, Face::IconBlue)
    } else if row.face == Some(Highlight::DiredSpecial) {
        (Icon::Document, Face::CompletionAnnotation)
    } else {
        of_file(&row.name.to_string_lossy())
    }
}

/// Whether `path` ends in `.known`, whatever the case.
fn has_extension(path: &Path, known: &str) -> bool {
    (path.extension()).is_some_and(|extension| extension.eq_ignore_ascii_case(known))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seven kinds of files, chosen together (ADR 0355).
    #[test]
    fn the_later_languages_have_the_icons_chosen_for_them() {
        for (name, icon, face) in [
            (".env", Icon::Dotenv, Face::IconYellow),
            (".env.local", Icon::Dotenv, Face::IconYellow),
            ("prod.env", Icon::Dotenv, Face::IconYellow),
            ("a.scss", Icon::Css, Face::IconMagenta),
            ("main.tf", Icon::Terraform, Face::IconMagenta),
            ("a.graphql", Icon::Graphql, Face::IconMagenta),
            ("a.cs", Icon::CSharp, Face::IconMagenta),
            ("a.pl", Icon::Perl, Face::IconBlue),
            ("a.tex", Icon::Latex, Face::IconGreen),
            ("prod.tfvars", Icon::Terraform, Face::IconMagenta),
        ] {
            assert_eq!(of_file(name), (icon, face), "{name}");
        }
    }

    #[test]
    fn a_files_icon_is_its_languages_by_name_or_path() {
        let icon = |name| of_picked(PickedKind::File, name).0;
        assert_eq!(icon("rain.rs"), Icon::Rust);
        assert_eq!(icon("~/work/weather/Cargo.toml"), Icon::Toml);
        assert_eq!(icon("Cargo.lock"), Icon::Toml);
        assert_eq!(icon("Dockerfile"), Icon::Docker);
        assert_eq!(icon("Forecast.java"), Icon::Java);
        assert_eq!(icon("build.gradle.kts"), Icon::Kotlin);
        assert_eq!(icon("build.gradle"), Icon::Groovy);
        assert_eq!(icon("Jenkinsfile"), Icon::Groovy);
        assert_eq!(icon("main.m"), Icon::ObjectiveC);
        assert_eq!(icon("Bridge.mm"), Icon::ObjectiveC);
        assert_eq!(icon("Main.hs"), Icon::Haskell);
        assert_eq!(icon("Main.lhs"), Icon::Haskell);
        assert_eq!(icon("weather.cabal"), Icon::Haskell);
        assert_eq!(icon("cabal.project"), Icon::Haskell);
        for name in ["tide.ml", "tide.mli", "dune", "dune-project", "tide.opam"] {
            assert_eq!(icon(name), Icon::Ocaml, "{name}");
        }
        assert_eq!(icon("Info.plist"), Icon::Xml);
        assert_eq!(icon("App.vue"), Icon::Vue);
        assert_eq!(icon("index.php"), Icon::Php);
        assert_eq!(icon("home.blade.php"), Icon::Php);
        assert_eq!(icon("Chart.SVELTE"), Icon::Svelte);
        // Two buffers of one file name (ADR 0088).
        assert_eq!(icon("mod.rs<forecast>"), Icon::Rust);
    }

    #[test]
    fn a_file_of_no_language_is_a_quiet_document() {
        for name in ["*scratch*", "LICENSE", "notes.txt", "", ">", "<>"] {
            assert_eq!(
                of_picked(PickedKind::File, name),
                (Icon::Document, Face::CompletionAnnotation),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_listings_row_has_a_folder_its_files_icon_or_a_quiet_document() {
        let row = |name: &str, enters, face| Row {
            name: name.into(),
            enters,
            modified: None,
            len: 0,
            face,
            name_len: name.len(),
            target_len: None,
        };
        let icon = |name, enters, face| of_listed(&row(name, enters, face));
        let folder = (Icon::Folder, Face::IconBlue);
        let quiet = (Icon::Document, Face::CompletionAnnotation);
        let rust = (Icon::Rust, Face::IconOrange);
        // A directory's own name says no language, nor does that of a link to one.
        for name in [".", "..", "src", "main.rs"] {
            assert_eq!(icon(name, true, Some(Highlight::DiredDirectory)), folder);
        }
        assert_eq!(
            icon("latest.rs", true, Some(Highlight::DiredSymlink)),
            folder
        );
        assert_eq!(icon("main.rs", false, None), rust);
        assert_eq!(icon("main.rs", false, Some(Highlight::DiredSymlink)), rust);
        assert_eq!(
            icon("main.rs", false, Some(Highlight::DiredBrokenSymlink)),
            rust
        );
        // A pipe, a socket or a device.
        assert_eq!(icon("main.rs", false, Some(Highlight::DiredSpecial)), quiet);
        // A program: its language's, or a document (the author, 2027-01-01).
        let program = Some(Highlight::DiredExecutable);
        assert_eq!(
            icon("build.sh", false, program),
            (Icon::Bash, Face::IconGreen)
        );
        assert_eq!(icon("deploy", false, program), quiet);
    }

    /// A page's or a session's name never gives it a file's icon: its kind alone does.
    #[test]
    fn only_a_file_takes_its_icon_from_its_name() {
        use PickedKind::{Changes, Directory, List, Page, Session, Terminal};
        for kind in [Directory, Page, Terminal, Session, Changes, List] {
            assert_eq!(of_picked(kind, "main.rs"), of_picked(kind, "other"));
        }
    }
}
