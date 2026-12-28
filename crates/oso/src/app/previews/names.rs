//! Which function `android` is asked to draw, in which module, and which of its pictures is
//! which `@Preview`'s (ADR 0360, step 5).
//!
//! Must not depend on: the editor, processes or the file system: it is given names and paths.
//!
//! - What only a drawing needs is built where oso can draw.
//! - Each name goes into an argument, so it must be plain: none can read as an option.
//! - `android` draws all the `@Preview`s of a function, and gives them in no order of the code. One
//!   is told by its own name, or as the only one left; else it is not shown as any.

#[cfg(any(unix, test))]
use std::path::{Component, Path};

/// The most characters taken of a name that `android` gives.
#[cfg(any(unix, test))]
const NAME_CHARS: usize = 200;

/// The function `name` of the Kotlin file called `file`, which starts with `head`, with its
/// package and its class, as `android` takes it. `None` where a part of it is no plain name.
pub(super) fn function(head: &str, file: &str, name: &str) -> Option<String> {
    let class = match annotated_class(head) {
        Some(class) => class.to_owned(),
        None => {
            let stem = file.strip_suffix(".kt")?;
            let mut chars = stem.chars();
            let first = chars.next()?.to_uppercase();
            format!("{first}{}Kt", chars.as_str())
        }
    };
    let package = package(head).unwrap_or_default();
    let parts = (package.split('.').filter(|part| !part.is_empty()))
        .chain([class.as_str(), name])
        .map(|part| part.trim_matches('`'));
    let mut out = String::new();
    for part in parts {
        if !plain(part) {
            return None;
        }
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(part);
    }
    Some(out)
}

/// The module in the folder `module` of the build in `root`, as Gradle names it.
#[cfg(any(unix, test))]
pub(super) fn module(root: &Path, module: &Path) -> Option<String> {
    let below = module.strip_prefix(root).ok()?;
    let mut out = String::new();
    for part in below.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        let part = part.to_str()?;
        let good = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
        if part.starts_with(['-', '.']) || !part.chars().all(good) {
            return None;
        }
        out.push(':');
        out.push_str(part);
    }
    Some(if out.is_empty() { ":".to_owned() } else { out })
}

fn plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The lines of `head` outside its block comments, without its line comments.
pub(super) fn lines(head: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0_usize;
    head.lines().filter_map(move |line| {
        let was = depth;
        depth += line.matches("/*").count();
        depth = depth.saturating_sub(line.matches("*/").count());
        let line = match was {
            0 => line,
            _ if depth == 0 => line.rsplit_once("*/").map_or("", |(_, after)| after),
            _ => "",
        };
        let line = line.split("//").next().unwrap_or_default();
        let line = line.split("/*").next().unwrap_or_default().trim();
        (!line.is_empty()).then_some(line)
    })
}

/// The package a file that starts with `head` says it is in.
pub(super) fn package(head: &str) -> Option<&str> {
    let line = lines(head).find_map(|line| line.strip_prefix("package "))?;
    Some(line.trim().trim_end_matches(';').trim())
}

/// The name `@file:JvmName` gives the file's class.
fn annotated_class(head: &str) -> Option<&str> {
    let (_, rest) = lines(head).find_map(|line| {
        (line.starts_with("@file:"))
            .then(|| line.split_once("JvmName"))
            .flatten()
    })?;
    let (_, rest) = rest.split_once('"')?;
    Some(rest.split_once('"')?.0)
}

/// What tells a `@Preview` from its function's others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Own {
    Name(String),
    /// It has no argument at all: `android` calls it as its function.
    Bare,
    /// It has arguments, and no name oso can read.
    Unnamed,
}

/// For each of `names`, a function's `@Preview`s in the code's order, the place
/// of its picture among `ids`, what `android` calls those it drew of `function`.
#[cfg(any(unix, test))]
pub(super) fn matched(function: &str, names: &[Own], ids: &[&str]) -> Vec<Option<usize>> {
    let mut found = vec![None; names.len()];
    let mut left: Vec<usize> = (0..ids.len()).collect();
    let mut open: Vec<usize> = (0..names.len()).collect();
    if names.len() == 1 && ids.len() == 1 {
        return vec![Some(0)];
    }
    for (at, name) in names.iter().enumerate() {
        if *name == Own::Unnamed {
            continue;
        }
        // Two of one name cannot be told apart. If they are the same preview, `android` gives one
        // picture, which is that of both.
        if found[at].is_some() {
            continue;
        }
        let its = |id: usize| match name {
            Own::Name(name) => own_name(function, ids[id]) == Some(name),
            Own::Bare => ids[id] == function,
            Own::Unnamed => false,
        };
        let mut of = left.iter().copied().filter(|&id| its(id));
        if let (Some(id), None) = (of.next(), of.next()) {
            left.retain(|&other| other != id);
            open.retain(|&other| names[other] != *name);
            for (other, place) in found.iter_mut().enumerate() {
                if names[other] == *name {
                    *place = Some(id);
                }
            }
        }
    }
    // Such as one whose name `android` leaves out of its id. A picture with a name can be one's
    // whose name oso cannot read, but none's of another name.
    if let ([at], [id]) = (&open[..], &left[..])
        && (names[*at] == Own::Unnamed || own_name(function, ids[*id]).is_none())
    {
        found[*at] = Some(*id);
    }
    found
}

/// Which of `ids` are of no preview of `names`, whose places are `found`: those of an annotation that
/// oso cannot read. With each its name, sorted, as `android` gives them in no order of the code.
///
/// One that may be a preview's of `names` that was not told is left out.
#[cfg(any(unix, test))]
pub(super) fn rest(
    function: &str,
    names: &[Own],
    found: &[Option<usize>],
    ids: &[&str],
) -> Vec<(Option<String>, usize)> {
    let open = || (names.iter().zip(found)).filter(|(_, place)| place.is_none());
    let is_open = |name: &str| open().any(|(own, _)| *own == Own::Name(name.to_owned()));
    let mut rest: Vec<_> = (ids.iter().enumerate())
        .filter(|(at, _)| !found.contains(&Some(*at)))
        .map(|(at, id)| (own_name(function, id), *id, at))
        .filter(|(name, ..)| match name {
            Some(name) => !is_open(name),
            None => open().next().is_none(),
        })
        .collect();
    rest.sort_unstable();
    (rest.into_iter())
        .map(|(name, _, at)| (name.map(|name| name.chars().take(NAME_CHARS).collect()), at))
        .collect()
}

/// Whether `android` gave `function` a picture of this `name` among `ids`.
#[cfg(any(unix, test))]
pub(super) fn is_given(function: &str, name: &str, ids: &[&str]) -> bool {
    ids.iter().any(|id| own_name(function, id) == Some(name))
}

/// The name in `id`, between its function's and its hash.
#[cfg(any(unix, test))]
fn own_name<'a>(function: &str, id: &'a str) -> Option<&'a str> {
    let rest = id.strip_prefix(function)?.strip_prefix('_')?;
    let (name, hash) = rest.rsplit_once('_')?;
    (hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::Own::{Bare, Name, Unnamed};
    use super::*;

    fn name(name: &str) -> Own {
        Name(name.to_owned())
    }

    #[test]
    fn a_function_is_named_with_its_package_and_its_files_class() {
        let head =
            "/* package no\n * package no */\n// package no\npackage a.b.`c` // x\n\nimport d";
        assert_eq!(
            function(head, "Card.kt", "Short").unwrap(),
            "a.b.c.CardKt.Short"
        );
        assert_eq!(function("", "card.kt", "Short").unwrap(), "CardKt.Short");
        let named = "@file:Suppress(\"x\")\n@file:JvmName(\"Cards\")\npackage a;";
        assert_eq!(
            function(named, "Card.kt", "`Short`").unwrap(),
            "a.Cards.Short"
        );
        for (head, file, name) in [
            ("", "Card.kts", "Short"),
            ("", "--sdk.kt", "Short"),
            ("package a.--b", "Card.kt", "Short"),
            ("package a", "my-card.kt", "Short"),
            ("package a", "Card.kt", "two words"),
            ("package a", "Card.kt", ""),
        ] {
            assert_eq!(function(head, file, name), None, "{head} {file} {name}");
        }
    }

    #[test]
    fn a_module_is_its_folders_below_the_build() {
        let of = |below: &str| module(Path::new("/w"), &Path::new("/w").join(below));
        assert_eq!(of("app").as_deref(), Some(":app"));
        assert_eq!(
            of("feature/shop-list").as_deref(),
            Some(":feature:shop-list")
        );
        assert_eq!(of("").as_deref(), Some(":"));
        for bad in ["-x", "a/../b", "a:b", "a b", ".hidden"] {
            assert_eq!(of(bad), None, "{bad}");
        }
        assert_eq!(module(Path::new("/w"), Path::new("/other")), None);
    }

    /// The ids `android` gave in the trials of 2026-12-26.
    #[test]
    fn pictures_are_told_by_name_then_as_the_only_one_left() {
        let ids = [
            "f_(x)_08f3b6bf",
            "f",
            "f_A & B_b67b630a",
            "f_a_b_ef5df501",
            "f_カード_1ae34634",
        ];
        let names = [
            name("カード"),
            Bare,
            name("a_b"),
            name("A & B"),
            name("(x)"),
        ];
        let places = [Some(4), Some(1), Some(3), Some(2), Some(0)];
        assert_eq!(matched("f", &names, &ids), places);
        // Its name is missing from its id, and it is the only one.
        let ids = ["f_9507a9be", "f_Zed_88be825e"];
        let names = [name("Zed"), name("Alpha: a/b")];
        assert_eq!(matched("f", &names, &ids), [Some(1), Some(0)]);
        assert_eq!(matched("f", &[name("a/b")], &["f_9507a9be"]), [Some(0)]);
    }

    /// What a library's annotation gave beside the function's own previews.
    #[test]
    fn the_pictures_that_are_nobodys_are_the_rest_but_for_those_that_may_be_an_own_ones() {
        let rest = |names: &[Own], ids: &[&str]| {
            let found = matched("f", names, ids);
            let rest = rest("f", names, &found, ids);
            (rest.into_iter())
                .map(|(name, at)| (name.unwrap_or_default(), at))
                .collect::<Vec<_>>()
        };
        let is = |name: &str, at| (name.to_owned(), at);
        let ids = ["f_Light_b29dc7a7", "f_Dark_d19fbf1f", "f"];
        assert_eq!(rest(&[Bare], &ids), [is("Dark", 1), is("Light", 0)]);
        assert_eq!(
            rest(&[], &ids),
            [is("", 2), is("Dark", 1), is("Light", 0)],
            "all, if it has no preview of its own"
        );
        assert_eq!(rest(&[Bare], &["f"]), [], "the annotation gave none");
        // Which `Light` is the function's own is not known, and which has no name neither.
        let ids = ["f_Light_b29dc7a7", "f_Light_7f8c3f8b", "f_Dark_d19fbf1f"];
        assert_eq!(rest(&[name("Light")], &ids), [is("Dark", 2)]);
        let ids = ["f_2c432f2f", "f_Dark_d19fbf1f", "f_71119327"];
        assert_eq!(rest(&[Unnamed], &ids), [is("Dark", 1)]);
        assert_eq!(rest(&[Bare, name("a/b")], &ids), [is("Dark", 1)]);
        // Two of one name are told by their pictures alone, always in one order.
        let ids = ["f_Small_7f8c3f8b", "f_Small_0c132466"];
        assert_eq!(rest(&[], &ids), [is("Small", 1), is("Small", 0)]);
        // The own one has no picture; the other's is not taken for it.
        assert_eq!(
            rest(&[name("Gone")], &["f_Dark_d19fbf1f", "f"]),
            [is("Dark", 0)]
        );
        assert_eq!(
            matched("f", &[name("Gone"), Bare], &["f_Dark_d19fbf1f", "f"])[0],
            None
        );
    }

    #[test]
    fn those_that_cannot_be_told_apart_have_none() {
        let ids = [
            "f_2c432f2f",
            "f_71119327",
            "f_Zed_88be825e",
            "f_Zed_df5c1079",
            "f_Dark_0b45108c",
        ];
        let names = [name("Zed"), Unnamed, name("Dark"), Unnamed, name("Zed")];
        assert_eq!(
            matched("f", &names, &ids),
            [None, None, Some(4), None, None]
        );
        assert_eq!(
            matched("f", &[Unnamed, name("A")], &["f_A_0b45108c"]),
            [None, Some(0)]
        );
        assert_eq!(matched("f", &[Bare], &[]), [None]);
    }

    /// The ids of the trial of 2026-12-28: `@Preview(name = "Light")` above `@PreviewLightDark`.
    #[test]
    fn two_that_are_the_same_preview_share_its_one_picture() {
        let ids = ["f_Dark_d19fbf1f", "f_Light_b29dc7a7"];
        let names = [name("Light"), name("Light"), name("Dark")];
        assert_eq!(matched("f", &names, &ids), [Some(1), Some(1), Some(0)]);
        assert_eq!(matched("f", &[Bare, Bare], &["f"]), [Some(0), Some(0)]);
    }

    /// The names of Google's annotations, as `android` gave them on 2026-12-28.
    #[test]
    fn googles_names_are_read_whole() {
        let ids = [
            "f_Phone - Landscape_43e84ea8",
            "f_Phone_69f9ee8f",
            "f_100%_d8fdc6a2",
        ];
        let names = [name("Phone"), name("Phone - Landscape"), name("100%")];
        assert_eq!(matched("f", &names, &ids), [Some(1), Some(0), Some(2)]);
        assert!(is_given("f", "Phone", &ids) && !is_given("f", "Tablet", &ids));
    }

    #[test]
    fn a_bare_one_beside_one_with_arguments_is_told_from_it() {
        let names = [Unnamed, Bare];
        assert_eq!(
            matched("f", &names, &["f", "f_2c432f2f"]),
            [Some(1), Some(0)]
        );
    }

    /// The ids `android` gave on 2026-12-28 for annotations of a project's own. Two with no name, or
    /// of one name, differ in the hash alone, so neither is told.
    #[test]
    fn the_previews_of_a_projects_own_annotation_are_told_by_their_names() {
        let ids = [
            "A_Dark_d19fbf1f",
            "A_Large_b5a263b1",
            "A_Light_b29dc7a7",
            "A_Outer_79fbd1c1",
            "A_Small_0c132466",
        ];
        let names = ["Small", "Large", "Light", "Dark", "Outer"].map(name);
        let places = [Some(4), Some(1), Some(2), Some(0), Some(3)];
        assert_eq!(matched("A", &names, &ids), places);
        let nameless = ["B_459bcdf2", "B_f8255ab1"];
        assert_eq!(matched("B", &[Unnamed, Unnamed], &nameless), [None, None]);
        let twice = ["E_Small_0c132466", "E_Small_7f8c3f8b"];
        let small = [name("Small"), name("Small")];
        assert_eq!(matched("E", &small, &twice), [None, None]);
    }
}
