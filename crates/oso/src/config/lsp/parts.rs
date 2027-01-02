//! What an entry of the server table says of where its program is found, of the directory oso keeps
//! for it (ADR 0138, ADR 0356) and of the files it does not follow.
//!
//! Must not depend on: `app`, `dispatch` or the file system, as `[lsp]`'s parsing.

/// A program in the project's directory `dir`, such as `node_modules/.bin`, run with `args`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InProject {
    pub dir: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// It starts with `dir` first in its `PATH`: OCaml's server alone (ADR 0378).
    pub dir_first: bool,
}

/// A program of a Flutter or Dart SDK.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InSdk {
    /// `[flutter] sdk`, as written, which decides alone when given.
    pub sdk: Option<String>,
}

/// While anything is at `file`'s name under the root, `program` is run with `args`: the
/// project's in `node_modules/.bin`, else the one on `PATH`, once `file` passes the checks a
/// program inside the project does; and nothing else of the entry, even when neither is found
/// (ADR 0138, as amended 2026-12-22). Likewise, when the entry's command, as found, is
/// `<package>/bin/<name>` once links are followed and `<package>/<in_package>` is there,
/// `program` on `PATH` runs in its place, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhenThere {
    pub file: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// What `file` there means, for a person.
    pub means: &'static str,
    /// The file that tells the command's package, as `file` tells the project's.
    pub in_package: &'static str,
    /// What `in_package` there means, for a person, before the command's path.
    pub means_in_package: &'static str,
}

/// Where a program is looked for after `PATH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlsoIn {
    Nowhere,
    /// `$CARGO_HOME/bin`, else `~/.cargo/bin`.
    CargoBin,
    /// `$GOBIN`, else the first `$GOPATH` entry's `bin`, else `~/go/bin`.
    GoBin,
    /// `~/.local/bin`, where `uv tool install` puts programs (ADR 0347).
    LocalBin,
    /// `~/.dotnet/tools`, where `dotnet tool install --global` puts programs (ADR 0390).
    DotnetTools,
}

/// How oso keeps the directory of a server's data. `app/servers/data.rs` has what each means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeps {
    /// jdtls's, one for each oso process on a root, unless `command` names one (ADR 0356).
    Jdtls,
    /// kotlin-lsp's, one for a root, with a word on its first import (ADR 0359).
    KotlinLsp,
}

/// A language only one of the servers an entry may be reads (ADR 0367).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub of: oso_lsp::server::Needs,
    /// The program that server runs for the language, found on `PATH` as the server finds it.
    pub program: &'static str,
    /// What the person is told without it.
    pub without: &'static str,
    /// What the person is told without it where the server is itself a script that it runs.
    pub server_without: &'static str,
}

/// The files of an entry's modes it does not follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skips {
    Nothing,
    /// zsh's: `.zsh` files, ignoring ASCII case, zsh's own start-up files, and a file whose
    /// shebang runs zsh, which Bash's mode holds but ShellCheck refuses.
    Zsh,
    /// `.hsc` files, which are Haskell only once `hsc2hs` has read them (ADR 0375).
    Hsc,
    /// What is neither `.ml` nor `.mli`, in any letter case: `.ocamlinit` and scripts, which belong to
    /// no build (ADR 0378).
    OcamlScripts,
}

/// The names of zsh's start-up files, compared exactly, as `Mode::for_path` does.
pub(in crate::config) const ZSH_NAMES: [&str; 5] =
    [".zshrc", ".zshenv", ".zprofile", ".zlogin", ".zlogout"];

impl Skips {
    /// Whether a file at `path`, whose first line names the interpreter `interpreter` gives,
    /// is one of those skipped. The first line is read only once the name has not decided.
    pub fn covers(
        self,
        path: &std::path::Path,
        interpreter: impl FnOnce() -> Option<&'static str>,
    ) -> bool {
        match self {
            Self::Nothing => false,
            Self::Hsc => path.extension().is_some_and(|extension| extension == "hsc"),
            Self::OcamlScripts => !path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("ml") || extension.eq_ignore_ascii_case("mli")
            }),
            Self::Zsh => {
                let named = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        ZSH_NAMES.contains(&name)
                            || std::path::Path::new(name)
                                .extension()
                                .is_some_and(|extension| extension.eq_ignore_ascii_case("zsh"))
                    });
                named || interpreter() == Some("zsh")
            }
        }
    }
}

/// A program that a server would start, and oso keeps from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Withheld {
    /// What `*LSP*` says of it at each start.
    pub note: &'static str,
    /// Why the server does not start on Windows, where it cannot be kept from the program.
    pub on_windows: &'static str,
    /// Why it does not start through a program that stands in for it, after the words on which that is.
    pub by_a_stand_in: &'static str,
}

/// Why a built-in entry is off until the person turns it on by `enabled = true` (ADR 0390).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Off {
    /// What the echo area says where its program is installed: no wider than 80 columns, which it would cut.
    pub says: &'static str,
    /// What `*LSP*` says of it, line by line.
    pub more: &'static [&'static str],
}
