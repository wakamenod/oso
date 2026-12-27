//! Which Xcode project and scheme a Swift file's previews are built with (ADR 0360, step 6): what is
//! there to choose from, told by names and by what `swift-bind-xcode` chose before.
//!
//! Must not depend on: the editor, the UI thread or processes: it reads the disk, so it runs on a
//! thread, and starts nothing.
//!
//! - A scheme Xcode made by itself has no file. So with none the project's own name is offered, and
//!   the person can type another.

use std::io::Read;
use std::path::Path;

use oso_platform::file_meta::open_regular_here;
use serde_json::Value;

use super::build::Target;
use crate::app::xcode::look::{Found, look};

/// What `xcode-build-server` wrote for the scheme that `swift-bind-xcode` was given.
const BOUND: &str = "buildServer.json";
const MAX_BOUND: u64 = 64 * 1024;
const MANIFEST: &str = "Package.swift";

const PACKAGE: &str = "This Swift package is in no Xcode project. oso draws SwiftUI previews only \
                       from an Xcode project's app yet.";

/// What there is to choose from: at least one.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) struct Offers {
    all: Vec<Target>,
    /// There is one alone, and it has a file.
    pub(super) sure: bool,
}

impl Offers {
    /// What stands for each in a prompt, and the project it is of.
    pub(super) fn rows(&self) -> impl Iterator<Item = (String, &str)> {
        self.all.iter().map(|one| {
            let same = |other: &&Target| other.scheme == one.scheme;
            let row = match self.all.iter().filter(same).count() {
                1 => one.scheme.clone(),
                _ => format!("{} ({})", one.scheme, one.project),
            };
            (row, one.project.as_str())
        })
    }

    pub(super) fn first(&self) -> &Target {
        &self.all[0]
    }

    /// The one a row that says `answer` stands for, else the scheme of that name in the first
    /// project. None if `xcodebuild` is not given what was typed.
    pub(super) fn named(&self, answer: &str) -> Option<Target> {
        match self.rows().position(|(row, _)| row == answer) {
            Some(at) => Some(self.all[at].clone()),
            None => is_plain(answer).then(|| Target {
                scheme: answer.to_owned(),
                ..self.first().clone()
            }),
        }
    }
}

/// What `file` of the project at `root` can be built with, the bound scheme first.
///
/// # Errors
///
/// Why there is nothing, for a person.
pub(super) fn offers(file: &Path, root: &Path) -> Result<Offers, String> {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let (file, real_root) = (real(file), real(root));
    let from = file.parent().unwrap_or(&real_root);
    let found = look(from, &real_root).map_err(|why| {
        let mut above = (from.ancestors()).take_while(|dir| dir.starts_with(&real_root));
        match above.any(|dir| dir.join(MANIFEST).is_file()) {
            true => PACKAGE.to_owned(),
            false => why,
        }
    })?;
    Ok(of(&found))
}

fn of(found: &Found) -> Offers {
    let target = |project: &crate::app::xcode::look::Project, scheme: &str| Target {
        dir: found.dir.clone(),
        project: project.name.clone(),
        workspace: project.workspace,
        scheme: scheme.to_owned(),
    };
    let mut all: Vec<Target> = (found.projects.iter())
        .flat_map(|project| project.schemes.iter().map(|scheme| target(project, scheme)))
        .filter(|target| is_plain(&target.scheme))
        .collect();
    let sure = all.len() == 1;
    if all.is_empty() {
        all.extend(found.projects.iter().map(|project| {
            let name = Path::new(&project.name).file_stem().unwrap_or_default();
            target(project, &name.to_string_lossy())
        }));
    }
    let Some(bound) = bound(&found.dir) else {
        return Offers { all, sure };
    };
    match all.iter().any(|one| one.scheme == bound) {
        true => all.sort_by_key(|one| one.scheme != bound),
        false => {
            let other = Target {
                scheme: bound,
                ..all[0].clone()
            };
            all.insert(0, other);
        }
    }
    Offers {
        sure: sure && all.len() == 1,
        all,
    }
}

/// The scheme the file of `xcode-build-server` in `dir` names. It is the project's, so it only says
/// what is offered first.
fn bound(dir: &Path) -> Option<String> {
    let (file, _) = open_regular_here(&dir.join(BOUND)).ok()??;
    let mut text = String::new();
    file.take(MAX_BOUND).read_to_string(&mut text).ok()?;
    let said: Value = serde_json::from_str(&text).ok()?;
    (said.get("scheme")?.as_str())
        .filter(|scheme| is_plain(scheme))
        .map(str::to_owned)
}

/// Whether `xcodebuild` is given a scheme of this name.
fn is_plain(scheme: &str) -> bool {
    !scheme.is_empty() && !scheme.starts_with('-') && !scheme.contains(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saver::tests::Scratch;

    fn rows(offers: &Offers) -> Vec<String> {
        offers.rows().map(|(row, _)| row).collect()
    }

    fn file(scratch: &Scratch, path: &str, bytes: &[u8]) -> std::path::PathBuf {
        let folder = scratch.path().join(path);
        std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
        scratch.file(path, bytes)
    }

    fn shared(project: &str, scheme: &str) -> String {
        format!("{project}/xcshareddata/xcschemes/{scheme}.xcscheme")
    }

    #[test]
    fn the_nearest_projects_schemes_are_offered_and_one_alone_is_sure() {
        let scratch = Scratch::new("preview-scheme");
        let card = file(&scratch, "Packages/Kit/Sources/Card.swift", b"");
        file(&scratch, "Packages/Kit/Package.swift", b"");
        let look = || offers(&card, scratch.path());
        assert_eq!(look(), Err(PACKAGE.to_owned()));
        // The app's project is above the package.
        std::fs::create_dir(scratch.path().join("Shop.xcodeproj")).unwrap();
        let none = look().unwrap();
        assert_eq!((rows(&none), none.sure), (vec!["Shop".to_owned()], false));
        file(&scratch, &shared("Shop.xcodeproj", "Shop App"), b"");
        let one = look().unwrap();
        assert_eq!((rows(&one), one.sure), (vec!["Shop App".to_owned()], true));
        assert_eq!(one.first().project, "Shop.xcodeproj");
        file(&scratch, &shared("Shop.xcodeproj", "Widgets"), b"");
        let two = look().unwrap();
        assert_eq!((rows(&two).len(), two.sure), (2, false));
        // One that would be an option is not offered.
        file(&scratch, &shared("Shop.xcodeproj", "-quiet"), b"");
        assert_eq!(rows(&look().unwrap()).len(), 2);
        let bare = Scratch::new("preview-scheme-none");
        let why = offers(&file(&bare, "Card.swift", b""), bare.path()).unwrap_err();
        assert!(why.starts_with("No .xcworkspace"), "{why}");
    }

    #[test]
    fn the_bound_scheme_comes_first_also_with_no_file_of_its_own() {
        let scratch = Scratch::new("preview-scheme-bound");
        let card = file(&scratch, "Card.swift", b"");
        for scheme in ["A", "B"] {
            file(&scratch, &shared("Shop.xcodeproj", scheme), b"");
        }
        let with = |said: &str| {
            file(&scratch, BOUND, said.as_bytes());
            rows(&offers(&card, scratch.path()).unwrap())
        };
        assert_eq!(with(r#"{"scheme": "B"}"#), ["B", "A"]);
        assert_eq!(with(r#"{"scheme": "C"}"#), ["C", "A", "B"]);
        for other in ["", "[]", r#"{"scheme": 1}"#, r#"{"scheme": "-x"}"#] {
            assert_eq!(with(other), ["A", "B"], "{other}");
        }
    }

    #[test]
    fn a_row_stands_for_its_own_project_and_what_is_typed_for_the_first() {
        let scratch = Scratch::new("preview-scheme-two");
        let card = file(&scratch, "Card.swift", b"");
        for project in ["One.xcodeproj", "Two.xcodeproj"] {
            file(&scratch, &shared(project, "App"), b"");
        }
        file(&scratch, &shared("Two.xcodeproj", "Tool"), b"");
        let offers = offers(&card, scratch.path()).unwrap();
        assert_eq!(
            rows(&offers),
            ["App (One.xcodeproj)", "App (Two.xcodeproj)", "Tool"]
        );
        let named = |answer: &str| {
            let target = offers.named(answer).unwrap();
            (target.project, target.scheme)
        };
        let pair = |project: &str, scheme: &str| (project.to_owned(), scheme.to_owned());
        assert_eq!(named("App (Two.xcodeproj)"), pair("Two.xcodeproj", "App"));
        assert_eq!(named("Tool"), pair("Two.xcodeproj", "Tool"));
        assert_eq!(named("Typed"), pair("One.xcodeproj", "Typed"));
        for bad in ["", "-quiet", "A\nB", "A\u{0}"] {
            assert_eq!(offers.named(bad), None, "{bad:?}");
        }
    }
}
