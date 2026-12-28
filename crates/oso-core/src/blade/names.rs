//! What a directive's name says of what follows it (ADR 0372): whether it holds text up to an end, ends
//! what another holds, or stands between the two, as an `@else`.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads names.
//!
//! - Names compare ignoring case, as PHP's method names do: Laravel writes `@pushOnce` and `@endPushOnce`.
//! - A project's own directive holds text only if its end is written somewhere, which the caller looks for.

/// Laravel's directives that hold text up to their end.
const HOLDING: [&str; 33] = [
    "auth",
    "can",
    "canany",
    "cannot",
    "component",
    "componentfirst",
    "context",
    "empty",
    "env",
    "error",
    "for",
    "foreach",
    "forelse",
    "fragment",
    "guest",
    "hassection",
    "hasstack",
    "if",
    "isset",
    "once",
    "php",
    "prepend",
    "prependonce",
    "production",
    "push",
    "pushif",
    "pushonce",
    "sectionmissing",
    "session",
    "switch",
    "unless",
    "verbatim",
    "while",
];

/// Those of them that hold nothing when what they hold is their second argument.
const HOLDING_ALONE: [&str; 4] = ["section", "slot", "push", "prepend"];

/// The words that end an `@section`, beside `@endsection`.
const SECTION_ENDS: [&str; 4] = ["show", "stop", "append", "overwrite"];

/// What a directive does to the text after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// Holds what follows, up to its end.
    Opens,
    /// Stands between a directive and its end: `@else`, `@case`, a `@forelse`'s `@empty`.
    Middle,
    Ends,
    /// Stands alone, as far as its name says.
    Plain,
}

impl Role {
    /// The role of the directive `name`, `called` if it has a `( … )`, and with `several` arguments in it.
    pub(crate) fn of(name: &[u8], called: bool, several: bool) -> Self {
        let is = |word: &str| name.eq_ignore_ascii_case(word.as_bytes());
        if own_end(name).is_some() || SECTION_ENDS.into_iter().any(is) {
            return Self::Ends;
        }
        let otherwise = name
            .get(..4)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"else"));
        if otherwise || is("case") || is("default") || is("empty") && !called {
            return Self::Middle;
        }
        let alone = HOLDING_ALONE.into_iter().any(is);
        let holds = alone && !several || !alone && HOLDING.into_iter().any(is);
        if holds && !(called && is("php")) {
            Self::Opens
        } else {
            Self::Plain
        }
    }
}

/// What `name` ends by its own name: the `if` of an `endif`.
pub(crate) fn own_end(name: &[u8]) -> Option<&[u8]> {
    let (end, own) = name.split_at_checked(3)?;
    (end.eq_ignore_ascii_case(b"end") && !own.is_empty()).then_some(own)
}

/// The other directives that `name`, in lowercase, ends.
pub(super) fn others_ended(name: &str) -> &'static [&'static str] {
    match name {
        "endif" => &["hassection", "sectionmissing", "hasstack"],
        name if SECTION_ENDS.contains(&name) => &["section"],
        _ => &[],
    }
}

/// Whether the directive `name` ends `opener`, of whose name at most `kept` bytes are there.
pub(crate) fn ends(name: &[u8], opener: &[u8], kept: usize) -> bool {
    let same = |own: &[u8], opener: &[u8], kept: usize| {
        own[..own.len().min(kept)].eq_ignore_ascii_case(opener)
    };
    let own = own_end(name).is_some_and(|own| {
        // A condition of the project's own: `@unlessdisk … @enddisk`.
        let unless = opener.split_at_checked(6);
        let unless = unless.filter(|(word, _)| word.eq_ignore_ascii_case(b"unless"));
        same(own, opener, kept)
            || unless.is_some_and(|(word, rest)| {
                !rest.is_empty() && same(own, rest, kept.saturating_sub(word.len()))
            })
    });
    own || std::str::from_utf8(name).is_ok_and(|name| {
        let others = others_ended(&name.to_ascii_lowercase());
        others
            .iter()
            .any(|other| opener.eq_ignore_ascii_case(other.as_bytes()))
    })
}
