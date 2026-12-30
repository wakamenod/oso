//! The tests of a theme's font on the UI thread: the question's words, when something is due, when
//! the line on a missing font may be said, and the updater's part with nowhere to keep anything.
//!
//! Must not depend on: the keychain, the network, a window or the person's fonts.

use super::*;

fn package(family: &str) -> &'static Package {
    update::font_package(family).unwrap()
}

#[test]
fn the_question_names_the_font_its_theme_its_size_and_both_places() {
    assert_eq!(
        question(package("JB Mono Square"), "dracula", "owner/dists"),
        "Download JB Mono Square, the font of dracula? 16 MB from owner/dists on github.com, 72 MB in ~/Library/Fonts"
    );
}

/// ADR 0377: a theme that names several families names first one that oso can download, and one
/// that names a single family names one that anyone can get.
#[test]
fn only_the_first_of_a_theme_s_several_families_has_a_package() {
    let mut families = Vec::new();
    for theme in oso_render::theme::sources() {
        let Some((first, others)) = theme.fonts().split_first() else {
            continue;
        };
        let several = !others.is_empty();
        assert_eq!(update::font_package(first).is_some(), several, "{first}");
        for other in others {
            assert!(update::font_package(other).is_none(), "{other}");
        }
        families.extend(several.then_some(*first));
    }
    families.sort_unstable();
    families.dedup();
    assert_eq!(families.len(), 7);
}

#[test]
fn it_wakes_for_the_look_after_a_start_and_for_macos_s_notice_and_never_in_the_past() {
    let start = Instant::now();
    let mut font = ThemeFont {
        typed_at: Some(start),
        ..ThemeFont::default()
    };
    assert_eq!(font.next(start), Some(start + QUIET));
    assert!(!font.quiet(start + Duration::from_millis(1999)));
    assert!(font.quiet(start + QUIET));
    assert_eq!(
        font.next(start + QUIET),
        None,
        "it waits for the first frame"
    );
    font.started = true;
    assert_eq!(font.next(start), None);
    let mut wanted = Wanted {
        package: package("JB Mono Square"),
        theme: "dracula",
        by: By::Start,
        repository: None,
    };
    font.wanted = Some(wanted.clone());
    assert_eq!(font.next(start), None, "the look tells of its end");
    wanted.repository = Some("owner/dists".to_owned());
    font.wanted = Some(wanted.clone());
    assert_eq!(font.next(start), Some(start + QUIET));
    wanted.by = By::Pick;
    font.wanted = Some(wanted);
    assert_eq!(font.next(start), None, "one picked is asked about at once");
    font.awaited = Some(("JB Mono Square", start + NOTICE));
    assert_eq!(font.next(start), Some(start + NOTICE));
}

/// ADR 0377: never by itself with `[theme] font = false` or a family `set-font` chose, also if
/// one of them came while oso looked or waited.
#[test]
fn what_came_after_the_look_can_make_the_question_of_no_use() {
    let wanted = |by| Wanted {
        package: package("JB Mono Square"),
        theme: "dracula",
        by,
        repository: Some("owner/dists".to_owned()),
    };
    for by in [By::Start, By::Pick] {
        assert!(wanted(by).is_of_use(Some("dracula"), true));
        assert!(!wanted(by).is_of_use(Some("dracula"), false), "{by:?}");
        assert!(!wanted(by).is_of_use(Some("dark"), true), "{by:?}");
    }
    assert!(wanted(By::Command).is_of_use(Some("dracula"), false));
    assert!(!wanted(By::Command).is_of_use(Some("dark"), false));
}

#[test]
fn the_question_s_words_are_withheld_from_agents() {
    let mut editor = Editor::with_buffer(oso_core::buffer::Buffer::from_text("a", ""));
    let words = question(package("JB Mono Square"), "dracula", "owner/dists");
    let id = ask(&mut editor, words.clone()).unwrap();
    let prompt = editor.prompt().unwrap();
    assert_eq!(prompt.id(), id);
    assert!(prompt.label().starts_with(&words), "the person sees them");
    assert!(prompt.label_withheld_from_agents());
}

/// ADR 0377: never the question and the line for one font at once, and the line names the font
/// only where this oso can download it.
#[test]
fn the_line_waits_for_the_look_the_question_and_the_download() {
    let mut font = ThemeFont::default();
    assert_eq!(
        font.line(),
        Line::Wait,
        "the look after the start comes first"
    );
    font.started = true;
    assert_eq!(font.line(), Line::Look);
    let wanted = Wanted {
        package: package("JB Mono Square"),
        theme: "dracula",
        by: By::Pick,
        repository: None,
    };
    for can_fetch in [false, true] {
        let say = Line::Say {
            fetchable: can_fetch,
        };
        font.can_fetch = Some(can_fetch);
        font.wanted = Some(wanted.clone());
        assert_eq!(font.line(), Line::Wait, "looking, or about to ask");
        font.wanted = None;
        assert_eq!(font.line(), say);
        let stop = Arc::new(AtomicBool::new(false));
        font.fetching = Some(("JB Mono Square", stop));
        assert_eq!(font.line(), Line::Wait, "downloading");
        font.fetching = None;
        font.awaited = Some(("JB Mono Square", Instant::now()));
        assert_eq!(font.line(), Line::Wait, "installed, and not told of yet");
        font.awaited = None;
        assert_eq!(font.line(), say, "after an n");
    }
}

#[test]
fn work_with_no_state_directory_says_so() {
    let told = std::cell::RefCell::new(Vec::new());
    let send = |event| {
        told.borrow_mut().push(format!("{event:?}"));
        true
    };
    let font = package("Go Mono Square UD");
    assert!(work(Job::Look(font), None, &send));
    assert!(work(
        Job::Fetch(font, Arc::new(AtomicBool::new(false))),
        None,
        &send
    ));
    let told = told.into_inner();
    assert_eq!(told.len(), 3);
    assert!(told[0].contains("no state directory"), "{told:?}");
    assert!(told[1].contains("Progress(None)"), "{told:?}");
    assert!(told[2].contains("no state directory"), "{told:?}");
}
