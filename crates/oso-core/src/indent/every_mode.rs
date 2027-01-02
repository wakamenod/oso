//! Every mode's rules and its answer past the budget, for the tests that run them all (ADR
//! 0115, ADR 0164, ADR 0215, ADR 0343, ADR 0346, ADR 0347, ADR 0348, ADR 0349, ADR 0356, ADR 0359,
//! ADR 0362, ADR 0363, ADR 0364, ADR 0372, ADR 0375, ADR 0378,
//! ADR 0386, ADR 0387, ADR 0388, ADR 0389, ADR 0390, ADR 0391).
//!
//! Must not depend on: `buffer` or `editor`; the tests run on ropes alone.

use super::nesting::{Css, Go, Html, JavaScript, Json, Nesting, TypeScript, Vue};
use super::pass::fallback;
use super::tests::Rules;
use super::{
    Answer, Budget, Line, Settings, bash, blade, c, cpp, csharp, css, dart, dockerfile, dune,
    fundamental, go, graphql, groovy, haskell, html, java, javascript, json, just, kotlin, latex,
    markdown, objc, ocaml, opam, perl, php, python, ruby, rust, scss, sql, swift, terraform, toml,
    typescript, vue, xml, yaml,
};
use crate::rope::Rope;

/// Every mode's rules, once each, YAML's last.
pub(super) const ALL_RULES: [Rules; 39] = [
    rust,
    ruby,
    c,
    cpp,
    bash,
    dart,
    swift,
    java,
    csharp,
    kotlin,
    groovy,
    objc,
    php,
    python,
    haskell,
    ocaml,
    dune,
    opam,
    sql,
    dockerfile,
    just,
    toml,
    markdown,
    fundamental,
    css,
    scss,
    terraform,
    graphql,
    latex,
    perl,
    json,
    html,
    vue,
    blade,
    xml,
    javascript,
    typescript,
    go,
    yaml,
];

/// The answer past the budget of the rules of [`ALL_RULES`], in the same order. YAML's
/// is Fundamental's: a new line copies the nearest non-blank line's indentation.
pub(super) type Fallback = fn(&Rope, Settings, Line, &mut Budget) -> Answer;
pub(super) const FALLBACKS: [Fallback; 39] = [
    fallback::<super::rust::Rust>,
    fallback::<super::ruby::Ruby>,
    fallback::<super::c::C<false>>,
    fallback::<super::c::C<true>>,
    fallback::<super::bash::Bash>,
    fallback::<super::dart::Dart>,
    fallback::<super::swift::Swift>,
    fallback::<super::java::Java>,
    fallback::<super::csharp::CSharp>,
    fallback::<super::kotlin::Kotlin>,
    fallback::<super::groovy::Groovy>,
    fallback::<super::c::C<true, true>>,
    fallback::<super::php::Php>,
    fallback::<super::python::Python>,
    fallback::<super::haskell::Haskell>,
    fallback::<super::ocaml::Ocaml>,
    fallback::<super::dune::Dune>,
    fallback::<super::opam::Opam>,
    fallback::<super::sql::Sql>,
    fallback::<super::dockerfile::Dockerfile>,
    fallback::<super::just::Just>,
    fallback::<super::toml::Toml>,
    fallback::<super::markdown::Markdown>,
    fallback::<super::fundamental::Fundamental>,
    fallback::<Nesting<Css>>,
    fallback::<super::braces::Rules<super::braces::Scss>>,
    fallback::<super::braces::Rules<super::braces::Hcl>>,
    fallback::<super::braces::Rules<super::braces::Graphql>>,
    fallback::<super::latex::Latex>,
    fallback::<super::perl::Perl>,
    fallback::<Nesting<Json>>,
    fallback::<Nesting<Html>>,
    fallback::<Nesting<Vue>>,
    fallback::<super::blade::Blade>,
    fallback::<super::xml::Xml>,
    fallback::<Nesting<JavaScript>>,
    fallback::<Nesting<TypeScript>>,
    fallback::<Nesting<Go>>,
    fallback::<super::fundamental::Fundamental>,
];
