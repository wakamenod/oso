//! A program as words, for the state that `oso-restart` hands over (ADR 0361, step 8c), and back.
//!
//! Must not depend on: the disk, or how a process starts. What is read back is looked for again before each start, as any
//! program is.
//!
//! - One of oso's own names comes back only as one of [`NAMES`], [`PACKAGES`] or [`WRAPPERS`], never as whatever the words say. Each row
//!   checks as it is made that its program is one of them ([`Program::is_listed`]), so the tests of a new tool fail until its
//!   name is here.

use std::path::{Path, PathBuf};

use super::{Dart, Package, Program, Python, SdkTool, Wrapper};

/// oso's own names of programs on `PATH`.
const NAMES: &[&str] = &[
    "bun", "bundle", "cabal", "cargo", "cmake", "dune", "go", "gradle", "just", "make", "mvn",
    "node", "npm", "pnpm", "rake", "rspec", "ruby", "stack", "swift", "yarn",
];
/// The programs of packages in `node_modules/.bin`.
const PACKAGES: &[&str] = &["jest", "vitest"];
/// The scripts by which a project brings its own build tool.
const WRAPPERS: &[&str] = &["gradlew", "mvnw"];

fn known(names: &[&'static str], name: &str) -> Option<&'static str> {
    names.iter().find(|known| **known == name).copied()
}

/// `path` as text, if it is.
fn said(path: &Path) -> Option<String> {
    path.to_str().map(str::to_owned)
}

fn absolute(path: &str) -> Option<PathBuf> {
    Some(PathBuf::from(path)).filter(|path| path.is_absolute())
}

impl Program {
    /// Whether a restart hands it over by its name: a program that oso names is on a list here.
    pub(in crate::app::runs) fn is_listed(&self) -> bool {
        match self {
            Self::Named(name) => known(NAMES, name).is_some(),
            Self::Package(package) => known(PACKAGES, package.name).is_some(),
            Self::Wrapper(wrapper) => known(WRAPPERS, wrapper.name).is_some(),
            Self::Own(_) | Self::Python(_) | Self::Dart(_) | Self::Dune => true,
        }
    }

    /// Its kind and what names it; `None` for what [`Program::carried`] would not take.
    pub(in crate::app::runs) fn to_carry(&self) -> Option<Vec<String>> {
        let words = match self {
            Self::Named(name) => vec!["named".to_owned(), known(NAMES, name)?.to_owned()],
            Self::Own(program) => vec!["own".to_owned(), program.clone()],
            Self::Python(Python::Own) => vec!["venv".to_owned()],
            Self::Python(Python::Main(main)) => vec!["main-venv".to_owned(), said(main)?],
            Self::Python(Python::OnPath) => vec!["python".to_owned()],
            Self::Package(Package { at, name }) => {
                let name = known(PACKAGES, name)?.to_owned();
                vec!["package".to_owned(), said(at)?, name]
            }
            Self::Wrapper(Wrapper { at, name }) => {
                let name = known(WRAPPERS, name)?.to_owned();
                vec!["wrapper".to_owned(), said(at)?, name]
            }
            Self::Dune => vec!["switch-dune".to_owned()],
            Self::Dart(dart) => {
                let tool = match dart.tool {
                    SdkTool::Dart => "dart",
                    SdkTool::Flutter => "flutter",
                };
                let sdk = dart
                    .sdk
                    .as_ref()
                    .map_or(String::new(), |sdk| format!("={sdk}"));
                let mut words = vec![
                    tool.to_owned(),
                    said(&dart.path)?,
                    said(&dart.package)?,
                    sdk,
                ];
                words.extend(dart.env.iter().cloned());
                words
            }
        };
        Some(words)
    }

    /// The program that `words` say.
    pub(in crate::app::runs) fn carried(words: &[String]) -> Option<Self> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        Some(match words.as_slice() {
            ["named", name] => Self::Named(known(NAMES, name)?),
            ["own", program] if !program.is_empty() => Self::Own((*program).to_owned()),
            ["venv"] => Self::Python(Python::Own),
            ["main-venv", main] => Self::Python(Python::Main(absolute(main)?)),
            ["python"] => Self::Python(Python::OnPath),
            ["switch-dune"] => Self::Dune,
            ["package", at, name] => Self::Package(Package {
                at: below(at)?,
                name: known(PACKAGES, name)?,
            }),
            ["wrapper", at, name] => Self::Wrapper(Wrapper {
                at: below(at)?,
                name: known(WRAPPERS, name)?,
            }),
            [tool @ ("dart" | "flutter"), path, package, sdk, env @ ..] => Self::Dart(Dart {
                path: absolute(path)?,
                package: absolute(package)?,
                tool: if *tool == "dart" {
                    SdkTool::Dart
                } else {
                    SdkTool::Flutter
                },
                sdk: match sdk.strip_prefix('=') {
                    Some(sdk) => Some(sdk.to_owned()),
                    None if sdk.is_empty() => None,
                    None => return None,
                },
                env: env.iter().map(|name| (*name).to_owned()).collect(),
            }),
            _ => return None,
        })
    }
}

/// `path`, if it leads nowhere but down.
pub(in crate::app::runs) fn below(path: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    let down = |part| matches!(part, std::path::Component::Normal(_));
    path.components().all(down).then_some(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn dart(tool: SdkTool, sdk: Option<&str>, env: &[&str]) -> Program {
        Program::Dart(Dart {
            path: "/sdk/bin/dart".into(),
            package: "/w/app".into(),
            tool,
            sdk: sdk.map(str::to_owned),
            env: env.iter().map(|name| (*name).to_owned()).collect(),
        })
    }

    #[test]
    fn every_kind_of_program_comes_back() {
        let mut all = vec![
            Program::Own("/opt/x".into()),
            Program::Python(Python::Own),
            Program::Python(Python::Main("/w/main".into())),
            Program::Python(Python::OnPath),
            Program::Dune,
            Program::Package(Package {
                at: "web/a".into(),
                name: "jest",
            }),
            Program::Package(Package {
                at: PathBuf::new(),
                name: "vitest",
            }),
            Program::Wrapper(Wrapper {
                at: "app".into(),
                name: "gradlew",
            }),
            dart(SdkTool::Dart, None, &[]),
            dart(SdkTool::Flutter, Some(""), &["A", "B"]),
            dart(SdkTool::Flutter, Some("~/sdk"), &[]),
        ];
        all.extend(NAMES.iter().map(|name| Program::Named(name)));
        for program in all {
            let words = program.to_carry().unwrap();
            assert_eq!(Program::carried(&words), Some(program), "{words:?}");
        }
    }

    #[test]
    fn nothing_else_is_a_program() {
        for words in [
            &[][..],
            &["named"],
            &["named", "sh"],
            &["named", "cargo", "x"],
            &["own", ""],
            &["main-venv", "main"],
            &["package", "../a", "jest"],
            &["package", "/a", "jest"],
            &["package", "a", "npm"],
            &["wrapper", "../a", "gradlew"],
            &["wrapper", "", "gradle"],
            &["dart", "bin/dart", "/w", ""],
            &["dart", "/bin/dart", "w", ""],
            &["dart", "/bin/dart", "/w", "sdk"],
            &["dart", "/bin/dart", "/w"],
            &["gradle", "x"],
            &["switch-dune", "ocamlc"],
        ] {
            let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
            assert_eq!(Program::carried(&words), None, "{words:?}");
        }
        assert_eq!(Program::Named("sh").to_carry(), None);
    }
}
