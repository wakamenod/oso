//! Which keys a buffer takes, what its modeline calls it, and which language it holds (ADR
//! 0064, ADR 0111). This is a closed list until major modes arrive in M3, which replace it with
//! something the tip crate can add to.
//!
//! Must not depend on: `window`, `editor` or `command`.

use std::path::Path;

mod image;
mod indenting;
mod interpreter;
mod sql;
pub use image::ImageFormat;
pub(crate) use interpreter::{FIRST_LINE_MAX, first_line, interpreter, mode_of_interpreter};
pub use sql::{SqlDialect, SqlDialects};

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

/// The files that are Justfiles by their whole name, in any case (ADR 0349).
const JUST_NAMES: [&str; 2] = ["justfile", ".justfile"];

/// Which keys a buffer takes, what its modeline calls it, and which language it holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// A buffer of the user's in no language oso knows, or `*Messages*`.
    #[default]
    Fundamental,
    /// The list of emergency copies.
    CopyList,
    /// The text of one emergency copy, or how it differs from its file.
    CopyView,
    /// The list of agent sessions, `*Spaces*` (ADR 0121).
    Sessions,
    /// Rust source.
    Rust,
    /// Markdown.
    Markdown,
    /// TOML.
    Toml,
    /// Go source (ADR 0138), highlighted (ADR 0147).
    Go,
    /// TypeScript (ADR 0138), highlighted (ADR 0147).
    TypeScript,
    /// TypeScript with JSX, `.tsx` (ADR 0138), highlighted with a grammar of its own (ADR 0147).
    Tsx,
    /// JavaScript, JSX among it (ADR 0138), highlighted (ADR 0147).
    JavaScript,
    /// HTML, its `<script>` and `<style>` highlighted as the code they hold (ADR 0157).
    Html,
    /// CSS (ADR 0157).
    Css,
    /// JSON, comments allowed (ADR 0157).
    Json,
    /// YAML (ADR 0157).
    Yaml,
    /// C source (ADR 0192).
    C,
    /// C++ source, C headers (`.h`) among it (ADR 0192).
    Cpp,
    /// Ruby source (ADR 0192).
    Ruby,
    /// Shell scripts: Bash, and zsh's files, which no server follows (ADR 0192).
    Bash,
    /// Dart source (ADR 0343).
    Dart,
    /// Python source and its stubs (ADR 0347).
    Python,
    /// Java source (ADR 0356).
    Java,
    /// Kotlin source and scripts (ADR 0359).
    Kotlin,
    /// A Makefile, whose recipe lines keep the TAB they start with (ADR 0349).
    Makefile,
    /// A Dockerfile or a Containerfile (ADR 0349).
    Dockerfile,
    /// A Justfile (ADR 0349).
    Just,
    /// SQL, in any dialect (ADR 0348).
    Sql,
    /// Emacs Lisp, `.el` (ADR 0228). A compressed `.el.gz` is not opened as Lisp.
    EmacsLisp,
    /// Lua (ADR 0228).
    Lua,
    /// LaTeX.
    Latex,
    /// Swift.
    Swift,
    /// Org (ADR 0228): its lines are read by [`crate::org`]. Opening one runs nothing.
    Org,
    /// A unified diff, `.diff`, `.patch` or `.rej` (ADR 0334): its lines coloured by what they are,
    /// read-only until `C-x C-q`, with keys that move by hunk and file and visit a hunk's source.
    Diff,
    /// `*Brief*`, a worktree session's brief being written (ADR 0121).
    Brief,
    /// A native session's composer, docked under its transcript (ADR 0165, step 2; ADR 0170).
    Composer,
    /// `*Worktrees*`, a repository's linked worktrees (ADR 0121).
    Worktrees,
    /// `*pulls: SPACE*`, the pull requests a space's worktrees opened, which the host writes
    /// (ADR 0243).
    SpacePulls,
    /// `*finish: SPACE*`, the plan a space's finish carries out once the person says `y`
    /// (ADR 0275).
    SpaceFinish,
    /// `*delete: spaces*`, the plan of deleting closed spaces (ADR 0275).
    SpaceDelete,
    /// `*Session Hosts*`, the native sessions' hosts in oso's private directory (ADR 0312,
    /// step 6b).
    SessionHosts,
    /// A review's buffer (ADR 0122).
    Review,
    /// A review's files pane: one row a file (ADR 0122, step 6b).
    ReviewFiles,
    /// A pull request review.s commit list, a strip above the review: one row a commit (ADR
    /// 0167).
    ReviewCommits,
    /// `*review message*`, the message of a review's comments before it is sent to an agent
    /// session (ADR 0122, step 12): the person's to change.
    ReviewMessage,
    /// A terminal (ADR 0120): its keys go to the program in it, but for oso's own.
    Terminal,
    /// A terminal's screen and scrollback frozen in copy mode, `NAME (copy)`, read-only (ADR
    /// 0203): every text command works in it, and `q` goes back to the terminal.
    TerminalCopy,
    /// A web page's buffer (ADR 0206): the page shows in its view, and its text says what oso
    /// knows of the page.
    Page,
    /// A web page's text as it shows, read-only, its links marked `[n]` and listed at its end
    /// (ADR 0206, B4c): `RET` on one opens it in a new page.
    PageText,
    /// A directory's listing, as Emacs's dired shows it (ADR 0134).
    Directory,
    /// A repository's status, as magit's status buffer shows it (ADR 0127).
    GitStatus,
    /// A repository's commits as a graph of lanes, `*graph: NAME*`, as magit's log buffer
    /// (ADR 0127, step 4).
    GitGraph,
    /// A file's lines, each with the commit that last changed it, coloured by its age, `*annotate:
    /// NAME*`, as Emacs's `vc-annotate` (ADR 0209).
    GitBlame,
    /// A pull request, `*pr: #N*`: its state, checks, review threads and conversation, as `gh`
    /// gives them (ADR 0127, step 5a).
    GitPr,
    /// A repository's open pull requests, `*pull requests: NAME*` (ADR 0127, step 5a).
    GitPrList,
    /// A pull request's title and body being written, `*pull request: BRANCH*` (ADR 0127, step
    /// 5a-2): its first line the title, the rest the body.
    GitPrMessage,
    /// A repository's open issues, `*issues: NAME*` (ADR 0127, step 5b-1).
    GitIssueList,
    /// An issue with its comments, `*issue: #N*` (ADR 0127, step 5b-1).
    GitIssue,
    /// A commit's message being written, `*commit: NAME*`, as magit's `git-commit-mode`
    /// (ADR 0127, step 1b).
    GitCommit,
    /// What git's long runs in a repository wrote, `*git log: NAME*`, as magit's process
    /// buffer.
    GitLog,
    /// What discards in a repository kept, `*git discarded: NAME*` (ADR 0127, step 1c).
    GitDiscarded,
    /// A past agent conversation read, `*conversation: NAME*` (ADR 0145, step 2).
    Conversation,
    /// A rename's edits shown before they apply, `*lsp-rename*` (ADR 0138, step 14).
    RenamePreview,
    /// What oso waits for while a session started outside it moves into a space,
    /// `*moving: NAME*`; killing it cancels the move (ADR 0151).
    SessionMove,
    /// A native agent session's conversation, `*claude: NAME*`, which oso writes from the
    /// session's stream (ADR 0165).
    NativeSession,
    /// The line of a native session's request, `*request: NAME*`, docked under its transcript:
    /// the keys that answer the call whose block ends the transcript, or a question's choices,
    /// which oso writes (ADR 0182).
    Request,
    /// The answer input of a native session's question, `*answer: NAME*`, docked in its
    /// composer's slot: the person's own answer, which oso gives at `C-c C-c` (ADR 0182).
    Answer,
    /// A native session's questions float, `*questions: NAME*` (ADR 0310): read-only, which oso
    /// writes; its keys move, pick, send, decline and hide.
    Questions,
    /// A native session's to-do list, `*todo: NAME*`, docked under its transcript as a strip, which
    /// oso writes (ADR 0165, part 3e). It has no keys of its own.
    Todo,
    /// A native session's plan being edited before it is approved, `*plan: NAME*`, shown in
    /// place of its transcript: Claude's plan, then the person's (ADR 0165, part 3d).
    Plan,
    /// enghi's task list, `*enghi*`, in its float: the GTD lists, which oso writes from what
    /// enghi answers, with keys of its own (ADR 0191, E3).
    Enghi,
    /// `*jejeje*`, what `je test` and `je info` wrote, which oso writes and a buffer float shows
    /// (ADR 0191, ADR 0193): `t` runs the test again.
    Jejeje,
    /// `*Shell Command Output*` and `*Async Shell Command*`, what a shell command `M-!` or `M-&`
    /// ran wrote, which oso writes (ADR 0261): `q` quits the window, `C-c C-c` interrupts the
    /// command that runs.
    ShellOutput,
    /// `*flutter: PACKAGE*`, what `flutter run` and the app it runs wrote, which oso writes
    /// (ADR 0343): `q` quits the window, never the app.
    FlutterLog,
    /// `*device: NAME*`, a simulator's picture, which the host draws (ADR 0357): `g` takes a new
    /// still, `s` saves one, `k` shuts the device down and `q` quits the window, never the device.
    Device,
    /// `*previews*`, the named previews of a file of code, which oso writes (ADR 0360): `n` and `p`
    /// choose another, `RET` goes to it and `q` quits the window.
    Previews,
    /// `*usage*`, Claude Code's plan usage as a CLI's `get_usage` answers it, which oso writes
    /// and a buffer float shows (ADR 0208): `g` asks again, `b` turns the breakdown on or off.
    Usage,
    /// `*btw: NAME*`, a native session's side questions and their answers, which oso writes and
    /// a buffer float shows (ADR 0239): `a` asks another, `k` cancels, `w` copies, `x` forgets.
    SideQuestion,
    /// `*Pages*`, the list of the open web pages (ADR 0206), which oso writes and a buffer
    /// float shows: a row a page, with its title and its address; `RET` goes to one.
    PageList,
    /// `*Tangle*`, what the latest `org-babel-tangle` did (ADR 0228), which oso writes: a row a
    /// target, with its outcome, its block count, its mode when set and its path; `RET` visits it.
    Tangle,
    /// A picture's file, as Emacs's image-mode shows it (ADR 0231): its window draws the picture
    /// the view helper decodes, and its text stays the file's bytes, read-only.
    Image(ImageFormat),
    /// A PDF's file, as pdf-tools' pdf-view-mode shows it (ADR 0231, step 5): its window draws
    /// the page the view helper draws, and its text stays the file's bytes, read-only.
    Pdf,
    /// A PDF's outline, as pdf-tools' `pdf-outline-buffer-mode` lists it (ADR 0231, step 5d): one
    /// entry a line, indented by its depth, with its page; its keys go to the page in the PDF's
    /// window.
    PdfOutline,
    /// The lines of a PDF that match a pattern, as pdf-tools' `pdf-occur-buffer-mode` lists
    /// them (ADR 0231, step 6c): one match a line, after its page; its keys show the match in the
    /// PDF's window.
    PdfOccur,
    /// `*Help*` and `*Lossage*`, which oso writes, as Emacs's help-mode: `q` quits the window,
    /// `SPC` and `DEL` scroll (ADR 0247).
    Help,
}

/// Which folds show when a command leaves a cursor inside one: [`Mode::reveal`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reveal {
    /// Every fold over the cursor, the outer one and those inside it.
    Folds,
    /// Org's context around the cursor (`org-fold-show-context`): at a jump the entry and the
    /// lines of the headings above it, at a search's end its siblings' lines too (ADR 0228,
    /// step 10e).
    Context,
}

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
        let any = |known: &[&str]| known.iter().any(|known| is(known));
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
        } else if is("html") || is("htm") {
            Self::Html
        } else if is("css") {
            Self::Css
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
        } else if is("c") {
            Self::C
        } else if any(&CPP_EXTENSIONS) {
            Self::Cpp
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
        } else if Self::is_dockerfile_for(name) && !is("dockerignore") {
            Self::Dockerfile
        } else {
            Self::Fundamental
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

    /// Whether `name` is a Dockerfile's with an ending of the project's own, as `Dockerfile.dev`
    /// (ADR 0349): an ending that oso knows comes first, as in `Dockerfile.md`.
    fn is_dockerfile_for(name: &str) -> bool {
        name.split_once('.')
            .is_some_and(|(start, _)| DOCKERFILE_NAMES.contains(&start))
    }

    /// The mode of a file known by its whole name, compared exactly but for a Justfile's.
    fn of_whole_name(name: &str) -> Option<Self> {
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
        } else if JUST_NAMES
            .iter()
            .any(|just| name.eq_ignore_ascii_case(just))
        {
            Some(Self::Just)
        } else {
            None
        }
    }

    /// What the modeline calls it.
    #[expect(
        clippy::too_many_lines,
        reason = "an arm for each mode, with no wildcard, so that a new mode says"
    )]
    pub fn name(self) -> &'static str {
        match self {
            Self::Fundamental => "Fundamental",
            Self::CopyList => "Emergency Copies",
            Self::CopyView => "Emergency Copy",
            Self::Sessions => "Sessions",
            Self::Rust => "Rust",
            Self::Markdown => "Markdown",
            Self::Toml => "TOML",
            Self::Go => "Go",
            Self::TypeScript => "TypeScript",
            Self::Tsx => "TSX",
            Self::JavaScript => "JavaScript",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Latex => "LaTeX",
            Self::Swift => "Swift",
            Self::Org => "Org",
            Self::Diff => "Diff",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Ruby => "Ruby",
            Self::Bash => "Bash",
            Self::Dart => "Dart",
            Self::Python => "Python",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::Makefile => "Makefile",
            Self::Dockerfile => "Dockerfile",
            Self::Just => "Just",
            Self::Sql => "SQL",
            Self::EmacsLisp => "ELisp",
            Self::Lua => "Lua",
            Self::Brief => "Brief",
            Self::Composer => "Compose",
            Self::Worktrees => "Worktrees",
            Self::SpacePulls => "Pulls",
            Self::SpaceFinish => "Finish",
            Self::SpaceDelete => "Delete Spaces",
            Self::SessionHosts => "Session Hosts",
            Self::Review => "Review",
            Self::ReviewFiles => "Review Files",
            Self::ReviewCommits => "Review Commits",
            Self::ReviewMessage => "Review Message",
            Self::Terminal => "Terminal",
            Self::TerminalCopy => "Copy",
            Self::Page => "Page",
            Self::PageText => "Page Text",
            Self::Directory => "Dired",
            Self::GitStatus => "Git",
            Self::GitGraph => "Git Graph",
            Self::GitBlame => "Annotate",
            Self::GitPr => "Git PR",
            Self::GitPrList => "Git PRs",
            Self::GitPrMessage => "Git PR Message",
            Self::GitIssueList => "Git Issues",
            Self::GitIssue => "Git Issue",
            Self::GitCommit => "Git Commit",
            Self::GitLog => "Git Log",
            Self::ShellOutput => "Shell Output",
            Self::FlutterLog => "Flutter Log",
            Self::Device => "device",
            Self::Previews => "previews",
            Self::GitDiscarded => "Git Discarded",
            Self::Conversation => "Conversation",
            Self::RenamePreview => "Rename",
            Self::SessionMove => "Session Move",
            Self::NativeSession => "Session",
            Self::Request => "Request",
            Self::Answer => "Answer",
            Self::Questions => "Questions",
            Self::Todo => "Todo",
            Self::Enghi => "enghi",
            Self::Plan => "Plan",
            Self::Jejeje => "je",
            Self::Usage => "Usage",
            Self::SideQuestion => "Side question",
            Self::PageList => "Pages",
            Self::Tangle => "Tangle",
            Self::Image(format) => image::name(format),
            // As pdf-tools' pdf-view-mode names itself.
            Self::Pdf => "PDFView",
            Self::PdfOutline => "PDF Outline",
            Self::PdfOccur => "PDF Occur",
            Self::Help => "Help",
        }
    }

    /// Which folds show when a command leaves a cursor inside one (ADR 0229, 5). Org shows
    /// its context, as Org does (ADR 0228, step 10e); every other mode shows every fold over
    /// it, as Emacs's isearch does on plain overlays.
    pub(crate) fn reveal(self) -> Reveal {
        match self {
            Self::Org => Reveal::Context,
            _ => Reveal::Folds,
        }
    }

    /// Whether this is one of the buffers that show emergency copies.
    pub fn shows_copies(self) -> bool {
        matches!(self, Self::CopyList | Self::CopyView)
    }
}
#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{ImageFormat, Mode};

    #[test]
    fn the_modes_of_language_servers_come_from_names_too() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/main.go", Mode::Go),
            ("/p/a.ts", Mode::TypeScript),
            ("/p/a.MTS", Mode::TypeScript),
            ("/p/a.cts", Mode::TypeScript),
            ("/p/view.tsx", Mode::Tsx),
            ("/p/a.js", Mode::JavaScript),
            ("/p/a.mjs", Mode::JavaScript),
            ("/p/a.cjs", Mode::JavaScript),
            ("/p/view.jsx", Mode::JavaScript),
            ("/p/paper.tex", Mode::Latex),
            ("/p/style.sty", Mode::Latex),
            ("/p/a.cls", Mode::Latex),
            ("/p/a.ltx", Mode::Latex),
            ("/p/App.swift", Mode::Swift),
            ("/p/UIKit.swiftinterface", Mode::Swift),
            ("/p/index.html", Mode::Html),
            ("/p/OLD.HTM", Mode::Html),
            ("/p/site.css", Mode::Css),
            ("/p/package.json", Mode::Json),
            ("/p/tsconfig.jsonc", Mode::Json),
            ("/p/ci.yml", Mode::Yaml),
            ("/p/compose.yaml", Mode::Yaml),
            ("/p/page.xhtml", Mode::Fundamental),
            ("/p/a.scss", Mode::Fundamental),
            ("/p/go", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::Latex.name(), "LaTeX");
        assert_eq!(Mode::Tsx.name(), "TSX");
        assert_eq!(Mode::Html.name(), "HTML");
        assert_eq!(Mode::Yaml.name(), "YAML");
    }

    #[test]
    fn c_cpp_ruby_and_shell_files_have_their_modes() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/main.c", Mode::C),
            ("/p/MAIN.C", Mode::C),
            ("/p/a.cpp", Mode::Cpp),
            ("/p/a.cc", Mode::Cpp),
            ("/p/a.cxx", Mode::Cpp),
            ("/p/a.c++", Mode::Cpp),
            ("/p/a.hpp", Mode::Cpp),
            ("/p/a.hh", Mode::Cpp),
            ("/p/a.hxx", Mode::Cpp),
            ("/p/a.h++", Mode::Cpp),
            ("/p/stdio.h", Mode::Cpp),
            ("/p/a.inl", Mode::Cpp),
            ("/p/a.ipp", Mode::Cpp),
            ("/p/a.tpp", Mode::Cpp),
            ("/p/a.cppm", Mode::Cpp),
            ("/p/a.ixx", Mode::Cpp),
            ("/p/app.rb", Mode::Ruby),
            ("/p/tasks.rake", Mode::Ruby),
            ("/p/oso.gemspec", Mode::Ruby),
            ("/p/config.ru", Mode::Ruby),
            ("/p/A.podspec", Mode::Ruby),
            ("/p/show.json.jbuilder", Mode::Ruby),
            ("/p/feed.builder", Mode::Ruby),
            ("/p/Gemfile", Mode::Ruby),
            ("/p/Rakefile", Mode::Ruby),
            ("/p/Podfile", Mode::Ruby),
            ("/p/Brewfile", Mode::Ruby),
            ("/home/me/.irbrc", Mode::Ruby),
            ("/p/run.sh", Mode::Bash),
            ("/p/run.bash", Mode::Bash),
            ("/p/Open.command", Mode::Bash),
            ("/p/prompt.zsh", Mode::Bash),
            ("/home/me/.bashrc", Mode::Bash),
            ("/home/me/.bash_profile", Mode::Bash),
            ("/home/me/.profile", Mode::Bash),
            ("/p/.envrc", Mode::Bash),
            ("/home/me/.zshrc", Mode::Bash),
            ("/home/me/.zprofile", Mode::Bash),
            // Other languages, and names compared exactly.
            ("/p/Gemfile.lock", Mode::Fundamental),
            ("/p/view.html.erb", Mode::Fundamental),
            ("/p/sig.rbs", Mode::Fundamental),
            ("/p/gemfile", Mode::Fundamental),
            ("/p/test.bats", Mode::Fundamental),
            ("/p/config.fish", Mode::Fundamental),
            ("/p/bashrc", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::C.name(), "C");
        assert_eq!(Mode::Cpp.name(), "C++");
        assert_eq!(Mode::Ruby.name(), "Ruby");
        assert_eq!(Mode::Bash.name(), "Bash");
    }

    #[test]
    fn dart_files_have_their_mode() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/lib/main.dart", Mode::Dart),
            ("/p/MAIN.DART", Mode::Dart),
            ("/p/a.g.dart", Mode::Dart),
            ("/p/pubspec.yaml", Mode::Yaml),
            ("/p/a.dart.js", Mode::JavaScript),
            ("/p/dart", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::Dart.name(), "Dart");
        assert_eq!(
            Mode::Dart.default_indent(),
            crate::indent::Settings::new(2, crate::indent::Style::Spaces, 8).unwrap()
        );
        assert!(Mode::Dart.indent_rules().is_some());
    }

    #[test]
    fn python_files_have_their_mode() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/main.py", Mode::Python),
            ("/p/MAIN.PY", Mode::Python),
            ("/p/a.pyi", Mode::Python),
            ("/p/a.pyw", Mode::Python),
            ("/p/a.pyc", Mode::Fundamental),
            ("/p/a.pyx", Mode::Fundamental),
            ("/p/pyproject.toml", Mode::Toml),
            ("/p/py", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::Python.name(), "Python");
        assert_eq!(
            Mode::Python.default_indent(),
            crate::indent::Settings::new(4, crate::indent::Style::Spaces, 8).unwrap()
        );
        assert!(Mode::Python.indent_rules().is_some());
    }

    #[test]
    fn java_files_have_their_mode() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/src/Main.java", Mode::Java),
            ("/p/MAIN.JAVA", Mode::Java),
            ("/p/module-info.java", Mode::Java),
            ("/p/Main.class", Mode::Fundamental),
            ("/p/a.jar", Mode::Fundamental),
            ("/p/Main.java.orig", Mode::Fundamental),
            ("/p/java", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::Java.name(), "Java");
        assert!(Mode::Java.indent_rules().is_some());
        assert_eq!(
            Mode::Java.default_indent(),
            crate::indent::Settings::new(4, crate::indent::Style::Spaces, 8).unwrap()
        );
    }

    #[test]
    fn kotlin_files_and_scripts_have_their_mode() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/src/Main.kt", Mode::Kotlin),
            ("/p/MAIN.KT", Mode::Kotlin),
            ("/p/build.gradle.kts", Mode::Kotlin),
            ("/p/a.main.kts", Mode::Kotlin),
            ("/p/build.gradle", Mode::Fundamental),
            ("/p/a.ktx", Mode::Fundamental),
            ("/p/Main.kt.orig", Mode::Fundamental),
            ("/p/kt", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::Kotlin.name(), "Kotlin");
        assert!(Mode::Kotlin.indent_rules().is_some());
        assert_eq!(
            Mode::Kotlin.default_indent(),
            crate::indent::Settings::new(4, crate::indent::Style::Spaces, 8).unwrap()
        );
    }

    #[test]
    fn makefiles_dockerfiles_and_justfiles_have_their_modes() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/p/Makefile", Mode::Makefile),
            ("/p/makefile", Mode::Makefile),
            ("/p/GNUmakefile", Mode::Makefile),
            ("/p/Makefile.am", Mode::Makefile),
            ("/p/Makefile.in", Mode::Makefile),
            ("/p/Makefile.inc", Mode::Makefile),
            ("/p/rules.mk", Mode::Makefile),
            ("/p/WIN.MAK", Mode::Makefile),
            ("/p/MAKEFILE", Mode::Fundamental),
            ("/p/Makefile.old", Mode::Fundamental),
            ("/p/Dockerfile", Mode::Dockerfile),
            ("/p/Containerfile", Mode::Dockerfile),
            ("/p/app.dockerfile", Mode::Dockerfile),
            ("/p/app.Containerfile", Mode::Dockerfile),
            ("/p/Dockerfile.dev", Mode::Dockerfile),
            ("/p/Dockerfile.dev.arm64", Mode::Dockerfile),
            ("/p/Containerfile.ci", Mode::Dockerfile),
            // An ending oso knows, and the list of what a build leaves out.
            ("/p/Dockerfile.md", Mode::Markdown),
            ("/p/Dockerfile.dev.sh", Mode::Bash),
            ("/p/Dockerfile.dockerignore", Mode::Fundamental),
            ("/p/Dockerfiles", Mode::Fundamental),
            ("/p/dockerfile", Mode::Fundamental),
            ("/p/justfile", Mode::Just),
            ("/p/Justfile", Mode::Just),
            ("/p/JUSTFILE", Mode::Just),
            ("/p/.justfile", Mode::Just),
            ("/p/.Justfile", Mode::Just),
            ("/p/ci.just", Mode::Just),
            ("/p/adjustfile", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        for (mode, name) in [
            (Mode::Makefile, "Makefile"),
            (Mode::Dockerfile, "Dockerfile"),
            (Mode::Just, "Just"),
        ] {
            assert_eq!(mode.name(), name);
            assert_eq!(mode.default_indent(), crate::indent::Settings::default());
            assert!(mode.indent_rules().is_some());
        }
    }

    #[test]
    fn emacs_lisp_and_lua_files_have_their_modes() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        for (path, expected) in [
            ("/home/me/.emacs.d/init.el", Mode::EmacsLisp),
            ("/p/early-init.el", Mode::EmacsLisp),
            ("/p/OLD.EL", Mode::EmacsLisp),
            ("/p/init.lua", Mode::Lua),
            ("/p/A.LUA", Mode::Lua),
            // Compressed Lisp is not read as Lisp, nor are byte-compiled files.
            ("/p/subr.el.gz", Mode::Fundamental),
            ("/p/subr.elc", Mode::Fundamental),
            ("/p/bookmarks.eld", Mode::Fundamental),
            ("/p/el", Mode::Fundamental),
            ("/p/lua", Mode::Fundamental),
        ] {
            assert_eq!(mode(path), expected, "{path}");
        }
        assert_eq!(Mode::EmacsLisp.name(), "ELisp");
        assert_eq!(Mode::Lua.name(), "Lua");
        for mode in [Mode::EmacsLisp, Mode::Lua] {
            assert_eq!(
                mode.default_indent(),
                crate::indent::Settings::new(2, crate::indent::Style::Spaces, 8).unwrap()
            );
            assert!(mode.indent_rules().is_some(), "{mode:?}");
        }
    }

    #[test]
    fn ruby_shell_c_and_cpp_indent_by_two_spaces() {
        use crate::indent::{Settings, Style};
        assert_eq!(
            Mode::Ruby.default_indent(),
            Settings::new(2, Style::Spaces, 8).unwrap()
        );
        assert_eq!(
            Mode::Bash.default_indent(),
            Settings::new(2, Style::Spaces, 8).unwrap()
        );
        assert_eq!(
            Mode::C.default_indent(),
            Settings::new(2, Style::Spaces, 8).unwrap()
        );
        assert_eq!(
            Mode::Cpp.default_indent(),
            Settings::new(2, Style::Spaces, 8).unwrap()
        );
        for mode in [Mode::C, Mode::Cpp, Mode::Ruby, Mode::Bash] {
            assert!(mode.indent_rules().is_some(), "{mode:?}");
        }
    }

    #[test]
    fn a_files_name_decides_its_mode() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        assert_eq!(mode("/src/main.rs"), Mode::Rust);
        assert_eq!(mode("README.md"), Mode::Markdown);
        assert_eq!(mode("notes/Today.MARKDOWN"), Mode::Markdown);
        assert_eq!(mode("Cargo.toml"), Mode::Toml);
        assert_eq!(mode("work/Cargo.lock"), Mode::Toml);
        assert_eq!(mode("LIB.RS"), Mode::Rust);
        assert_eq!(mode("/home/me/notes/init.org"), Mode::Org);
        assert_eq!(mode("TODO.ORG"), Mode::Org);
        assert_eq!(mode("init.org_archive"), Mode::Fundamental);
        assert_eq!(Mode::Org.name(), "Org");
        assert!(Mode::Org.indent_rules().is_some());
    }

    #[test]
    fn each_mode_but_the_listings_has_indentation_rules() {
        let modes = [
            Mode::Rust,
            Mode::Toml,
            Mode::Markdown,
            Mode::Fundamental,
            Mode::Brief,
            Mode::Plan,
        ];
        assert!(modes.iter().all(|mode| mode.indent_rules().is_some()));
        assert!(Mode::CopyList.indent_rules().is_none());
        assert!(Mode::CopyView.indent_rules().is_none());
        assert!(Mode::Worktrees.indent_rules().is_none());
        assert!(Mode::Terminal.indent_rules().is_none());
        assert!(Mode::Directory.indent_rules().is_none());
        assert!(Mode::Sessions.indent_rules().is_none());
        assert!(Mode::Enghi.indent_rules().is_none());
    }

    #[test]
    fn a_name_with_no_known_extension_is_fundamental() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        assert_eq!(mode("notes.txt"), Mode::Fundamental);
        assert_eq!(mode(".rs"), Mode::Fundamental);
        assert_eq!(mode("rs"), Mode::Fundamental);
        assert_eq!(mode("cargo.lock"), Mode::Fundamental);
        assert_eq!(mode("main.rs.orig"), Mode::Fundamental);
        assert_eq!(mode("/"), Mode::Fundamental);
        assert_eq!(mode(""), Mode::Fundamental);
    }

    #[test]
    fn a_picture_s_name_gives_image_mode_named_as_emacs_names_it() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        assert_eq!(mode("a.png"), Mode::Image(ImageFormat::Png));
        assert_eq!(mode("A.JPG"), Mode::Image(ImageFormat::Jpeg));
        assert_eq!(mode("a.jpeg"), Mode::Image(ImageFormat::Jpeg));
        assert_eq!(mode("icon.svg"), Mode::Image(ImageFormat::Svg));
        assert_eq!(mode("a.png").name(), "Image[png]");
        assert_eq!(mode("a.jpg").name(), "Image[jpeg]");
        let system = cfg!(target_os = "macos");
        assert_eq!(
            mode("photo.HEIC") == Mode::Image(ImageFormat::Heic),
            system,
            "only where the system decodes it"
        );
        assert_eq!(mode("scan.tif") == Mode::Image(ImageFormat::Tiff), system);
        assert_eq!(mode("a.png.orig"), Mode::Fundamental);
    }

    #[test]
    fn a_pdf_s_name_gives_pdf_view_mode_on_every_system() {
        let mode = |path: &str| Mode::for_path(Path::new(path));
        assert_eq!(mode("paper.pdf"), Mode::Pdf);
        assert_eq!(mode("SCAN.PDF"), Mode::Pdf);
        assert_eq!(mode("paper.pdf.orig"), Mode::Fundamental);
        assert_eq!(Mode::Pdf.name(), "PDFView");
    }

    #[test]
    fn four_formats_are_known_by_their_leading_bytes() {
        let of = ImageFormat::of_leading_bytes;
        assert_eq!(of(b"\x89PNG\r\n\x1a\n\0\0"), Some(ImageFormat::Png));
        assert_eq!(of(&[0xff, 0xd8, 0xff, 0xe0]), Some(ImageFormat::Jpeg));
        assert_eq!(of(b"GIF89a"), Some(ImageFormat::Gif));
        assert_eq!(of(b"RIFF\x10\0\0\0WEBPVP8 "), Some(ImageFormat::Webp));
        assert_eq!(of(b"RIFF\x10\0\0\0WAVE"), None);
        assert_eq!(of(b"BM"), None, "not by its bytes: BMP's are two letters");
        assert_eq!(of(b"<svg"), None);
        assert_eq!(of(b"\x89PN"), None);
    }
}
