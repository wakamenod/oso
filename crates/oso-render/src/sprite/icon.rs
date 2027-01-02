//! The icons that say what a thing is (ADR 0355): a file's language, a directory, a web page, a
//! terminal, a session, a list, a part of a Git status, what a session's tool does. Each has an SVG
//! and a character that stands for it in a row.
//!
//! Must not depend on: how a mark is drawn or placed; it knows files' bytes and characters.
//!
//! - oso's own shapes are in `oso/`. The languages' are Devicon's and the TOML one Nerd Fonts', as
//!   released (`devicon/`, `nerd-fonts/`, `third-party.md`).
//! - An icon's character is of Unicode's private use, so it reads as nothing: a view places it only
//!   where the image is drawn, and never where marks are text.

/// What an icon says a thing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// A directory.
    Folder,
    /// A web page.
    WebPage,
    /// A terminal.
    Terminal,
    /// A session.
    Session,
    /// A list or a log of oso's.
    List,
    /// A file of no kind told apart here.
    Document,
    /// A file that says how something is built or run.
    Settings,
    /// A shell script.
    Bash,
    /// C.
    C,
    /// C++.
    Cpp,
    /// CSS.
    Css,
    /// Dart.
    Dart,
    /// A Dockerfile.
    Docker,
    /// Emacs Lisp.
    Emacs,
    /// Go.
    Go,
    /// HTML.
    Html,
    /// JavaScript.
    JavaScript,
    /// JSON.
    Json,
    /// Lua.
    Lua,
    /// Markdown.
    Markdown,
    /// Python.
    Python,
    /// TypeScript or JavaScript with elements in it.
    React,
    /// Ruby.
    Ruby,
    /// Rust.
    Rust,
    /// Svelte.
    Svelte,
    /// Swift.
    Swift,
    /// TOML.
    Toml,
    /// TypeScript.
    TypeScript,
    /// YAML.
    Yaml,
    /// The branch checked out.
    Branch,
    /// Paths a merge left in conflict.
    Unmerged,
    /// Files Git does not track.
    Untracked,
    /// Changes not staged.
    Unstaged,
    /// Changes staged.
    Staged,
    /// Stashes.
    Stash,
    /// Commits not pushed.
    Unpushed,
    /// Commits not pulled.
    Unpulled,
    /// Commits.
    Commits,
    /// Java.
    Java,
    /// A tool that writes files.
    Write,
    /// A tool that searches.
    Search,
    /// A tool that runs an agent.
    Agent,
    /// A tool that keeps a list of tasks.
    Tasks,
    /// Any other tool.
    Tool,
    /// Kotlin.
    Kotlin,
    /// XML.
    Xml,
    /// Vue.
    Vue,
    /// PHP.
    Php,
    /// Groovy.
    Groovy,
    /// Objective-C.
    ObjectiveC,
    /// Haskell.
    Haskell,
    /// OCaml.
    Ocaml,
    /// A `.env` file: a key.
    Dotenv,
    /// Rows and columns, as of a CSV file.
    Table,
    /// Terraform.
    Terraform,
    /// GraphQL.
    Graphql,
    /// A sigma: LaTeX.
    Latex,
    /// Perl.
    Perl,
    /// C#.
    CSharp,
}

/// Each icon with its character and its SVG, in the order of [`Icon`].
pub(super) const ICONS: [(Icon, &str, &[u8]); 59] = [
    (Icon::Folder, "\u{E000}", include_bytes!("oso/folder.svg")),
    (Icon::WebPage, "\u{E001}", include_bytes!("oso/web.svg")),
    (
        Icon::Terminal,
        "\u{E002}",
        include_bytes!("oso/terminal.svg"),
    ),
    (Icon::Session, "\u{E003}", include_bytes!("oso/session.svg")),
    (Icon::List, "\u{E004}", include_bytes!("oso/list.svg")),
    (
        Icon::Document,
        "\u{E005}",
        include_bytes!("oso/document.svg"),
    ),
    (
        Icon::Settings,
        "\u{E006}",
        include_bytes!("oso/settings.svg"),
    ),
    (
        Icon::Bash,
        "\u{E007}",
        include_bytes!("devicon/bash-plain.svg"),
    ),
    (
        Icon::C,
        "\u{E008}",
        include_bytes!("devicon/c-original.svg"),
    ),
    (
        Icon::Cpp,
        "\u{E009}",
        include_bytes!("devicon/cplusplus-plain.svg"),
    ),
    (
        Icon::Css,
        "\u{E00A}",
        include_bytes!("devicon/css3-plain.svg"),
    ),
    (
        Icon::Dart,
        "\u{E00B}",
        include_bytes!("devicon/dart-plain.svg"),
    ),
    (
        Icon::Docker,
        "\u{E00C}",
        include_bytes!("devicon/docker-plain.svg"),
    ),
    (
        Icon::Emacs,
        "\u{E00D}",
        include_bytes!("devicon/emacs-original.svg"),
    ),
    (Icon::Go, "\u{E00E}", include_bytes!("devicon/go-plain.svg")),
    (
        Icon::Html,
        "\u{E00F}",
        include_bytes!("devicon/html5-plain.svg"),
    ),
    (
        Icon::JavaScript,
        "\u{E010}",
        include_bytes!("devicon/javascript-plain.svg"),
    ),
    (
        Icon::Json,
        "\u{E011}",
        include_bytes!("devicon/json-plain.svg"),
    ),
    (
        Icon::Lua,
        "\u{E012}",
        include_bytes!("devicon/lua-plain.svg"),
    ),
    (
        Icon::Markdown,
        "\u{E013}",
        include_bytes!("devicon/markdown-original.svg"),
    ),
    (
        Icon::Python,
        "\u{E014}",
        include_bytes!("devicon/python-plain.svg"),
    ),
    (
        Icon::React,
        "\u{E015}",
        include_bytes!("devicon/react-original.svg"),
    ),
    (
        Icon::Ruby,
        "\u{E016}",
        include_bytes!("devicon/ruby-plain.svg"),
    ),
    (
        Icon::Rust,
        "\u{E017}",
        include_bytes!("devicon/rust-original.svg"),
    ),
    (
        Icon::Svelte,
        "\u{E018}",
        include_bytes!("devicon/svelte-plain.svg"),
    ),
    (
        Icon::Swift,
        "\u{E019}",
        include_bytes!("devicon/swift-plain.svg"),
    ),
    (
        Icon::Toml,
        "\u{E01A}",
        include_bytes!("nerd-fonts/toml_nf.svg"),
    ),
    (
        Icon::TypeScript,
        "\u{E01B}",
        include_bytes!("devicon/typescript-plain.svg"),
    ),
    (
        Icon::Yaml,
        "\u{E01C}",
        include_bytes!("devicon/yaml-plain.svg"),
    ),
    (Icon::Branch, "\u{E01D}", include_bytes!("oso/branch.svg")),
    (
        Icon::Unmerged,
        "\u{E01E}",
        include_bytes!("oso/unmerged.svg"),
    ),
    (
        Icon::Untracked,
        "\u{E01F}",
        include_bytes!("oso/untracked.svg"),
    ),
    (
        Icon::Unstaged,
        "\u{E020}",
        include_bytes!("oso/unstaged.svg"),
    ),
    (Icon::Staged, "\u{E021}", include_bytes!("oso/staged.svg")),
    (Icon::Stash, "\u{E022}", include_bytes!("oso/stash.svg")),
    (
        Icon::Unpushed,
        "\u{E023}",
        include_bytes!("oso/unpushed.svg"),
    ),
    (
        Icon::Unpulled,
        "\u{E024}",
        include_bytes!("oso/unpulled.svg"),
    ),
    (Icon::Commits, "\u{E025}", include_bytes!("oso/commits.svg")),
    (
        Icon::Java,
        "\u{E026}",
        include_bytes!("devicon/java-plain.svg"),
    ),
    (Icon::Write, "\u{E027}", include_bytes!("oso/write.svg")),
    (Icon::Search, "\u{E028}", include_bytes!("oso/search.svg")),
    (Icon::Agent, "\u{E029}", include_bytes!("oso/agent.svg")),
    (Icon::Tasks, "\u{E02A}", include_bytes!("oso/tasks.svg")),
    (Icon::Tool, "\u{E02B}", include_bytes!("oso/tool.svg")),
    (
        Icon::Kotlin,
        "\u{E02C}",
        include_bytes!("devicon/kotlin-plain.svg"),
    ),
    (Icon::Xml, "\u{E02D}", include_bytes!("oso/xml.svg")),
    (
        Icon::Vue,
        "\u{E02E}",
        include_bytes!("devicon/vuejs-original.svg"),
    ),
    (
        Icon::Php,
        "\u{E02F}",
        include_bytes!("devicon/php-plain.svg"),
    ),
    (Icon::Groovy, "\u{E030}", include_bytes!("oso/groovy.svg")),
    (
        Icon::ObjectiveC,
        "\u{E031}",
        include_bytes!("oso/objective-c.svg"),
    ),
    (
        Icon::Haskell,
        "\u{E032}",
        include_bytes!("devicon/haskell-plain.svg"),
    ),
    (
        Icon::Ocaml,
        "\u{E033}",
        include_bytes!("devicon/ocaml-plain.svg"),
    ),
    (Icon::Dotenv, "\u{E034}", include_bytes!("oso/dotenv.svg")),
    (Icon::Table, "\u{E035}", include_bytes!("oso/table.svg")),
    (
        Icon::Terraform,
        "\u{E036}",
        include_bytes!("devicon/terraform-plain.svg"),
    ),
    (Icon::Graphql, "\u{E037}", include_bytes!("oso/graphql.svg")),
    (Icon::Latex, "\u{E038}", include_bytes!("oso/latex.svg")),
    (
        Icon::Perl,
        "\u{E039}",
        include_bytes!("devicon/perl-plain.svg"),
    ),
    (
        Icon::CSharp,
        "\u{E03A}",
        include_bytes!("devicon/csharp-plain.svg"),
    ),
];

impl Icon {
    /// The character that stands for it in a row, one cell wide.
    pub fn text(self) -> &'static str {
        ICONS[self as usize].1
    }

    /// The icon `c` stands for, if it is one's.
    pub(super) fn of(c: char) -> Option<Self> {
        let at = u32::from(c).checked_sub(0xE000)?;
        ICONS.get(usize::try_from(at).ok()?).map(|icon| icon.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_icon_is_at_its_own_place_and_found_by_its_character() {
        for (at, (icon, text, _)) in ICONS.iter().enumerate() {
            assert_eq!(*icon as usize, at, "{icon:?}");
            assert_eq!(icon.text(), *text);
            let mut characters = text.chars();
            assert_eq!(characters.next().and_then(Icon::of), Some(*icon));
            assert_eq!(characters.next(), None);
        }
        assert_eq!(Icon::of('a'), None);
        let past = char::from_u32(0xE000 + ICONS.len() as u32).unwrap();
        assert_eq!(Icon::of(past), None);
    }
}
