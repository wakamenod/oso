//! A repository's `gh` thread: which reads are answered, the repository a remote names, and
//! its runs against a stand-in `gh` that writes what it was asked.
//!
//! Must not depend on: the network or a real `gh`; a script answers in its place.

use super::{PrRequest, latest};
use crate::git::GhRepo;

#[test]
fn of_each_read_only_the_last_asked_is_answered() {
    let batch = vec![
        PrRequest::Head { generation: 1 },
        PrRequest::View {
            generation: 2,
            number: None,
        },
        PrRequest::Head { generation: 3 },
        PrRequest::Address,
        PrRequest::View {
            generation: 4,
            number: Some(9),
        },
        PrRequest::Address,
    ];
    let kept: Vec<String> = latest(batch).iter().map(|r| format!("{r:?}")).collect();
    assert_eq!(kept.len(), 4, "{kept:?}");
    assert!(kept[1].contains("Address"), "{kept:?}");
    assert!(
        kept[0].contains("Head") && kept[0].contains('3'),
        "{kept:?}"
    );
    assert!(
        kept[2].contains("View") && kept[2].contains('9'),
        "{kept:?}"
    );
    assert!(kept[3].contains("Address"), "{kept:?}");
}

#[test]
fn a_repository_s_parts() {
    let repo = GhRepo::from_url("https://github.com/o/r.git", None).unwrap();
    assert_eq!(repo.parts(), ("github.com", "o", "r"));
    assert_eq!(repo.pull_address(3), "https://github.com/o/r/pull/3");
}

// `test` again, as this file is a test module only through `work.rs`: the architecture test
// sees each file alone, and lets a `static`, as `FEATURE`, be only in a test item (ADR 0038).
#[cfg(all(test, unix))]
mod with_gh {
    use std::fs;
    use std::path::PathBuf;

    use oso_platform::process::Executable;

    use super::super::{Found, head, view};
    use crate::git::PullTarget;
    use crate::git::{Gh, Git, TrustedRoot};
    use crate::review::tests::{Repo as Scratch, SH_CAT, StandIns, Template};

    /// A repository on `main` whose `origin` is on github.com, and a `gh` that logs each run's
    /// arguments and answers from files named for the command it was given.
    struct Bench {
        repo: Scratch,
        hooks: PathBuf,
        answers: PathBuf,
        stand_ins: StandIns,
    }

    impl Bench {
        fn new(name: &str) -> Self {
            let repo = Scratch::new(name);
            on_github(&repo);
            Bench::on(repo)
        }

        fn on(repo: Scratch) -> Self {
            let hooks = repo.dir.join("hooks");
            let answers = repo.dir.join("answers");
            for path in [&hooks, &answers] {
                fs::create_dir(path).unwrap();
            }
            Self {
                repo,
                hooks,
                answers,
                stand_ins: StandIns::hold(),
            }
        }

        /// `gh pr view`, `gh pr checks`, `gh api` and `gh pr list` write `NAME.json` and exit
        /// with `NAME.code`, saying `NAME.err`.
        fn answer(&self, name: &str, json: &str, code: u8, err: &str) {
            fs::write(self.answers.join(format!("{name}.json")), json).unwrap();
            fs::write(self.answers.join(format!("{name}.code")), code.to_string()).unwrap();
            fs::write(self.answers.join(format!("{name}.err")), err).unwrap();
        }

        fn found(&self) -> Found {
            let script = self.answers.join("gh");
            if !script.exists() {
                let text = format!(
                    "#!/bin/sh\n{SH_CAT}a=\"${{0%/*}}\"\nprintf '%s\\n' \"$*\" >> \"$a/asked\"\n\
                     name=\"$1-$2\"\nout < \"$a/$name.json\"\nout < \"$a/$name.err\" >&2\n\
                     code=1; read -r code < \"$a/$name.code\"; exit \"$code\"\n"
                );
                self.stand_ins.link("vcs-pr-gh", &text, &script);
            }
            Found {
                git: Git::new(&self.repo.root, &self.hooks).unwrap(),
                gh: Gh::at(Executable::absolute(script).unwrap()),
                cwd: self.hooks.clone(),
                root: TrustedRoot::for_tests(self.repo.root.clone()),
            }
        }

        fn asked(&self) -> String {
            fs::read_to_string(self.answers.join("asked")).unwrap_or_default()
        }
    }

    /// Names `origin` on github.com in `repo`, as `git remote add` would.
    fn on_github(repo: &Scratch) {
        repo.configure(
            "[remote \"origin\"]\n\turl = https://github.com/o/r.git\n\
             \tfetch = +refs/heads/*:refs/remotes/origin/*\n",
        );
    }

    fn repo(found: &Found) -> PullTarget {
        PullTarget::of(&found.git).unwrap()
    }

    const HEAD: &str = r#"{"number":12,"title":"Add x","state":"OPEN","isDraft":false,
    "reviewDecision":"","url":"https://github.com/o/r/pull/12","headRefOid":"abc",
    "statusCheckRollup":[],"author":{"login":"ann"},"baseRefName":"main",
    "headRefName":"main","body":"","comments":[]}"#;

    #[test]
    fn a_branch_named_as_a_number_gets_no_other_branch_s_pull_request() {
        let bench = Bench::new("pr-number-branch");
        bench.repo.git(&["checkout", "-q", "-b", "42"]);
        // `gh pr view 42` answers pull request #42, whose head is `main`.
        bench.answer("pr-view", HEAD, 0, "");
        let found = bench.found();
        assert_eq!(head(&found, &repo(&found)), Ok(None));
        let refused = view(&found, &repo(&found), None).err().unwrap_or_default();
        assert!(refused.contains("42 has no pull request"), "{refused}");
    }

    #[test]
    fn the_branch_s_pull_request_is_asked_of_its_remote_s_repository_outside_it() {
        let bench = Bench::new("pr-head");
        bench.answer("pr-view", HEAD, 0, "");
        let found = bench.found();
        let head = head(&found, &repo(&found)).unwrap().unwrap();
        assert_eq!(head.number, 12);
        let asked = bench.asked();
        assert!(
            asked.starts_with("pr view main --repo github.com/o/r --json "),
            "{asked}"
        );
    }

    #[test]
    fn a_branch_with_no_pull_request_has_none() {
        let bench = Bench::new("pr-none");
        bench.answer(
            "pr-view",
            "",
            1,
            "no pull requests found for branch \"main\"",
        );
        let found = bench.found();
        assert_eq!(head(&found, &repo(&found)), Ok(None));
        let refused = view(&found, &repo(&found), None).err().unwrap_or_default();
        assert!(refused.contains("main has no pull request"), "{refused}");
    }

    #[test]
    fn a_pull_request_reads_its_checks_pending_and_its_threads_by_variables() {
        let bench = Bench::new("pr-view");
        bench.answer("pr-view", HEAD, 0, "");
        let checks = r#"[{"name":"build","bucket":"pending","workflow":"CI","link":"https://x"}]"#;
        bench.answer("pr-checks", checks, 8, "");
        let threads = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"totalCount":0,"nodes":[]}}}}}"#;
        bench.answer("api-graphql", threads, 0, "");
        let found = bench.found();
        let laid = view(&found, &repo(&found), Some(12)).unwrap();
        let text = laid.text.text().to_string();
        assert!(text.contains("● build"), "{text}");
        let asked = bench.asked();
        assert!(
            asked.contains("pr view 12 --repo github.com/o/r"),
            "{asked}"
        );
        assert!(
            asked.contains("api graphql --hostname github.com -f query="),
            "{asked}"
        );
        assert!(
            asked.contains("-f owner=o -f name=r -F number=12"),
            "{asked}"
        );
    }

    #[test]
    fn a_remote_off_github_asks_gh_nothing() {
        let bench = Bench::new("pr-elsewhere");
        bench.repo.git(&[
            "remote",
            "set-url",
            "origin",
            "https://evil.example/o/r.git",
        ]);
        let found = bench.found();
        let refused = PullTarget::of(&found.git).err().unwrap_or_default();
        assert!(refused.contains("not on github.com"), "{refused}");
        assert_eq!(bench.asked(), "");
    }

    /// A bench on a branch `feature` with one commit past `main`, which `origin/main` names, its
    /// upstream: a copy of [`FEATURE`].
    fn feature_on_main(name: &str) -> Bench {
        let bench = Bench::on(FEATURE.copy(name));
        bench.answer(
            "repo-view",
            r#"{"defaultBranchRef":{"name":"main"}}"#,
            0,
            "",
        );
        bench
    }

    /// What [`feature_on_main`] copies.
    static FEATURE: Template = Template::new("pr-feature", |name| {
        let repo = Scratch::new(name);
        on_github(&repo);
        repo.git(&["commit", "-q", "--allow-empty", "-m", "first"]);
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.git(&["checkout", "-q", "-b", "feature", "--track", "origin/main"]);
        repo.git(&["commit", "-q", "--allow-empty", "-m", "Add feature"]);
        repo
    });

    #[test]
    fn a_branch_tracking_main_is_pushed_to_its_own_name_not_to_main() {
        let bench = feature_on_main("pr-draft-own-name");
        let found = bench.found();
        let drafted = super::super::create::draft(&found, &repo(&found), None).unwrap();
        assert_eq!(
            (drafted.base.as_str(), drafted.branch.as_str()),
            ("main", "feature")
        );
        // origin has no feature: it is pushed there, its upstream (origin/main) kept.
        assert!(drafted.push_first && !drafted.set_upstream);
        assert!(
            drafted.text.starts_with("Add feature\n"),
            "{}",
            drafted.text
        );
        bench
            .repo
            .git(&["update-ref", "refs/remotes/origin/feature", "HEAD"]);
        let drafted = super::super::create::draft(&found, &repo(&found), None).unwrap();
        assert!(!drafted.push_first, "the remote's feature has it");
    }

    #[test]
    fn a_branch_is_not_its_own_base() {
        let bench = feature_on_main("pr-draft-own-base");
        let found = bench.found();
        let refused = super::super::create::draft(&found, &repo(&found), Some("feature"));
        assert!(refused.unwrap_err().contains("its own base"));
        let refused = super::super::create::draft(&found, &repo(&found), Some("-x"));
        assert!(refused.unwrap_err().contains("Not a branch name"));
    }

    #[cfg(unix)]
    #[test]
    fn a_template_in_a_linked_directory_is_not_read_and_one_beside_is() {
        let bench = feature_on_main("pr-draft-template");
        let outside = bench.repo.dir.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(
            outside.join("PULL_REQUEST_TEMPLATE.md"),
            "## From outside\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, bench.repo.root.join(".github")).unwrap();
        let found = bench.found();
        let drafted = super::super::create::draft(&found, &repo(&found), None).unwrap();
        assert!(!drafted.text.contains("From outside"), "{}", drafted.text);
        fs::create_dir(bench.repo.root.join("docs")).unwrap();
        fs::write(
            bench.repo.root.join("docs/pull_request_template.md"),
            "## Checklist\n",
        )
        .unwrap();
        let drafted = super::super::create::draft(&found, &repo(&found), None).unwrap();
        assert!(
            drafted.text.ends_with("\n## Checklist\n"),
            "{}",
            drafted.text
        );
    }

    #[test]
    fn a_merge_is_of_the_branch_s_open_pull_request() {
        let bench = feature_on_main("pr-merge-target");
        let id = "b".repeat(40);
        let merge = format!(
            r#"{{"number":7,"state":"OPEN","baseRefName":"main","headRefOid":"{id}","headRefName":"feature"}}"#
        );
        bench.answer("pr-view", &merge, 0, "");
        let found = bench.found();
        let target = super::super::create::merge_target(&found, &repo(&found)).unwrap();
        assert_eq!(
            (target.number, target.head_commit.as_str()),
            (7, id.as_str())
        );
        bench.answer("pr-view", &merge.replace("OPEN", "MERGED"), 0, "");
        let refused = super::super::create::merge_target(&found, &repo(&found)).unwrap_err();
        assert!(refused.contains("not open"), "{refused}");
        bench.answer("pr-view", &merge.replace("\"feature\"", "\"other\""), 0, "");
        let refused = super::super::create::merge_target(&found, &repo(&found)).unwrap_err();
        assert!(refused.contains("has no pull request"), "{refused}");
    }

    /// Pull request #12 of `main` at `head`, a fork's if `fork`.
    fn pull_at(head: &str, fork: bool) -> String {
        format!(
            r#"{{"number":12,"url":"https://github.com/o/r/pull/12","baseRefName":"main",
            "headRefName":"main","headRefOid":"{head}","isCrossRepository":{fork}}}"#
        )
    }

    #[test]
    fn a_send_reads_eight_logs_at_most_and_finds_the_worktree_that_holds_the_head() {
        use crate::vcs::pr::send::Pick;
        let bench = Bench::new("pr-send");
        bench.repo.write("a.txt", b"a\n");
        bench.repo.commit("a");
        let head = String::from_utf8(bench.repo.git(&["rev-parse", "HEAD"])).unwrap();
        let head = head.trim();
        let checks: Vec<String> = (1..=9)
            .map(|n| {
                format!(
                    r#"{{"name":"job{n}","bucket":"fail","workflow":"CI",
                    "link":"https://github.com/o/r/actions/runs/7/job/{n}"}}"#
                )
            })
            .collect();
        bench.answer("pr-checks", &format!("[{}]", checks.join(",")), 0, "");
        bench.answer("api-user", r#"{"login":"me"}"#, 0, "");
        bench.answer("run-view", "error: broke\n", 0, "");
        let url = "https://github.com/o/r/pull/12";
        let send = |found: &Found| {
            super::super::send::send(found, &repo(found), (12, url), &Pick::Failing, 256 << 10)
        };
        bench.answer("pr-view", &pull_at(head, false), 0, "");
        let found = bench.found();
        let sent = send(&found).unwrap();
        assert_eq!(
            bench.asked().matches("run view 7").count(),
            8,
            "{}",
            bench.asked()
        );
        assert!(
            sent.message.text.contains("only the first 8"),
            "{}",
            sent.message.text
        );
        let root = std::fs::canonicalize(&bench.repo.root).unwrap();
        let worktree = sent
            .worktree
            .map(|path| std::fs::canonicalize(path).unwrap());
        assert_eq!(worktree, Some(root), "the root holds the head");
        // A fork's pull request has no worktree; nor has a head no worktree holds.
        bench.answer("pr-view", &pull_at(head, true), 0, "");
        assert_eq!(send(&found).unwrap().worktree, None);
        let elsewhere = "1111111111111111111111111111111111111111";
        bench.answer("pr-view", &pull_at(elsewhere, false), 0, "");
        assert_eq!(send(&found).unwrap().worktree, None);
        // Pushed under another name, it goes where its branch made it, not to the main checkout.
        let tree = bench.repo.dir.join("fix");
        let text = tree.to_str().unwrap();
        (bench.repo).git(&["worktree", "add", "-q", "-b", "fix", text]);
        std::fs::write(tree.join("b.txt"), "b").unwrap();
        bench.repo.git(&["-C", text, "add", "b.txt"]);
        bench.repo.git(&["-C", text, "commit", "-q", "-m", "b"]);
        let fix = String::from_utf8(bench.repo.git(&["-C", text, "rev-parse", "HEAD"])).unwrap();
        let renamed = pull_at(fix.trim(), false)
            .replace(r#""headRefName":"main""#, r#""headRefName":"pushed""#);
        bench.answer("pr-view", &renamed, 0, "");
        let worktree = send(&found).unwrap().worktree.expect("a worktree");
        assert_eq!(
            std::fs::canonicalize(worktree).unwrap(),
            std::fs::canonicalize(&tree).unwrap()
        );
        // An answer of another repository's pull request is refused.
        let other = pull_at(head, false).replace("o/r/pull", "x/y/pull");
        bench.answer("pr-view", &other, 0, "");
        assert!(send(&found).unwrap_err().contains("another repository"));
    }
}
