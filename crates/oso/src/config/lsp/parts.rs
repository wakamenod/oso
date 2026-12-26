//! What an entry of the server table says of where its program is found and of the directory oso
//! keeps for it (ADR 0138, ADR 0356).
//!
//! Must not depend on: `app`, `dispatch` or the file system, as `[lsp]`'s parsing.

/// A program in the project's directory `dir`, such as `node_modules/.bin`, run with `args`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InProject {
    pub dir: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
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
