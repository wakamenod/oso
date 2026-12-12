//! A space's issue as typed and as kept (ADR 0275, section 8): its forms, the remote's part,
//! the hosts that have an address, and other text kept as typed.
//!
//! Must not depend on: the app, threads or processes.

use super::*;

fn github(repo: &str, number: u64) -> Issue {
    Issue::GitHub {
        repo: repo.to_owned(),
        number,
    }
}

#[test]
fn an_address_is_kept_canonical() {
    for typed in [
        "https://github.com/acme/web/issues/123",
        "  https://github.com/acme/web/issues/123/  ",
        "https://github.com/acme/web/issues/123#issuecomment-1",
        "https://GitHub.com/acme/web/pull/123?x=1",
    ] {
        assert_eq!(
            Issue::parse(typed),
            github("github.com/acme/web", 123),
            "{typed}"
        );
    }
    let issue = Issue::parse("github.com/acme/web#123");
    assert_eq!(issue, github("github.com/acme/web", 123));
    assert_eq!(issue.stored(), "github.com/acme/web#123");
    assert_eq!(Issue::parse(&issue.stored()), issue);
}

#[test]
fn a_short_form_takes_the_remote() {
    let remote = Some("ghe.example.com/acme/web");
    let short = Issue::parse("#7");
    assert!(short.needs_remote());
    assert_eq!(
        short.clone().resolved(remote),
        github("ghe.example.com/acme/web", 7)
    );
    // With no remote, it is kept as typed (Q7-2).
    let kept = short.resolved(None);
    assert_eq!(kept.stored(), "#7");
    assert_eq!(kept.number(), Some(7));
    assert_eq!(kept.address(None), None);

    let named = Issue::parse("acme/api#9");
    assert!(!named.needs_remote());
    assert_eq!(
        named.clone().resolved(remote),
        github("ghe.example.com/acme/api", 9)
    );
    assert_eq!(named.resolved(None), github("github.com/acme/api", 9));
}

#[test]
fn only_github_and_gh_host_have_an_address() {
    let on_github = Issue::parse("https://github.com/acme/web/issues/1");
    assert_eq!(
        on_github.address(None).as_deref(),
        Some("https://github.com/acme/web/issues/1")
    );
    let elsewhere = Issue::parse("https://ghe.example.com/acme/web/issues/1");
    assert_eq!(elsewhere.address(None), None);
    assert_eq!(
        elsewhere.address(Some("ghe.example.com")).as_deref(),
        Some("https://ghe.example.com/acme/web/issues/1")
    );
    // A site an agent picked is never opened (Q7-1).
    assert_eq!(Issue::parse("evil.example/a/b#1").address(None), None);
}

#[test]
fn other_text_is_kept_as_typed_and_cleaned() {
    assert_eq!(Issue::parse(""), Issue::None);
    assert_eq!(Issue::parse("  \u{200b} "), Issue::None);
    let key = Issue::parse("PROJ-12\u{202e}  login\ttimeout");
    assert_eq!(key, Issue::Text("PROJ-12 login timeout".to_owned()));
    assert_eq!(key.number(), None);
    for odd in [
        "#0",
        "#-1",
        "#12a",
        "#9999999999",
        "a/b/c/d#1",
        "-x/y#1",
        "https://github.com/acme/web/tree/1",
        "http://github.com/acme/web/issues/1",
    ] {
        assert!(matches!(Issue::parse(odd), Issue::Text(_)), "{odd}");
    }
    let long = "x".repeat(300);
    assert_eq!(Issue::parse(&long).stored().len(), MAX_ISSUE);
}
