//! A repository's run thread with a remote, a bare repository beside it: where a push goes
//! with and without a target, setting the upstream, a forced push whose lease git refuses once
//! the remote moved, fetching and pulling fast-forward only, fixup and squash commits, and a
//! failure for want of a key.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;
use std::time::Duration;

use oso_core::editor::{CommitKind, CommitSwitches, FetchFrom, PullHow, PushSwitches};

use super::super::{Planned, RemoteRun, RunEnd, RunReport, RunRequest, Source, Want};
use super::{head_of, repo, runner, subject, until_end};
use crate::review::tests::{Repo, Template};

/// A repository with a first commit and an empty bare remote, `origin`, beside it: a copy of
/// [`REMOTE`].
pub(super) fn with_remote(name: &str) -> (Repo, String) {
    let repo = REMOTE.copy(name);
    let bare = bare(&repo);
    (repo, bare)
}

/// The bare remote beside `repo`, without Windows' verbatim prefix, which git cannot take.
fn bare(repo: &Repo) -> String {
    let bare = crate::git::for_git(&repo.dir.join("remote.git"));
    bare.to_str().unwrap().to_owned()
}

/// What [`with_remote`] copies.
// `cfg(test)` again, as this file is a test module only through `tests.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static REMOTE: Template = Template::new("run-remote", |name| {
    let repo = repo(name);
    let bare = bare(&repo);
    repo.git(&["init", "-q", "--bare", "-b", "main", &bare]);
    repo.git(&["remote", "add", "origin", &bare]);
    repo
});

/// [`with_remote`] with `main` pushed as its upstream, and the remote then moved on by a commit
/// that adds `b.txt` from another clone, `other`, beside it: a copy of [`MOVED_ON`].
fn moved_on(name: &str) -> (Repo, String) {
    let repo = MOVED_ON.copy(name);
    let bare = bare(&repo);
    (repo, bare)
}

/// What [`moved_on`] copies.
#[cfg(test)]
static MOVED_ON: Template = Template::new("run-moved-on", |name| {
    let (repo, bare) = with_remote(name);
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    let other = crate::git::for_git(&repo.dir.join("other"));
    let other = other.to_str().unwrap();
    repo.git(&["clone", "-q", &bare, other]);
    std::fs::write(repo.dir.join("other/b.txt"), "b\n").unwrap();
    repo.git(&["-C", other, "add", "b.txt"]);
    repo.git(&["-C", other, "commit", "-q", "-m", "theirs"]);
    repo.git(&["-C", other, "push", "-q", "origin", "main"]);
    repo
});

/// What the next plan says.
fn planned(got: &mpsc::Receiver<RunReport>) -> Result<Planned, String> {
    loop {
        if let RunReport::Planned(planned) = got.recv_timeout(Duration::from_secs(30)).unwrap() {
            return planned;
        }
    }
}

fn plan(
    runner: &super::super::Runner,
    got: &mpsc::Receiver<RunReport>,
    want: Want,
    switches: PushSwitches,
) -> Result<Planned, String> {
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Plan { want, switches })));
    planned(got)
}

fn text(repo: &Repo, args: &[&str]) -> String {
    String::from_utf8(repo.git(args)).unwrap().trim().to_owned()
}

#[test]
fn a_branch_with_no_upstream_asks_for_a_remote_and_u_sets_it() {
    let (repo, _) = with_remote("run-push-upstream");
    let (runner, got) = runner(&repo);
    let none = PushSwitches::default();
    assert_eq!(
        plan(&runner, &got, Want::Upstream, none),
        Ok(Planned::Remote {
            remotes: vec!["origin".into()],
            set_upstream: true,
        })
    );
    let want = Want::Remote {
        remote: "origin".into(),
        set_upstream: true,
    };
    let Ok(Planned::Ready(push)) = plan(&runner, &got, want, none) else {
        panic!("no plan");
    };
    assert!(push.set_upstream);
    assert_eq!(push.destination(), "origin/main");
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Push {
        push,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(output.contains("--set-upstream -- origin refs/heads/main:refs/heads/main"));
    assert_eq!(
        text(&repo, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        "origin/main"
    );
    // Now `p` follows `@{push}`, which `push.default` makes the upstream.
    let Ok(Planned::Ready(push)) = plan(&runner, &got, Want::PushRemote, none) else {
        panic!("no push target");
    };
    assert_eq!(push.destination(), "origin/main");
    assert!(!push.set_upstream);
    // `e` lists the branch's own name on each remote first.
    let Ok(Planned::Branch { targets }) = plan(&runner, &got, Want::Elsewhere, none) else {
        panic!("no targets");
    };
    assert_eq!(targets.first().map(String::as_str), Some("origin/main"));
    // A remote that is not one, and a branch git would refuse, are refused.
    let want = Want::Remote {
        remote: "nowhere".into(),
        set_upstream: false,
    };
    assert!(plan(&runner, &got, want, none).is_err());
    assert!(plan(&runner, &got, Want::Branch("origin/-f".into()), none).is_err());
}

#[test]
fn a_forced_push_names_what_it_drops_and_git_refuses_it_once_the_remote_moved() {
    // Another clone moved the remote on.
    let (repo, bare) = moved_on("run-push-lease");
    // Here, the last commit is made again, and the remote's move is not fetched.
    repo.git(&["commit", "-q", "--amend", "-m", "first, again"]);
    let (runner, got) = runner(&repo);
    let force = PushSwitches {
        force_with_lease: true,
        no_verify: false,
    };
    let Ok(Planned::Ready(push)) = plan(&runner, &got, Want::Upstream, force) else {
        panic!("no plan");
    };
    let (named, count) = push.dropped.clone().unwrap();
    assert_eq!(count, 1, "{named:?}");
    assert!(named[0].ends_with(" first"), "{named:?}");
    // A commit made after the question: the push it asked about is refused.
    let mut moved = push.clone();
    moved.head = "0".repeat(40);
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Push {
        push: moved,
        pass: Vec::new(),
    })));
    let (end, _, _) = until_end(&got);
    assert!(
        matches!(&end, RunEnd::Refused(why) if why.contains("moved since the question")),
        "{end:?}"
    );
    let lease = push.lease.clone().unwrap();
    assert_eq!(lease, text(&repo, &["rev-parse", "origin/main"]));
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Push {
        push,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert!(
        matches!(&end, RunEnd::Failed { said, .. } if said.starts_with("git push --force-with-lease origin/main failed")),
        "{end:?} {output}"
    );
    assert_eq!(
        String::from_utf8(repo.git(&["--git-dir", &bare, "log", "-1", "--format=%s"]))
            .unwrap()
            .trim(),
        "theirs"
    );
    // Fetched and pulled fast-forward only, it would go apart: git refuses that too.
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Fetch {
        from: FetchFrom::Upstream,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Pull {
        how: oso_core::editor::PullHow::FfOnly,
        from: crate::vcs::run::Source::Upstream,
        pass: Vec::new(),
    })));
    let (end, _, _) = until_end(&got);
    assert!(matches!(end, RunEnd::Failed { .. }), "{end:?}");
    assert_eq!(subject(&repo), "first, again");
}

#[test]
fn a_fetch_and_a_fast_forward_pull_take_the_remote_s_commits() {
    let (repo, _) = moved_on("run-pull");
    let (runner, got) = runner(&repo);
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Fetch {
        from: FetchFrom::All,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(
        output.contains("$ git fetch --prune --progress --all"),
        "{output}"
    );
    assert_eq!(subject(&repo), "first");
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Pull {
        how: oso_core::editor::PullHow::FfOnly,
        from: crate::vcs::run::Source::Upstream,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert_eq!(subject(&repo), "theirs");
}

#[test]
fn a_fixup_and_a_squash_are_made_for_an_earlier_commit() {
    let repo = repo("run-fixup");
    let first = text(&repo, &["rev-parse", "HEAD"]);
    // Both asked for at the first commit: the fixup on top since does not refuse the squash.
    let head = head_of(&repo);
    let (runner, got) = runner(&repo);
    for (kind, message, file, want) in [
        (CommitKind::Fixup, None, "b.txt", "fixup! first"),
        (
            CommitKind::Squash,
            Some(b"More of it\n".to_vec()),
            "c.txt",
            "squash! first",
        ),
    ] {
        std::fs::write(repo.root.join(file), "x\n").unwrap();
        repo.git(&["add", file]);
        assert!(runner.ask(RunRequest::Commit {
            kind,
            switches: CommitSwitches::default(),
            message,
            pass: Vec::new(),
            target: Some(first.clone()),
            head: head.clone(),
        }));
        let (end, output, _) = until_end(&got);
        assert_eq!(end, RunEnd::Done, "{output}");
        assert_eq!(subject(&repo), want);
    }
    let body = text(&repo, &["log", "-1", "--format=%b"]);
    assert_eq!(body, "More of it");
}

#[cfg(unix)]
#[test]
fn a_remote_that_wants_a_key_says_how_to_get_past_it() {
    let (repo, _) = with_remote("run-push-key");
    let ssh = repo.dir.join("fake-ssh");
    let session = repo.dir.join("session");
    // It says the state of its group's leader, git: `s` marks a session's leader.
    let script = format!(
        "#!/bin/sh\nps -o stat= -p $(ps -o pgid= -p $$) > '{}'\n\
         echo 'git@example: Permission denied (publickey).' >&2\nexit 255\n",
        session.display()
    );
    std::fs::write(&ssh, script).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    repo.git(&["config", "core.sshCommand", ssh.to_str().unwrap()]);
    repo.git(&[
        "remote",
        "set-url",
        "origin",
        "ssh://git@example.invalid/x.git",
    ]);
    let (runner, got) = runner(&repo);
    let want = Want::Remote {
        remote: "origin".into(),
        set_upstream: true,
    };
    let Ok(Planned::Ready(push)) = plan(&runner, &got, want, PushSwitches::default()) else {
        panic!("no plan");
    };
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Push {
        push,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert!(
        matches!(&end, RunEnd::Failed { said, .. } if said.contains("credential helper")),
        "{end:?} {output}"
    );
    // No terminal: git leads a session of its own, not only a group.
    let leader = std::fs::read_to_string(&session).unwrap();
    assert!(leader.trim().contains('s'), "{leader:?}");
}

#[test]
fn a_remote_named_like_an_option_is_still_the_remote() {
    let (repo, bare) = with_remote("run-push-dash");
    repo.git(&["config", "remote.-x.url", &bare]);
    let (runner, got) = runner(&repo);
    let want = Want::Remote {
        remote: "-x".into(),
        set_upstream: false,
    };
    let Ok(Planned::Ready(push)) = plan(&runner, &got, want, PushSwitches::default()) else {
        panic!("no plan");
    };
    assert!(runner.ask(RunRequest::Remote(RemoteRun::Push {
        push,
        pass: Vec::new(),
    })));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(
        output.contains("-- -x refs/heads/main:refs/heads/main"),
        "{output}"
    );
    let pushed = String::from_utf8(repo.git(&["--git-dir", &bare, "log", "-1", "--format=%s"]));
    assert_eq!(pushed.unwrap().trim(), "first");
}

fn pull(how: PullHow, from: Source) -> RunRequest {
    RunRequest::Remote(RemoteRun::Pull {
        how,
        from,
        pass: Vec::new(),
    })
}

/// A clone of `bare` beside `repo` that commits `file` as `subject` on `branch` and pushes it
/// there.
fn commit_there(repo: &Repo, bare: &str, (branch, file, subject): (&str, &str, &str)) {
    let other = crate::git::for_git(&repo.dir.join(format!("other-{subject}")));
    let other = other.to_str().unwrap();
    repo.git(&["clone", "-q", bare, other]);
    repo.git(&["-C", other, "checkout", "-q", "-B", branch]);
    std::fs::write(std::path::Path::new(other).join(file), "x\n").unwrap();
    repo.git(&["-C", other, "add", file]);
    repo.git(&["-C", other, "commit", "-q", "-m", subject]);
    repo.git(&["-C", other, "push", "-q", "origin", branch]);
}

#[test]
fn a_pull_from_the_push_target_takes_where_p_pushes() {
    let (repo, bare) = with_remote("run-pull-push-remote");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    // A second remote, the push remote, a commit ahead of the upstream.
    let fork = crate::git::for_git(&repo.dir.join("fork.git"));
    let fork = fork.to_str().unwrap().to_owned();
    repo.git(&["clone", "-q", "--bare", &bare, &fork]);
    repo.git(&["remote", "add", "fork", &fork]);
    commit_there(&repo, &fork, ("main", "b.txt", "forked"));
    repo.git(&["config", "remote.pushDefault", "fork"]);
    let (runner, got) = runner(&repo);
    // `P p` would push to fork/main: `F p` pulls from there, not from the upstream.
    let none = PushSwitches::default();
    let Ok(Planned::Ready(push)) = plan(&runner, &got, Want::PushRemote, none) else {
        panic!("no push target");
    };
    assert_eq!(push.destination(), "fork/main");
    assert!(runner.ask(pull(PullHow::FfOnly, Source::PushRemote)));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(
        output.contains("$ git pull --ff-only --no-rebase --progress -- fork refs/heads/main"),
        "{output}"
    );
    assert_eq!(subject(&repo), "forked");
    assert_eq!(text(&repo, &["config", "remote.pushDefault"]), "fork");
}

#[test]
fn with_no_push_target_a_pull_from_it_is_refused_and_sets_nothing() {
    let (repo, _) = with_remote("run-pull-no-push-remote");
    let before = text(&repo, &["config", "--list", "--local"]);
    let (runner, got) = runner(&repo);
    assert!(runner.ask(pull(PullHow::FfOnly, Source::PushRemote)));
    let (end, _, began) = until_end(&got);
    let RunEnd::Refused(why) = end else {
        panic!("not refused: {end:?}");
    };
    assert!(why.contains("branch.main.pushRemote"), "{why}");
    assert!(!began);
    assert_eq!(text(&repo, &["config", "--list", "--local"]), before);
}

#[test]
fn a_pull_from_elsewhere_lists_the_tracked_branches_and_pulls_the_one_named() {
    let (repo, bare) = with_remote("run-pull-elsewhere");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    commit_there(&repo, &bare, ("feature", "c.txt", "featured"));
    repo.git(&["fetch", "-q", "origin"]);
    let (runner, got) = runner(&repo);
    // The branch's own name first, then the others: only the ones the repository tracks.
    assert!(runner.ask(RunRequest::Remote(RemoteRun::PullSources)));
    let sources = loop {
        if let RunReport::Sources(sources) = got.recv_timeout(Duration::from_secs(30)).unwrap() {
            break sources;
        }
    };
    let want: Vec<String> = vec!["origin/main".into(), "origin/feature".into()];
    assert_eq!(sources, Ok(want));
    // A remote that is not one, or a branch git would refuse, is refused before git runs.
    for answer in ["nowhere/feature", "origin/-f"] {
        assert!(runner.ask(pull(PullHow::FfOnly, Source::Branch(answer.into()))));
        let (end, _, began) = until_end(&got);
        assert!(matches!(end, RunEnd::Refused(_)), "{answer}: {end:?}");
        assert!(!began, "{answer}");
    }
    let from = Source::Branch("origin/feature".into());
    assert!(runner.ask(pull(PullHow::Merge, from)));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    let line = "$ git pull --no-rebase --ff --no-edit --progress -- origin refs/heads/feature";
    assert!(output.contains(line), "{output}");
    assert_eq!(subject(&repo), "featured");
}

#[test]
fn a_remote_named_like_an_option_is_not_pulled_from() {
    // `git pull` hands the remote to `git fetch` with no `--`: `-x` would be a switch there.
    let (repo, bare) = with_remote("run-pull-dash");
    repo.git(&["config", "remote.-x.url", &bare]);
    repo.git(&[
        "config",
        "remote.-x.fetch",
        "+refs/heads/*:refs/remotes/-x/*",
    ]);
    repo.git(&["config", "remote.pushDefault", "-x"]);
    let (runner, got) = runner(&repo);
    for from in [Source::Branch("-x/main".into()), Source::PushRemote] {
        assert!(runner.ask(pull(PullHow::FfOnly, from.clone())));
        let (end, _, began) = until_end(&got);
        let RunEnd::Refused(why) = end else {
            panic!("{from:?} not refused: {end:?}");
        };
        assert!(why.contains("as an option"), "{why}");
        assert!(!began, "{from:?}");
    }
}

#[test]
fn a_pull_s_log_line_leaves_out_the_address_s_user_and_password() {
    let (repo, bare) = with_remote("run-pull-address");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    // A push target given as an address with a user and password; nothing listens there.
    repo.git(&[
        "config",
        "remote.pushDefault",
        "https://me:secret@127.0.0.1:9/r.git",
    ]);
    let _ = bare;
    let (runner, got) = runner(&repo);
    assert!(runner.ask(pull(PullHow::FfOnly, Source::PushRemote)));
    let (end, output, began) = until_end(&got);
    assert!(began, "{end:?}");
    assert!(
        output.contains("-- https://127.0.0.1:9/r.git refs/heads/main"),
        "{output}"
    );
    assert!(!output.contains("secret"), "{output}");
}
