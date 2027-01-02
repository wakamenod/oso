//! The modes the configuration names, by the names its tables give them: `[modes.<name>]`'s
//! indentation (ADR 0115) and `[lsp.servers.<name>] modes` (ADR 0138). One list, so that a new
//! mode is added in one place.
//!
//! Must not depend on: `app` or `dispatch`; nothing here reads a file.

use oso_core::buffer::Mode;

/// The modes the configuration names, by name, Fundamental last.
pub const MODES: [(&str, Mode); 47] = [
    ("rust", Mode::Rust),
    ("markdown", Mode::Markdown),
    ("toml", Mode::Toml),
    ("go", Mode::Go),
    ("typescript", Mode::TypeScript),
    ("tsx", Mode::Tsx),
    ("javascript", Mode::JavaScript),
    ("html", Mode::Html),
    ("xml", Mode::Xml),
    ("vue", Mode::Vue),
    ("php", Mode::Php),
    ("blade", Mode::Blade),
    ("css", Mode::Css),
    ("json", Mode::Json),
    ("yaml", Mode::Yaml),
    // `c++` is no bare TOML key (ADR 0192).
    ("c", Mode::C),
    ("cpp", Mode::Cpp),
    ("ruby", Mode::Ruby),
    ("bash", Mode::Bash),
    ("dart", Mode::Dart),
    ("python", Mode::Python),
    ("java", Mode::Java),
    ("csharp", Mode::CSharp),
    ("kotlin", Mode::Kotlin),
    ("groovy", Mode::Groovy),
    ("objc", Mode::ObjectiveC),
    ("haskell", Mode::Haskell),
    ("literate-haskell", Mode::LiterateHaskell),
    ("ocaml", Mode::Ocaml),
    ("cabal", Mode::Cabal),
    ("dune", Mode::Dune),
    ("opam", Mode::Opam),
    ("dotenv", Mode::Dotenv),
    ("scss", Mode::Scss),
    ("terraform", Mode::Terraform),
    ("graphql", Mode::Graphql),
    ("perl", Mode::Perl),
    ("ocamllex", Mode::Ocamllex),
    ("menhir", Mode::Menhir),
    ("makefile", Mode::Makefile),
    ("dockerfile", Mode::Dockerfile),
    ("just", Mode::Just),
    ("sql", Mode::Sql),
    ("csv", Mode::Csv),
    ("latex", Mode::Latex),
    ("swift", Mode::Swift),
    ("fundamental", Mode::Fundamental),
];

/// How many there are, the length of each list kept in [`MODES`]' order.
pub const MODE_COUNT: usize = MODES.len();

/// The names a server can follow, for a message: every mode's but Fundamental's.
pub fn server_mode_names() -> String {
    let names: Vec<&str> = MODES
        .iter()
        .filter(|(_, mode)| *mode != Mode::Fundamental)
        .map(|(name, _)| *name)
        .collect();
    match names.split_last() {
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}
