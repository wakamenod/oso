//! Landed or only merged (ADR 0275): work merged into an integration branch asks before its
//! worktree goes, until it is in a landing branch by ancestry, by its pull request's merge
//! commit, or by a later pull request that brought the integration branch on, a squash's too.
//! The landing branches the settings and a remote's `HEAD` give, and the fetch that keeps their
//! refs fresh.
//!
//! Must not depend on: `app`, `dispatch` or winit; these read the repository as a job does.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use oso_platform::process::Executable;

use super::super::checks::{self, Check, Depth, Held, Removal};
use super::super::facts::RepoFacts;
use super::super::git::MergedPr;
use super::super::landing;
use super::super::merged::{self, Integrated, Merged, Promoted, PullJudge};
use super::Scratch;
use crate::git::Gh;

/// A worktree on `branch` with one commit of its own.
fn worked(s: &Scratch, branch: &str) -> PathBuf {
    let made = s.create(branch).unwrap();
    fs::write(made.path.join(format!("{branch}.txt")), "b\n").unwrap();
    s.git_in(&made.path, &["add", "."]);
    s.git_in(&made.path, &["commit", "-q", "-m", "work"]);
    made.path
}

/// Runs `steps` with `branch` checked out in the main checkout, then goes back to `main`.
fn on(s: &Scratch, branch: &str, steps: &[&[&str]]) {
    s.git(&["checkout", "-q", branch]);
    for step in steps {
        s.git(step);
    }
    s.git(&["checkout", "-q", "main"]);
}

/// The commit `revision` is.
fn commit(s: &Scratch, revision: &str) -> String {
    String::from_utf8(s.git(&["rev-parse", revision]))
        .unwrap()
        .trim()
        .to_owned()
}

/// A fake `gh` that prints the answer kept for the branch its `--head` names, `[]` for any
/// other, and succeeds.
fn gh_by_head(s: &Scratch, answers: &[(&str, String)]) -> Gh {
    let script = s.dir.join("gh-by-head");
    let text = "#!/bin/sh\n\
        h=none\n\
        for a in \"$@\"; do if [ \"$p\" = \"--head\" ]; then h=\"$a\"; fi; p=\"$a\"; done\n\
        f=\"$0.$h.json\"\n\
        [ -f \"$f\" ] || { printf '[]'; exit 0; }\n\
        while IFS= read -r l; do printf '%s\\n' \"$l\"; done < \"$f\"\n\
        printf '%s' \"$l\"\n";
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    for (head, answer) in answers {
        fs::write(s.dir.join(format!("gh-by-head.{head}.json")), answer).unwrap();
    }
    Gh::at(Executable::absolute(script).unwrap())
}

/// `gh pr list`'s answer for one merged pull request.
fn pull(number: u64, head: &str, base: &str, merge: Option<&str>) -> String {
    let merge = merge.map_or_else(String::new, |m| {
        format!(r#","mergeCommit":{{"oid":"{m}"}}"#)
    });
    format!(r#"[{{"number":{number},"headRefOid":"{head}","baseRefName":"{base}"{merge}}}]"#)
}

#[test]
fn work_merged_into_an_integration_branch_asks_until_it_lands() {
    let s = Scratch::new("landed-integration");
    s.with_origin();
    let path = worked(&s, "feat");
    s.git(&["branch", "develop", "main"]);
    on(
        &s,
        "develop",
        &[&["merge", "-q", "--no-ff", "-m", "in", "feat"]],
    );
    s.git(&["push", "-q", "origin", "develop"]);
    let asks = s.removal(&path, &Held::default(), None);
    assert!(
        matches!(&asks, Ok(Removal::Unmerged(unmerged))
            if unmerged.words == "is merged into \"origin/develop\" but not yet in \"origin/main\""),
        "{asks:?}"
    );
    let repo = s.repo();
    let tip = merged::tip(&repo, "feat").unwrap();
    let found = merged::merged(&repo, None, &s.facts(), "feat", &tip);
    assert!(found.is_merged() && !found.is_landed(), "{found:?}");
    assert_eq!(
        found.how(),
        "merged into origin/develop, not yet in origin/main"
    );
    s.git(&["merge", "-q", "develop"]);
    s.git(&["push", "-q", "origin", "main"]);
    assert_eq!(
        s.removal(&path, &Held::default(), None),
        Ok(Removal::Merged)
    );
}

#[test]
fn a_squash_into_an_integration_branch_lands_with_the_pull_request_that_brings_it_on() {
    let s = Scratch::new("landed-promoted");
    s.with_origin();
    worked(&s, "feat");
    s.git(&["push", "-q", "origin", "feat"]);
    s.git(&["branch", "develop", "main"]);
    on(
        &s,
        "develop",
        &[
            &["merge", "-q", "--squash", "feat"],
            &["commit", "-q", "-m", "squash feat"],
        ],
    );
    s.git(&["push", "-q", "origin", "develop"]);
    s.git(&["remote", "set-url", "origin", "https://github.com/o/r.git"]);
    let repo = s.repo();
    let tip = merged::tip(&repo, "feat").unwrap();
    let squashed = commit(&s, "develop");
    let into_develop = pull(7, &tip, "develop", Some(&squashed));

    // Not brought on yet: merged, not landed, and the question says where it is.
    let gh = gh_by_head(&s, &[("feat", into_develop.clone())]);
    let found = merged::merged(&repo, Some(&gh), &s.facts(), "feat", &tip);
    let Merged::Integrated(integrated) = &found else {
        panic!("not merged into develop: {found:?}");
    };
    assert_eq!(
        integrated.question_words(),
        "is merged into \"origin/develop\" (pull request #7) but not yet in \"origin/main\""
    );

    // The integration branch squashed into main by pull request #9.
    on(&s, "main", &[]);
    s.git(&["merge", "-q", "--squash", "develop"]);
    s.git(&["commit", "-q", "-m", "release"]);
    let gh = gh_by_head(
        &s,
        &[
            ("feat", into_develop),
            ("develop", pull(9, &squashed, "main", None)),
        ],
    );
    let found = merged::merged(&repo, Some(&gh), &s.facts(), "feat", &tip);
    let Merged::Promoted(promoted) = &found else {
        panic!("not landed: {found:?}");
    };
    assert_eq!(
        (promoted.by, promoted.into.as_str()),
        (Some(9), "origin/develop")
    );
    assert!(found.is_landed());
    assert_eq!(
        found.how(),
        "merged (pull request #7 into origin/develop), landed by pull request #9"
    );
}

#[test]
fn a_pull_request_s_merge_commit_in_a_landing_branch_has_landed() {
    let s = Scratch::new("landed-merge-commit");
    s.with_origin();
    worked(&s, "feat");
    s.git(&["push", "-q", "origin", "feat"]);
    s.git(&["branch", "develop", "main"]);
    on(
        &s,
        "develop",
        &[
            &["merge", "-q", "--squash", "feat"],
            &["commit", "-q", "-m", "squash feat"],
        ],
    );
    s.git(&["push", "-q", "origin", "develop"]);
    s.git(&["merge", "-q", "develop"]);
    s.git(&["push", "-q", "origin", "main"]);
    s.git(&["remote", "set-url", "origin", "https://github.com/o/r.git"]);
    let repo = s.repo();
    let tip = merged::tip(&repo, "feat").unwrap();
    let squashed = commit(&s, "develop");
    let gh = gh_by_head(&s, &[("feat", pull(7, &tip, "develop", Some(&squashed)))]);
    let found = merged::merged(&repo, Some(&gh), &s.facts(), "feat", &tip);
    assert!(
        matches!(&found, Merged::Promoted(promoted) if promoted.by.is_none()),
        "{found:?}"
    );
}

#[test]
fn landing_branches_come_from_the_setting_else_main_else_the_remote_s_head() {
    let s = Scratch::new("landed-lines");
    s.with_origin();
    let repo = s.repo();
    let names = |facts: &RepoFacts| -> HashSet<String> { facts.landing.clone() };
    let one = |name: &str| HashSet::from([name.to_owned()]);
    assert_eq!(names(&s.facts()), one("refs/remotes/origin/main"));

    s.git(&["update-ref", "refs/remotes/origin/production", "main"]);
    let set = ["production".to_owned()];
    let facts = RepoFacts::gather(&repo, (None, Some(&set)), &[], None);
    assert_eq!(names(&facts), one("refs/remotes/origin/production"));
    let mains = facts.mains.as_ref().unwrap();
    assert!(
        mains.contains("refs/remotes/origin/production")
            && mains.contains("refs/remotes/origin/main")
    );
    assert_eq!(facts.first_landing().as_deref(), Some("origin/production"));

    // Neither main nor master: what the remote's HEAD names.
    s.git(&["update-ref", "refs/remotes/origin/trunk", "main"]);
    s.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    s.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/trunk",
    ]);
    assert_eq!(names(&s.facts()), one("refs/remotes/origin/trunk"));
}

#[test]
fn a_fetch_brings_the_main_lines_up_to_date_and_a_failure_says_why() {
    let s = Scratch::new("landed-fetch");
    s.with_origin();
    s.git(&["commit", "-q", "--allow-empty", "-m", "newer"]);
    s.git(&["push", "-q", "origin", "main"]);
    s.git(&["update-ref", "refs/remotes/origin/main", "main~1"]);
    let repo = s.repo();
    let facts = s.facts();
    assert_eq!(
        facts.wanted(),
        [landing::Wanted {
            remote: "origin".into(),
            branches: vec!["main".into()],
        }]
    );
    landing::fetch(&repo, &facts.wanted()).unwrap();
    assert_eq!(commit(&s, "refs/remotes/origin/main"), commit(&s, "main"));

    let gone = s.dir.join("gone.git");
    s.git(&["remote", "set-url", "origin", gone.to_str().unwrap()]);
    let why = landing::fetch(&repo, &facts.wanted()).unwrap_err();
    assert!(
        why.starts_with("git fetch from \"origin\" failed: "),
        "{why}"
    );
}

/// Only a judgment that the work landed lets a removal go unasked (ADR 0275): one not known
/// (the listing's `landed: null`) is refused, and one merged only into an integration branch,
/// or not merged, asks the person.
#[test]
fn nothing_short_of_landed_removes_a_worktree_unasked() {
    let s = Scratch::new("landed-only");
    s.with_origin();
    let path = worked(&s, "feat");
    let held = Held::default();
    let repo = s.repo();
    let facts = s.facts();
    let looked = checks::look(
        &repo,
        None,
        &facts,
        s.listed(&path),
        &held,
        Depth::UntilRefused,
    );
    let with = |merged: Option<Merged>| {
        let mut looked = looked.clone();
        looked.merged = merged;
        checks::removable(&looked, &held)
    };
    assert!(
        matches!(with(None), Err(Check::NotMerged(_))),
        "{:?}",
        with(None)
    );
    let integrated = Merged::Integrated(Box::new(Integrated {
        into: "origin/develop".into(),
        pull: None,
        landing: None,
        note: Some("git fetch from \"origin\" failed: gone".into()),
    }));
    let not_landed = [
        Merged::No("not known: gh failed".into()),
        Merged::No("not merged, as far as the remotes show (the fetch failed)".into()),
        integrated,
    ];
    for merged in not_landed {
        let said = format!("{merged:?}");
        assert!(
            matches!(with(Some(merged)), Ok(Removal::Unmerged(_))),
            "{said} must ask"
        );
    }
    let promoted = Merged::Promoted(Box::new(Promoted {
        pull: None,
        into: "origin/develop".into(),
        by: Some(9),
    }));
    for merged in [Merged::Ancestor("origin/main".into()), promoted] {
        assert_eq!(with(Some(merged)), Ok(Removal::Merged));
    }
}

/// A fetch that fails keeps the refs as they were: work they show only integrated still asks,
/// and says why it is not known to have landed. Once a fetch works, it lands.
#[test]
fn a_failed_fetch_still_asks_and_says_why() {
    let s = Scratch::new("landed-fetch-failed");
    s.with_origin();
    let path = worked(&s, "feat");
    s.git(&["branch", "develop", "main"]);
    on(
        &s,
        "develop",
        &[&["merge", "-q", "--no-ff", "-m", "in", "feat"]],
    );
    s.git(&["push", "-q", "origin", "develop"]);
    let before = commit(&s, "main");
    s.git(&["merge", "-q", "develop"]);
    s.git(&["push", "-q", "origin", "main"]);
    // The remote's main has the work; this repository's copy of it does not yet.
    s.git(&["update-ref", "refs/remotes/origin/main", &before]);
    let url = s.dir.join("origin.git");
    let gone = s.dir.join("gone.git");
    s.git(&["remote", "set-url", "origin", gone.to_str().unwrap()]);

    let repo = s.repo();
    let held = Held::default();
    let mut facts = s.facts();
    facts.fetch_failed = landing::fetch(&repo, &facts.wanted()).err();
    assert!(facts.fetch_failed.is_some());
    let looked = checks::look(
        &repo,
        None,
        &facts,
        s.listed(&path),
        &held,
        Depth::UntilRefused,
    );
    let merged = looked.merged.clone().unwrap();
    assert!(!merged.is_landed(), "{merged:?}");
    assert!(
        merged.how().contains("git fetch from \"origin\" failed"),
        "{}",
        merged.how()
    );
    assert!(
        matches!(checks::removable(&looked, &held), Ok(Removal::Unmerged(_))),
        "{looked:?}"
    );

    s.git(&["remote", "set-url", "origin", url.to_str().unwrap()]);
    landing::fetch(&repo, &facts.wanted()).unwrap();
    assert_eq!(s.removal(&path, &held, None), Ok(Removal::Merged));
}

/// With no landing branch to be found, neither main nor master nor a remote's `HEAD`, nothing
/// has landed: work pushed to another branch asks.
#[test]
fn with_no_landing_branch_a_removal_asks() {
    let s = Scratch::new("landed-none");
    s.with_origin();
    let path = worked(&s, "feat");
    s.git(&["push", "-q", "origin", "feat:trunk"]);
    s.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    let facts = s.facts();
    assert!(facts.landing.is_empty(), "{:?}", facts.landing);
    let repo = s.repo();
    let tip = merged::tip(&repo, "feat").unwrap();
    let found = merged::merged(&repo, None, &facts, "feat", &tip);
    assert!(!found.is_landed(), "{found:?}");
    let asks = s.removal(&path, &Held::default(), None);
    assert!(matches!(asks, Ok(Removal::Unmerged(_))), "{asks:?}");
}

/// A space's merged pull request, its worktree gone or not, is judged as a worktree's work is
/// (ADR 0275): its base a landing branch; its merge commit in one; or its integration branch
/// brought into one by a later pull request, a squash's too. Else it is merged, not landed.
#[test]
fn a_recorded_pull_request_is_judged_by_its_base_merge_commit_or_promotion() {
    let s = Scratch::new("landed-record");
    s.with_origin();
    worked(&s, "feat");
    s.git(&["push", "-q", "origin", "feat"]);
    s.git(&["branch", "develop", "main"]);
    on(
        &s,
        "develop",
        &[
            &["merge", "-q", "--squash", "feat"],
            &["commit", "-q", "-m", "squash feat"],
        ],
    );
    s.git(&["push", "-q", "origin", "develop"]);
    s.git(&["remote", "set-url", "origin", "https://github.com/o/r.git"]);
    let repo = s.repo();
    let head = merged::tip(&repo, "feat").unwrap();
    let squashed = commit(&s, "develop");
    let recorded = |base: &str, merge: Option<&str>| MergedPr {
        number: 7,
        head: head.clone(),
        base: base.to_owned(),
        title: String::new(),
        created: None,
        merged_at: None,
        merge: merge.map(str::to_owned),
    };
    let facts = s.facts();
    let gh = gh_by_head(&s, &[]);
    let judge = PullJudge::new(&repo, Some(&gh), &facts).unwrap();
    assert!(judge.pull(&recorded("main", None)).is_landed());
    let short = judge.pull(&recorded("develop", Some(&squashed)));
    assert!(matches!(short, Merged::Integrated(_)), "{short:?}");
    assert_eq!(
        short.how(),
        "merged into origin/develop (pull request #7), not yet in origin/main"
    );
    let gone = PullJudge::new(&repo, None, &facts).unwrap();
    let unknown = gone.pull(&recorded("develop", Some(&squashed)));
    assert!(
        !unknown.is_landed() && unknown.how().contains("gh is not found"),
        "{unknown:?}"
    );

    // develop squashed into main by pull request #9.
    s.git(&["merge", "-q", "--squash", "develop"]);
    s.git(&["commit", "-q", "-m", "release"]);
    let gh = gh_by_head(&s, &[("develop", pull(9, &squashed, "main", None))]);
    let judge = PullJudge::new(&repo, Some(&gh), &facts).unwrap();
    let found = judge.pull(&recorded("develop", Some(&squashed)));
    assert!(
        matches!(&found, Merged::Promoted(promoted) if promoted.by == Some(9)),
        "{found:?}"
    );

    // develop merged into main and pushed: its merge commit is in main, no gh needed.
    s.git(&["update-ref", "refs/remotes/origin/main", &squashed]);
    let facts = s.facts();
    let gone = PullJudge::new(&repo, None, &facts).unwrap();
    let found = gone.pull(&recorded("develop", Some(&squashed)));
    assert!(
        matches!(&found, Merged::Promoted(promoted) if promoted.by.is_none()),
        "{found:?}"
    );
}
