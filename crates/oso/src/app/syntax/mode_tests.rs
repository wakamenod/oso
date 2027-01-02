//! Every mode, for the test that `oso-core` and `oso-syntax` agree on which are highlighted.
//!
//! Must not depend on: the worker or a window; it asks both crates of a buffer.

use oso_core::buffer::Mode;
use oso_syntax::Language;

use super::tests::visited;

/// Names every mode with text once, in a list and in a match with no wildcard, so that a mode it
/// lacks does not compile. `Mode::Image` has no text to highlight.
macro_rules! every_mode {
    ($($mode:ident),* $(,)?) => {
        const MODES: &[Mode] = &[$(Mode::$mode),*];

        const _: fn(Mode) = |mode| match mode {
            Mode::Image(_) $(| Mode::$mode)* => {}
        };
    };
}

every_mode!(
    Rust,
    Markdown,
    Toml,
    Go,
    TypeScript,
    Tsx,
    JavaScript,
    Html,
    Css,
    Json,
    Yaml,
    C,
    Cpp,
    Ruby,
    Bash,
    EmacsLisp,
    Lua,
    Dart,
    Swift,
    Python,
    Dockerfile,
    Makefile,
    Just,
    Java,
    CSharp,
    Kotlin,
    Groovy,
    GitCommit,
    Plan,
    Org,
    Diff,
    Sql,
    Csv,
    Xml,
    Fundamental,
    Latex,
    Vue,
    Php,
    Blade,
    ObjectiveC,
    Haskell,
    LiterateHaskell,
    Ocaml,
    Cabal,
    Dune,
    Opam,
    Dotenv,
    Scss,
    Terraform,
    Graphql,
    Perl,
    Ocamllex,
    Menhir,
    CopyList,
    CopyView,
    Brief,
    Composer,
    Worktrees,
    SpacePulls,
    SpaceFinish,
    SpaceDelete,
    SessionHosts,
    Report,
    PdfOutline,
    PdfOccur,
    SearchResults,
    Help,
    Review,
    ReviewFiles,
    ReviewCommits,
    Terminal,
    TerminalCopy,
    Page,
    PageText,
    Directory,
    GitStatus,
    GitGraph,
    GitBlame,
    GitPr,
    GitPrList,
    GitPrMessage,
    GitIssueList,
    GitIssue,
    ReviewMessage,
    GitLog,
    ShellOutput,
    FlutterLog,
    DebugOutput,
    Debug,
    Device,
    Previews,
    Jejeje,
    Usage,
    SideQuestion,
    PageList,
    Tangle,
    Pdf,
    Conversation,
    RenamePreview,
    SessionMove,
    NativeSession,
    Request,
    Questions,
    Answer,
    Todo,
    Enghi,
    GitDiscarded,
    Sessions,
    Run,
    Tests,
);

/// `oso-core` says which modes can be highlighted and `oso-syntax` which have a grammar; the
/// worker needs both (`allowed`), so a mode in one list and not the other would stay plain
/// without a word (ADR 0147).
#[test]
fn a_mode_has_a_grammar_exactly_when_its_buffer_can_be_highlighted() {
    for &mode in MODES {
        let has_a_grammar = Language::of(mode).is_some();
        let mut buffer = visited("/p/a.txt", "x\n");
        // A mode that only oso's own buffers and terminals take has none.
        if !buffer.set_mode(mode) {
            assert!(!has_a_grammar, "{mode:?}");
            continue;
        }
        // The host highlights a commit's message itself, with no parser (ADR 0127).
        let by_the_host = mode == Mode::GitCommit;
        assert_eq!(
            has_a_grammar || by_the_host,
            buffer.can_highlight(),
            "{mode:?}"
        );
    }
}
