//! The mode a file's name gives it, as Emacs's `auto-mode-alist` does: the names and extensions
//! of each language's files (ADR 0111). Nothing is read from the file.
//!
//! Must not depend on: `window`, `editor` or `command`, or the file system.

use std::path::Path;

use super::{ImageFormat, Mode, sql};

/// The names of Ruby files with no extension, as Bundler, Rake, CocoaPods and the like name
/// them (ADR 0192). Compared exactly.
const RUBY_NAMES: [&str; 12] = [
    "Gemfile",
    "Rakefile",
    "Guardfile",
    "Podfile",
    "Brewfile",
    "Vagrantfile",
    "Capfile",
    "Fastfile",
    "Dangerfile",
    "Steepfile",
    ".irbrc",
    ".pryrc",
];

/// The names of the shells' own files, Bash's and zsh's (ADR 0192). Compared exactly.
const SHELL_NAMES: [&str; 12] = [
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".bash_aliases",
    ".profile",
    ".envrc",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
];

/// The extensions of C++ files, `.h` among them (ADR 0192): C++'s grammar reads a C header
/// well, and C's would read a C++ header wrongly.
const CPP_EXTENSIONS: [&str; 14] = [
    "cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx", "h++", "h", "inl", "ipp", "tpp", "cppm", "ixx",
];

/// The extensions of Ruby files (ADR 0192).
const RUBY_EXTENSIONS: [&str; 7] = [
    "rb", "rake", "gemspec", "ru", "podspec", "jbuilder", "builder",
];

/// The extensions of shell scripts, zsh's among them (ADR 0192).
const SHELL_EXTENSIONS: [&str; 4] = ["sh", "bash", "command", "zsh"];

/// The extensions of Python's files: sources, stubs, and scripts with no console (ADR 0347).
const PYTHON_EXTENSIONS: [&str; 3] = ["py", "pyi", "pyw"];

/// The extensions of files that hold XML (ADR 0362), many with no `<?xml` line that would say so. An SVG is a
/// picture first.
const XML_EXTENSIONS: [&str; 40] = [
    "xml",
    "xsd",
    "xsl",
    "xslt",
    "wsdl",
    "rng",
    "xhtml",
    "xht",
    "pom",
    "iml",
    "fxml",
    "tld",
    // Apple's.
    "plist",
    "stringsdict",
    "entitlements",
    "storyboard",
    "xib",
    "xcscheme",
    "xcworkspacedata",
    // .NET's.
    "csproj",
    "vbproj",
    "fsproj",
    "vcxproj",
    "props",
    "targets",
    "nuspec",
    "resx",
    "xaml",
    "axaml",
    "slnx",
    // Feeds, places, translations and documents.
    "rss",
    "atom",
    "opml",
    "gpx",
    "kml",
    "xliff",
    "xlf",
    "rdf",
    "dita",
    "ditamap",
];

/// The extensions of PHP's files (ADR 0366). Not `inc`, which others use too.
const PHP_EXTENSIONS: [&str; 9] = [
    "php", "phtml", "phps", "php3", "php4", "php5", "php6", "php7", "php8",
];

/// The extensions of Groovy's files, Gradle's build files and Jenkinsfiles among them (ADR 0363).
const GROOVY_EXTENSIONS: [&str; 6] = ["gradle", "groovy", "gvy", "gy", "gsh", "jenkinsfile"];

/// The extensions of Haskell's files (ADR 0375): sources, boot files and `hsc2hs`'s.
const HASKELL_EXTENSIONS: [&str; 3] = ["hs", "hs-boot", "hsc"];

/// The extensions of OCaml's files (ADR 0378): implementations and interfaces.
const OCAML_EXTENSIONS: [&str; 2] = ["ml", "mli"];

/// What OCaml's toplevel runs as it starts, by its whole name (ADR 0378).
const OCAML_INIT_NAME: &str = ".ocamlinit";

/// What a Perl project needs, by its whole name (ADR 0391).
const PERL_NAME: &str = "cpanfile";

/// The file that is a Jenkinsfile by its whole name, or by its start before a dot (ADR 0363).
const JENKINSFILE_NAME: &str = "Jenkinsfile";

/// Cabal's file of a project, whole or by its start before a dot: `cabal.project.local` (ADR 0375, step 6).
const CABAL_PROJECT_NAME: &str = "cabal.project";

/// dune's files by their whole name (ADR 0378, step 6): `dune.inc` is what a rule writes for a `dune` to take in.
const DUNE_NAMES: [&str; 4] = ["dune", "dune-project", DUNE_WORKSPACE_NAME, "dune.inc"];

/// dune's file of a workspace, whole or by its start before a dot: `dune-workspace.dev`.
const DUNE_WORKSPACE_NAME: &str = "dune-workspace";

/// The extensions of Terraform's files, OpenTofu's and others in HCL (ADR 0387).
const TERRAFORM_EXTENSIONS: [&str; 4] = ["tf", "tofu", "tfvars", "hcl"];

/// The file of a program's environment, whole or by its start before a dot: `.env.local` (ADR 0385). One whose ending oso
/// knows is of that mode, as `.env.toml`.
const DOTENV_NAME: &str = ".env";

/// Whether `name` is [`DOTENV_NAME`] with an ending.
fn is_dotenv(name: &str) -> bool {
    (name.split_at_checked(DOTENV_NAME.len()))
        .is_some_and(|(start, end)| start.eq_ignore_ascii_case(DOTENV_NAME) && end.starts_with('.'))
}

/// What may follow the name of an opam file, or its extension (ADR 0378, step 6): dune fills in the first, and `opam
/// lock` writes the second.
const OPAM_ENDS: [&str; 2] = [".template", ".locked"];

/// The files that are Makefiles by their whole name (ADR 0349).
const MAKEFILE_NAMES: [&str; 6] = [
    "Makefile",
    "makefile",
    "GNUmakefile",
    "Makefile.am",
    "Makefile.in",
    "Makefile.inc",
];

/// The files that are Dockerfiles by their whole name, or by its start before a dot (ADR 0349).
const DOCKERFILE_NAMES: [&str; 2] = ["Dockerfile", "Containerfile"];

/// What the name of a Blade template ends in (ADR 0372).
const BLADE_END: &str = ".blade.php";

/// The files that are Justfiles by their whole name, in any case (ADR 0349).
const JUST_NAMES: [&str; 2] = ["justfile", ".justfile"];

impl Mode {
    /// The mode a file's name gives it, as Emacs's `auto-mode-alist` does: only the name decides,
    /// never what the file holds (ADR 0111). Extensions are compared ignoring ASCII case. Which
    /// mode a file's buffer should have is [`crate::buffer::Buffer::file_mode`], which also reads
    /// a shebang where the name gives Fundamental (ADR 0192).
    pub fn for_path(path: &Path) -> Self {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return Self::Fundamental;
        };
        if let Some(mode) = Self::of_whole_name(name) {
            return mode;
        }
        let Some(extension) = Path::new(name).extension().and_then(|e| e.to_str()) else {
            return Self::Fundamental;
        };
        let is = |known: &str| extension.eq_ignore_ascii_case(known);
        if is("rs") {
            Self::Rust
        } else if is("md") || is("markdown") {
            Self::Markdown
        } else if is("toml") {
            Self::Toml
        } else if is("go") {
            Self::Go
        } else if is("ts") || is("mts") || is("cts") {
            Self::TypeScript
        } else if is("tsx") {
            Self::Tsx
        } else if is("js") || is("mjs") || is("cjs") || is("jsx") {
            Self::JavaScript
        } else if let Some(mode) = Self::of_markup_extension(extension) {
            mode
        } else if is("css") {
            Self::Css
        } else if is("scss") {
            Self::Scss
        } else if is("json") || is("jsonc") {
            Self::Json
        } else if is("yaml") || is("yml") {
            Self::Yaml
        } else if is("tex") || is("sty") || is("cls") || is("ltx") {
            Self::Latex
        } else if is("swift") || is("swiftinterface") {
            Self::Swift
        } else if is("org") {
            Self::Org
        } else if is("diff") || is("patch") || is("rej") {
            Self::Diff
        } else if let Some(mode) = Self::of_c_extension(extension) {
            mode
        } else if is("dart") {
            Self::Dart
        } else if is("java") {
            Self::Java
        } else if is("kt") || is("kts") {
            Self::Kotlin
        } else if let Some(mode) = Self::of_script_extension(extension) {
            mode
        } else if let Some(format) = ImageFormat::of_extension(extension) {
            Self::Image(format)
        } else if is("pdf") {
            Self::Pdf
        } else if let Some(mode) = Self::of_name_before_dot(name, extension) {
            mode
        } else {
            Self::Fundamental
        }
    }

    /// The mode of a file of tags, or of rows and columns (ADR 0384), by its extension.
    fn of_markup_extension(extension: &str) -> Option<Self> {
        let any = |known: &[&str]| {
            known
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        };
        if any(&["html", "htm"]) {
            Some(Self::Html)
        } else if any(&XML_EXTENSIONS) {
            Some(Self::Xml)
        } else if any(&["csv", "tsv", "tab"]) {
            Some(Self::Csv)
        } else if any(&["vue"]) {
            Some(Self::Vue)
        } else if any(&PHP_EXTENSIONS) {
            Some(Self::Php)
        } else {
            None
        }
    }

    /// The mode of a file of C, of a language that has C in it, or of C#, by its extension.
    fn of_c_extension(extension: &str) -> Option<Self> {
        let any = |known: &[&str]| {
            known
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        };
        if any(&["c"]) {
            Some(Self::C)
        } else if any(&CPP_EXTENSIONS) {
            Some(Self::Cpp)
        } else if any(&super::objc::EXTENSIONS) {
            Some(Self::ObjectiveC)
        } else if any(&["cs", "csx"]) {
            Some(Self::CSharp)
        } else {
            None
        }
    }

    /// The mode of a script by its extension, in a language that is run from its source.
    fn of_script_extension(extension: &str) -> Option<Self> {
        let any = |known: &[&str]| {
            known
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        };
        if any(&RUBY_EXTENSIONS) {
            Some(Self::Ruby)
        } else if any(&SHELL_EXTENSIONS) {
            Some(Self::Bash)
        } else if any(&PYTHON_EXTENSIONS) {
            Some(Self::Python)
        } else if any(&GROOVY_EXTENSIONS) {
            Some(Self::Groovy)
        } else if any(&HASKELL_EXTENSIONS) {
            Some(Self::Haskell)
        } else if any(&["lhs", "lhs-boot"]) {
            Some(Self::LiterateHaskell)
        } else if any(&OCAML_EXTENSIONS) {
            Some(Self::Ocaml)
        } else if any(&["cabal"]) {
            Some(Self::Cabal)
        } else if any(&["dune"]) {
            Some(Self::Dune)
        } else if any(&["opam"]) {
            Some(Self::Opam)
        } else if any(&TERRAFORM_EXTENSIONS) {
            Some(Self::Terraform)
        } else if any(&["graphql", "gql", "graphqls"]) {
            Some(Self::Graphql)
        } else if any(&["pl", "pm", "psgi"]) {
            Some(Self::Perl)
        } else if any(&["env"]) {
            Some(Self::Dotenv)
        } else if any(&["mll"]) {
            Some(Self::Ocamllex)
        } else if any(&["mly"]) {
            Some(Self::Menhir)
        } else if any(&["mk", "mak"]) {
            Some(Self::Makefile)
        } else if any(&["dockerfile", "containerfile"]) {
            Some(Self::Dockerfile)
        } else if any(&["just"]) {
            Some(Self::Just)
        } else if any(&sql::EXTENSIONS) {
            Some(Self::Sql)
        } else if any(&["el"]) {
            Some(Self::EmacsLisp)
        } else if any(&["lua"]) {
            Some(Self::Lua)
        } else {
            None
        }
    }

    /// The mode of a file named by its start before a dot, with an ending of the project's own, as
    /// `Dockerfile.dev` (ADR 0349) or `Jenkinsfile.release` (ADR 0363): an ending that oso knows comes
    /// first, as in `Dockerfile.md`.
    fn of_name_before_dot(name: &str, extension: &str) -> Option<Self> {
        let (start, _) = name.split_once('.')?;
        if DOCKERFILE_NAMES.contains(&start) && !extension.eq_ignore_ascii_case("dockerignore") {
            Some(Self::Dockerfile)
        } else if start == JENKINSFILE_NAME {
            Some(Self::Groovy)
        } else if start == DUNE_WORKSPACE_NAME {
            Some(Self::Dune)
        } else if start.is_empty() && is_dotenv(name) {
            Some(Self::Dotenv)
        } else if (name.strip_prefix(CABAL_PROJECT_NAME)).is_some_and(|end| end.starts_with('.')) {
            Some(Self::Cabal)
        } else {
            None
        }
    }

    /// The mode of a file known by its whole name, compared exactly but for a Justfile's.
    fn of_whole_name(name: &str) -> Option<Self> {
        // Laravel's templates (ADR 0372), whose last extension is PHP's.
        let end = name.len().checked_sub(BLADE_END.len());
        if (end.and_then(|end| name.get(end..)))
            .is_some_and(|end| end.eq_ignore_ascii_case(BLADE_END))
        {
            return Some(Self::Blade);
        }
        let of_opam = (OPAM_ENDS.iter()).find_map(|end| name.strip_suffix(end));
        if of_opam.is_some_and(|name| name == "opam" || name.ends_with(".opam")) {
            return Some(Self::Opam);
        }
        if name == "Cargo.lock" {
            Some(Self::Toml)
        } else if RUBY_NAMES.contains(&name) {
            Some(Self::Ruby)
        } else if SHELL_NAMES.contains(&name) {
            Some(Self::Bash)
        } else if MAKEFILE_NAMES.contains(&name) {
            Some(Self::Makefile)
        } else if DOCKERFILE_NAMES.contains(&name) {
            Some(Self::Dockerfile)
        } else if name == JENKINSFILE_NAME {
            Some(Self::Groovy)
        } else if DUNE_NAMES.contains(&name) {
            Some(Self::Dune)
        } else if name == "opam" {
            Some(Self::Opam)
        } else if name.eq_ignore_ascii_case(DOTENV_NAME) {
            Some(Self::Dotenv)
        } else if name == CABAL_PROJECT_NAME {
            Some(Self::Cabal)
        } else if name == OCAML_INIT_NAME {
            Some(Self::Ocaml)
        } else if name == PERL_NAME {
            Some(Self::Perl)
        } else if JUST_NAMES
            .iter()
            .any(|just| name.eq_ignore_ascii_case(just))
        {
            Some(Self::Just)
        } else {
            None
        }
    }
}
