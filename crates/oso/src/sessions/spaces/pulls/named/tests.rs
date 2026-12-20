//! What `+`'s prompt takes, and which repository of a space of four it means, with the names a
//! refusal gives.
//!
//! Must not depend on: `app`, processes or a repository; what the remotes name is written here.

use super::{Named, Typed, Wanted, at_once, parse_added, which};

fn called(name: &str, number: u64) -> Option<Typed> {
    let repo = (!name.is_empty()).then(|| Wanted::Called(name.to_owned()));
    Some(Typed { repo, number })
}

fn on_github(host: Option<&str>, number: u64) -> Option<Typed> {
    let repo = Some(Wanted::OnGithub {
        host: host.map(str::to_owned),
        owner: "o".to_owned(),
        name: "api".to_owned(),
    });
    Some(Typed { repo, number })
}

#[test]
fn a_number_a_repository_s_and_an_address_are_taken() {
    assert_eq!(parse_added("12"), called("", 12));
    assert_eq!(parse_added(" api#7 "), called("api", 7));
    assert_eq!(parse_added("#7"), called("", 7));
    assert_eq!(parse_added("my repo#7"), called("my repo", 7));
    assert_eq!(parse_added("o/api#7"), on_github(None, 7));
    let github = on_github(Some("github.com"), 7);
    assert_eq!(parse_added("github.com/o/api#7"), github);
    for tail in [
        "",
        "/",
        "/files",
        "/files#diff-1",
        "?w=1",
        "#issuecomment-2",
    ] {
        let address = format!(" https://github.com/o/api/pull/7{tail} ");
        assert_eq!(parse_added(&address), github, "{address}");
    }
    for none in [
        "",
        "0",
        "api#",
        "seven",
        "1000000000",
        "/api#1",
        "a/b/c/d#1",
        "https://github.com/o/api",
        "https://github.com/o/api/issues/7",
        "https://github.com/o/api/pull/new",
        "https://github.com//api/pull/7",
    ] {
        assert_eq!(parse_added(none), None, "{none:?}");
    }
}

/// A space of four: two called otherwise on GitHub, one whose remote is not known.
fn four() -> Vec<Named> {
    let named = |name: &str, github: Option<&str>| Named {
        name: name.to_owned(),
        github: github.map(|github| format!("github.com/{github}")),
    };
    vec![
        named("api", Some("o/api-server")),
        named("docs", Some("o/docs")),
        named("site", Some("o/Web")),
        named("tools", None),
    ]
}

fn chosen(typed: &str) -> Result<usize, Vec<String>> {
    which(parse_added(typed).unwrap().repo.as_ref(), &four())
}

#[test]
fn a_repository_is_meant_by_its_name_there_or_on_github() {
    for (typed, at) in [
        ("api#1", 0),
        ("API#1", 0),
        ("api-server#1", 0),
        ("o/api-server#1", 0),
        ("O/Api-Server#1", 0),
        ("https://github.com/o/docs/pull/1/files", 1),
        ("web#1", 2),
        ("Web#1", 2),
        ("tools#1", 3),
    ] {
        assert_eq!(chosen(typed), Ok(at), "{typed}");
    }
}

#[test]
fn what_means_none_is_refused_with_the_names_that_do() {
    let names = "Its repositories: api (o/api-server), docs, site (o/Web), tools";
    let refused = |typed: &str| {
        let why = chosen(typed).unwrap_err();
        assert_eq!(why[1], names);
        why[0].clone()
    };
    assert_eq!(
        refused("1"),
        "the space has 4 repositories: type REPO#NUMBER"
    );
    assert_eq!(refused("wbe#1"), "no repository of the space is called wbe");
    // Never by the last part alone, nor on another host.
    assert_eq!(
        refused("other/docs#1"),
        "no repository of the space is other/docs on GitHub"
    );
    assert_eq!(
        refused("https://example.com/o/docs/pull/1"),
        "no repository of the space is example.com/o/docs on GitHub"
    );
    assert_eq!(
        refused("https://github.com/o/tools/pull/1"),
        "no repository of the space is github.com/o/tools on GitHub"
    );
}

#[test]
fn letter_case_tells_two_apart_and_a_name_of_both_is_refused() {
    let named = |name: &str, github: &str| Named {
        name: name.to_owned(),
        github: Some(github.to_owned()),
    };
    let called = |name: &str| Wanted::Called(name.to_owned());
    let two = [
        named("Api", "github.com/o/one"),
        named("api", "github.com/o/two"),
    ];
    assert_eq!(which(Some(&called("Api")), &two), Ok(0));
    assert_eq!(which(Some(&called("api")), &two), Ok(1));
    assert_eq!(
        which(Some(&called("API")), &two),
        Err(vec![
            "API may be each of Api (o/one), api (o/two)".to_owned()
        ])
    );
    // Two checkouts of one repository have the same pull requests.
    let both = [
        named("a", "github.com/o/api"),
        named("b", "github.com/O/api"),
    ];
    assert_eq!(which(Some(&called("api")), &both), Ok(0));
}

#[test]
fn a_name_there_needs_no_remote_and_one_repository_no_name() {
    let names = |names: &[&str]| names.iter().map(|&n| n.to_owned()).collect::<Vec<_>>();
    let called = |name: &str| Some(Wanted::Called(name.to_owned()));
    assert_eq!(at_once(None, &names(&["api"])), Some(0));
    assert_eq!(at_once(None, &names(&["api", "web"])), None);
    assert_eq!(
        at_once(called("web").as_ref(), &names(&["api", "web"])),
        Some(1)
    );
    // What its case or its name on GitHub may mean waits for the remotes.
    assert_eq!(
        at_once(called("Web").as_ref(), &names(&["api", "web"])),
        None
    );
}
