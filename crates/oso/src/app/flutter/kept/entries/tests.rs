//! What is kept: stamps, the merge of two instances, clears, the bounds, and which arguments
//! stay out of the file.
//!
//! Must not depend on: the disk.

use proptest::prelude::*;

use super::*;

pub(in crate::app::flutter::kept) fn package(path: &str) -> Package {
    Package {
        root: if cfg!(windows) { "C:\\r" } else { "/r" }.into(),
        path: path.into(),
    }
}

pub(in crate::app::flutter::kept) fn chosen(id: &str) -> Chosen {
    Chosen {
        id: id.into(),
        name: format!("The {id}"),
    }
}

pub(in crate::app::flutter::kept) fn words(text: &str) -> Vec<String> {
    text.split(' ').map(str::to_owned).collect()
}

fn id<'a>(entries: &'a Entries, path: &str) -> Option<&'a str> {
    entries.device(&package(path)).map(|device| &*device.id)
}

#[test]
fn a_device_and_arguments_are_kept_for_their_package_alone() {
    let mut entries = Entries::default();
    assert!(entries.choose(&package("app"), chosen("macos"), 10));
    let given = entries.give(&package("app"), words("--flavor dev"), false, 20);
    assert_eq!(given, Given::Kept);
    assert_eq!(id(&entries, "app"), Some("macos"));
    assert_eq!(
        entries.arguments(&package("app")).words,
        ["--flavor", "dev"]
    );
    assert_eq!(id(&entries, ""), None);
    assert!(entries.arguments(&package("")).words.is_empty());
}

#[test]
fn a_merge_takes_the_newer_of_each_field() {
    let mut ours = Entries::default();
    ours.choose(&package("app"), chosen("old"), 10);
    let mut theirs = ours.clone();
    ours.give(&package("app"), words("-t lib/a.dart"), false, 30);
    theirs.choose(&package("app"), chosen("new"), 20);
    theirs.choose(&package("other"), chosen("macos"), 25);
    let mut back = theirs.clone();
    back.merge(&ours);
    ours.merge(&theirs);
    for merged in [&ours, &back] {
        assert_eq!(id(merged, "app"), Some("new"));
        assert_eq!(
            merged.arguments(&package("app")).words,
            ["-t", "lib/a.dart"]
        );
        assert_eq!(id(merged, "other"), Some("macos"));
    }
    assert_eq!(ours.entries, back.entries);
}

#[test]
fn a_clear_holds_against_what_another_instance_would_write_back() {
    let mut theirs = Entries::default();
    theirs.choose(&package("app"), chosen("a"), 10);
    theirs.choose(&package("other"), chosen("b"), 11);
    let mut ours = theirs.clone();
    assert!(ours.clear(&package("app"), 20));
    assert!(!ours.clear(&package("app"), 21), "nothing left");
    ours.merge(&theirs);
    assert_eq!((id(&ours, "app"), id(&ours, "other")), (None, Some("b")));
    // What is chosen after it stays.
    ours.choose(&package("app"), chosen("c"), 1);
    ours.merge(&theirs);
    assert_eq!(id(&ours, "app"), Some("c"));
    assert_eq!(ours.clear_all(40), 2);
    ours.merge(&theirs);
    assert!(ours.entries.is_empty());
}

#[test]
fn a_clear_takes_out_what_a_clock_ahead_stamped() {
    let mut ahead = Entries::default();
    ahead.choose(&package("app"), chosen("a"), 9_000);
    ahead.choose(&package("other"), chosen("b"), 9_001);
    let mut ours = Entries::default();
    ours.clear(&package("app"), 20);
    ours.clear_of(&ahead, Some(&package("app")));
    ours.merge(&ahead);
    assert_eq!((id(&ours, "app"), id(&ours, "other")), (None, Some("b")));
    ours.clear_all(30);
    ours.clear_of(&ahead, None);
    ours.merge(&ahead);
    assert!(ours.entries.is_empty());
}

#[test]
fn the_least_recently_used_package_goes_first() {
    let mut entries = Entries::default();
    for n in 0..MAX_PACKAGES {
        entries.choose(&package(&format!("p{n}")), chosen("macos"), 1);
    }
    entries.choose(&package("p0"), chosen("linux"), 1);
    entries.choose(&package("new"), chosen("macos"), 1);
    assert_eq!(entries.entries.len(), MAX_PACKAGES);
    assert_eq!(id(&entries, "p0"), Some("linux"));
    assert_eq!(id(&entries, "p1"), None);
}

#[test]
fn arguments_that_may_hold_a_secret_stay_in_memory() {
    let kept = [
        "--flavor dev",
        "--dart-define-from-file=.env",
        "--dart-define-from-file config.json",
        "",
    ];
    let not = [
        "--dart-define=KEY=abc",
        "--dart-define KEY=abc",
        "--flavor dev --dart-define=KEY=abc",
        "--dart-defines=KEY=abc",
        "--web-define=KEY=abc",
        "--web-header=Authorization=abc",
    ];
    for (texts, given) in [(&kept[..], Given::Kept), (&not[..], Given::MemoryOnly)] {
        for text in texts {
            let mut entries = Entries::default();
            let app = package("app");
            assert_eq!(entries.give(&app, words(text), false, 1), given, "{text}");
            assert_eq!(
                entries.arguments(&app).words,
                words(text),
                "used until oso quits"
            );
        }
    }
    let mut entries = Entries::default();
    let given = entries.give(&package("app"), words("--flavor dev"), true, 1);
    assert_eq!(given, Given::MemoryOnly, "a secret was yanked in");
    assert!(entries.arguments(&package("app")).yanked);
    // Emptied, they hold none.
    let given = entries.give(&package("app"), Vec::new(), true, 2);
    assert_eq!(given, Given::Kept);
    assert!(!entries.arguments(&package("app")).memory_only);
}

#[test]
fn what_may_not_be_kept_is_refused() {
    let mut entries = Entries::default();
    for bad in ["", "-d", "a\nb", "a\u{202e}"] {
        assert!(!entries.choose(&package("app"), chosen(bad), 1), "{bad:?}");
    }
    for path in ["../out", "/abs", "a\nb", "a/../../b"] {
        assert!(
            !entries.choose(&package(path), chosen("macos"), 1),
            "{path:?}"
        );
    }
    let relative = Package {
        root: "r".into(),
        path: String::new(),
    };
    assert!(!entries.choose(&relative, chosen("macos"), 1));
    let app = package("app");
    let fits = vec!["x".repeat(MAX_ARGUMENTS - 1)];
    assert_eq!(entries.give(&app, fits.clone(), false, 1), Given::Kept);
    for words in [
        vec!["x".repeat(MAX_ARGUMENTS)],
        vec![String::new(); MAX_ARGUMENTS + 1],
        vec!["a\0b".into()],
    ] {
        assert_eq!(entries.give(&app, words, false, 2), Given::Refused);
    }
    assert_eq!(entries.arguments(&app).words, fits, "as they were");
}

#[test]
fn debug_shows_nothing_of_what_is_kept() {
    let mut entries = Entries::default();
    entries.choose(&package("hidden-app"), chosen("hidden-device"), 1);
    entries.give(&package("hidden-app"), words("--hidden-word"), false, 2);
    let shown = format!("{entries:?}");
    assert!(!shown.contains("hidden"), "{shown}");
}

proptest! {
    #[test]
    fn merging_either_way_gives_the_same_and_twice_changes_nothing(
        acts in prop::collection::vec((any::<bool>(), 0..3_usize, 0..4_usize, 0..50_u64), 0..30),
    ) {
        let mut both = [Entries::default(), Entries::default()];
        for (n, (second, path, act, now)) in acts.into_iter().enumerate() {
            let entries = &mut both[usize::from(second)];
            let package = package(["", "a", "b"][path]);
            // Every stamp its own, as those of two clocks are.
            let now = now * 100 + n as u64;
            if act == 0 {
                entries.clear(&package, now);
            } else if act == 1 {
                entries.give(&package, vec![format!("w{n}")], false, now);
            } else {
                entries.choose(&package, chosen(&format!("d{n}")), now);
            }
        }
        let [first, second] = both;
        let mut one = first.clone();
        one.merge(&second);
        let mut other = second.clone();
        other.merge(&first);
        // Two stamps are the same only when each was moved on past what its own instance knew.
        let stamps = |entries: &Entries| entries.entries.iter().map(Entry::newest).collect::<Vec<_>>();
        prop_assert_eq!(stamps(&one), stamps(&other));
        let once = one.clone();
        one.merge(&second);
        prop_assert_eq!(once, one);
    }
}
