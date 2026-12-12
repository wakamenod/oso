//! Pushes, pulls and fetches on the repository's run thread (ADR 0127, step 2): where a push
//! goes, read from git's own configuration as the person asked, and the runs themselves.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; this runs on the repository's
//! run thread and waits for git.
//!
//! - `p` follows `@{push}` and `u` the upstream, as `for-each-ref` names them; with none, the
//!   UI is given the remotes to pick from, and nothing is written to the configuration but
//!   what `--set-upstream` sets for `u` (Q4).
//! - A remote named in a prompt must be one `git remote` lists; a branch must pass
//!   [`remote::check_branch`].
//! - A forced push carries the tip of the local ref that tracks where it goes, read here, as
//!   its lease, and the commits that tip holds and `HEAD` does not, for the question.
//! - Each run gets the repository's own hooks (`pre-push`, `post-merge`, the reference
//!   transaction's), the proxies and no controlling terminal ([`Git::for_remote`]).
//! - A pull fast-forwards only, unless the menu's `-r` rebases or `-m` merges (step 3a); one
//!   that stops on a conflict says so, and the status shows it stopped.
//! - A pull from the push target (`F p`, ADR 0225) goes where `p` pushes: `@{push}`, or the
//!   branch's own name on the push remote git names, as [`plan`] reads them; with none, it is
//!   refused and nothing is written to the configuration. One from elsewhere (`F e`) takes
//!   `REMOTE/BRANCH` as `e` does. Each names its remote and ref after `--`.

use std::collections::HashSet;
use std::ffi::OsStr;

use oso_core::editor::{FetchFrom, PullHow, PushSwitches, row_text};

use super::sequence::stopped_now;
use super::stream::{ended_as, stream};
use super::{RunEnd, RunReport, Watch};
use crate::git::{Git, MAX_SHORT, trim_line};
use crate::vcs::remote::{
    self, MAX_DROPPED, Push, Tracking, check_branch, fetch_title, pull_source, pull_title,
    pull_title_from, shown_remote, split_target,
};
use crate::vcs::sequence;

/// The most remotes, or remote branches, a prompt is given: the most a completion opens with on
/// the UI thread before its list is built on the worker (`complete::WORKER_PAST`).
pub(super) const MAX_LISTED: usize = 5000;
/// The most bytes of a list of remotes or remote branches read.
const MAX_LIST: usize = 1024 * 1024;
/// The most characters of a dropped commit's subject a question names.
const MAX_SUBJECT: usize = 60;

/// What a remote's request asks for, with the names `pass` passes on to the hooks of a run.
pub(crate) enum RemoteRun {
    /// Find where the push `want` asks for goes, with `switches`.
    Plan { want: Want, switches: PushSwitches },
    /// List the remote branches a pull's `e` picks from (ADR 0225).
    PullSources,
    /// Run `push`, planned.
    Push { push: Push, pass: Vec<String> },
    /// Pull from `from` as `how` says.
    Pull {
        how: PullHow,
        from: Source,
        pass: Vec<String>,
    },
    /// Fetch from `from`, pruning.
    Fetch { from: FetchFrom, pass: Vec<String> },
}

/// What a remote's `request` comes to: a push's plan, or how its run ended.
pub(super) fn answer(
    found: Result<Git, String>,
    request: RemoteRun,
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunReport {
    let git = match found {
        Ok(git) => git,
        // A plan or a list says why there is none; a run did not start.
        Err(why) => {
            return match request {
                RemoteRun::Plan { .. } => RunReport::Planned(Err(why)),
                RemoteRun::PullSources => RunReport::Sources(Err(why)),
                _ => RunReport::Ended(RunEnd::Refused(why)),
            };
        }
    };
    let git = &git;
    let claimed = match request {
        RemoteRun::Plan { want, switches } => {
            return RunReport::Planned(plan(git, want, switches));
        }
        RemoteRun::PullSources => return RunReport::Sources(pull_sources(git)),
        run => watch.slot.claim(git).map(|claim| (claim, run)),
    };
    // Held until the run ended.
    let (_claim, request) = match claimed {
        Ok(claimed) => claimed,
        Err(why) => return RunReport::Ended(RunEnd::Refused(why)),
    };
    let end = match request {
        RemoteRun::Plan { .. } | RemoteRun::PullSources => RunEnd::Refused("Not a run".to_owned()),
        RemoteRun::Push {
            push: planned,
            pass,
        } => push(git, &planned, &pass, watch, send),
        RemoteRun::Pull { how, from, pass } => pull(git, (how, &from), &pass, watch, send),
        RemoteRun::Fetch { from, pass } => fetch(git, from, &pass, watch, send),
    };
    super::ended(watch, end)
}

/// Where a push was asked to go (a pull's `e` lists its own, [`pull_sources`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Want {
    PushRemote,
    Upstream,
    /// The remote branches to pick from, for `e`.
    Elsewhere,
    /// The branch's own name on `remote`, picked in a prompt; set as the upstream if
    /// `set_upstream`.
    Remote {
        remote: String,
        set_upstream: bool,
    },
    /// `REMOTE/BRANCH`, typed or picked in a prompt.
    Branch(String),
}

/// Where a pull comes from (ADR 0225).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The upstream, as git's own `pull` finds it (`u`).
    Upstream,
    /// Where `p` pushes (`p`).
    PushRemote,
    /// `REMOTE/BRANCH`, typed or picked in a prompt (`e`).
    Branch(String),
}

/// What planning a push found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Planned {
    Ready(Push),
    /// No target is set: the remotes to pick from, and whether the one picked becomes the
    /// upstream.
    Remote {
        remotes: Vec<String>,
        set_upstream: bool,
    },
    /// The remote branches to pick from, each `REMOTE/BRANCH`, the branch's own name on each
    /// remote first.
    Branch {
        targets: Vec<String>,
    },
}

/// Plans the push `want` asks for with `switches`, or says why there is none.
pub(super) fn plan(git: &Git, want: Want, switches: PushSwitches) -> Result<Planned, String> {
    let branch = current_branch(git)?;
    let refs = format!("refs/heads/{branch}");
    let tracking = tracking(git, &branch);
    let own = |remote: &str| {
        (
            refs.clone(),
            Some(format!("refs/remotes/{remote}/{branch}")),
        )
    };
    let (remote, (there, track), set_upstream) = match want {
        Want::PushRemote | Want::Upstream => {
            let set_upstream = want == Want::Upstream;
            let place = if set_upstream {
                tracking.upstream.map(|end| end.place(&branch))
            } else {
                tracking.push_place(&branch)
            };
            let Some((remote, there, track)) = place else {
                let remotes = remotes(git)?;
                if remotes.is_empty() {
                    return Err("The repository has no remote: git remote add makes one".into());
                }
                return Ok(Planned::Remote {
                    remotes,
                    set_upstream,
                });
            };
            (remote, (there, track), false)
        }
        Want::Elsewhere => return targets(git, &branch).map(|targets| Planned::Branch { targets }),
        Want::Remote {
            remote,
            set_upstream,
        } => {
            if !remotes(git)?.contains(&remote) {
                return Err(format!("No remote here is named {}", row_text(&remote)));
            }
            let own = own(&remote);
            (remote, own, set_upstream)
        }
        Want::Branch(answer) => {
            let remotes = remotes(git)?;
            let (remote, name) = split_target(answer.trim(), &remotes)?;
            let track = Some(format!("refs/remotes/{remote}/{name}"));
            (
                remote.to_owned(),
                (format!("refs/heads/{name}"), track),
                false,
            )
        }
    };
    let head = tip_of(git, &refs).ok_or_else(|| format!("{branch} has no commit to push"))?;
    let mut push = Push {
        head,
        branch,
        remote,
        there,
        set_upstream,
        switches,
        lease: None,
        dropped: None,
    };
    if switches.force_with_lease {
        let tip = track.as_deref().and_then(|track| tip_of(git, track));
        // With no tip seen, the lease says the remote holds none: nothing there is dropped.
        push.dropped = match &tip {
            Some(tip) => dropped(git, &[&format!("HEAD..{tip}")]),
            None => Some((Vec::new(), 0)),
        };
        push.lease = Some(tip.unwrap_or_default());
    }
    Ok(Planned::Ready(push))
}

/// Runs `push` with the names `pass` passes on to its hooks. A forced one is refused if the
/// branch moved since it was planned, as its question named what it would drop then.
pub(super) fn push(
    git: &Git,
    push: &Push,
    pass: &[String],
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunEnd {
    let now = tip_of(git, &format!("refs/heads/{}", push.branch));
    if push.switches.force_with_lease && now.as_deref() != Some(push.head.as_str()) {
        return RunEnd::Refused(format!(
            "{} moved since the question: P -f asks again",
            push.branch
        ));
    }
    run(
        &git.for_remote(pass),
        &push.args(),
        &push.title(),
        watch,
        send,
        None,
    )
}

/// Pulls from `from` as `how` says, with the names `pass` passes on to its hooks.
pub(super) fn pull(
    git: &Git,
    (how, from): (PullHow, &Source),
    pass: &[String],
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunEnd {
    let branch = match current_branch(git) {
        Ok(branch) => branch,
        Err(why) => return RunEnd::Refused(why),
    };
    let (remote, there) = match pull_end(git, &branch, from) {
        Ok(end) => end,
        Err(why) => return RunEnd::Refused(why),
    };
    // Each says how in whole, so that neither `pull.rebase` nor `pull.ff` changes it:
    // `--no-rebase` keeps a fast-forward from rebasing, an explicit `--rebase` is never
    // interactive, and `--ff` merges where `pull.ff=only` would refuse.
    let words: &[&str] = match how {
        PullHow::FfOnly => &["pull", "--ff-only", "--no-rebase", "--progress"],
        PullHow::Rebase => &["pull", "--rebase", "--progress"],
        PullHow::Merge => &["pull", "--no-rebase", "--ff", "--no-edit", "--progress"],
    };
    let mut words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let title = match (remote, there) {
        (Some(remote), Some(there)) => {
            let title = pull_title_from(how, &pull_source(&remote, &there));
            // After `--`, so that neither is read as an option; the ref in full, so that it is
            // not read as a pattern or a tag.
            words.extend(["--".to_owned(), remote, there]);
            title
        }
        _ => pull_title(how).to_owned(),
    };
    // A rebase or a merge may stop: the read after it is a read's, with the plain git.
    let reads = (how != PullHow::FfOnly).then_some(git);
    run(&git.for_remote(pass), &words, &title, watch, send, reads)
}

/// The remote and the ref there that `branch` pulls from `from`, nothing for the upstream,
/// which git's own `pull` finds; or why there is none.
fn pull_end(
    git: &Git,
    branch: &str,
    from: &Source,
) -> Result<(Option<String>, Option<String>), String> {
    match from {
        Source::Upstream => match tracking(git, branch).upstream {
            Some(_) => Ok((None, None)),
            None => Err(format!("{branch} has no upstream: P u sets one")),
        },
        // As `plan` reads `p`'s target, so that `F p` pulls from where `P p` pushes.
        Source::PushRemote => match tracking(git, branch).push_place(branch) {
            Some((remote, there, _)) => Ok((Some(pullable(remote)?), Some(there))),
            None => Err(no_push_target(branch)),
        },
        Source::Branch(answer) => {
            let remotes = remotes(git)?;
            let (remote, name) = split_target(answer.trim(), &remotes)?;
            let remote = pullable(remote.to_owned())?;
            Ok((Some(remote), Some(format!("refs/heads/{name}"))))
        }
    }
}

/// `remote`, unless it starts with `-`: `git pull` hands it to `git fetch` with no `--` before
/// it, which would read it as an option, `--upload-pack=COMMAND` among them, though a push
/// takes it after its own `--`.
fn pullable(remote: String) -> Result<String, String> {
    if remote.starts_with('-') {
        return Err(format!(
            "git pull would read the remote {} as an option: pull from a shell",
            row_text(&shown_remote(&remote))
        ));
    }
    Ok(remote)
}

/// Why `branch` cannot pull from its push target: it has none, and oso sets none.
fn no_push_target(branch: &str) -> String {
    format!(
        "{branch} has no push target: git config branch.{branch}.pushRemote or \
         remote.pushDefault sets one; F e pulls from a branch named"
    )
}

/// Fetches from `from`, pruning, with the names `pass` passes on to its hooks.
pub(super) fn fetch(
    git: &Git,
    from: FetchFrom,
    pass: &[String],
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
) -> RunEnd {
    let mut words: Vec<String> = ["fetch", "--prune", "--progress"]
        .map(str::to_owned)
        .to_vec();
    match from {
        FetchFrom::All => words.push("--all".into()),
        FetchFrom::Upstream => {
            let branch = match current_branch(git) {
                Ok(branch) => branch,
                Err(why) => return RunEnd::Refused(why),
            };
            let Some(upstream) = tracking(git, &branch).upstream else {
                return RunEnd::Refused(format!(
                    "{branch} has no upstream: f a fetches every remote"
                ));
            };
            words.extend(["--".to_owned(), upstream.remote]);
        }
    }
    run(
        &git.for_remote(pass),
        &words,
        fetch_title(from),
        watch,
        send,
        None,
    )
}

/// Runs a remote's `words`, called `title`, to its end; one that may leave a rebase or a merge
/// stopped is given `reads`, the plain git, to tell after a failure, which then names it.
fn run(
    git: &Git,
    words: &[String],
    title: &str,
    watch: &Watch<'_>,
    send: &mut impl FnMut(RunReport) -> bool,
    reads: Option<&Git>,
) -> RunEnd {
    let streamed = match stream(git, words, None, watch, send, true) {
        Ok(streamed) => streamed,
        Err(why) => return RunEnd::Refused(why),
    };
    ended_as(streamed, title, |tail| match reads {
        Some(reads) => sequence::failed(title, tail, stopped_now(reads).is_some()),
        None => remote::failed(title, tail),
    })
}

/// The branch checked out, or why there is none to push or pull.
pub(super) fn current_branch(git: &Git) -> Result<String, String> {
    // Not `--short`, which a tag of the same name would make `heads/NAME`.
    let words = ["symbolic-ref", "--quiet", "HEAD"].map(OsStr::new);
    let detached = || "HEAD is detached: check out a branch first".to_owned();
    let out = git.run(&words, &[], MAX_SHORT).map_err(|_| detached())?;
    let full = std::str::from_utf8(trim_line(&out))
        .map_err(|_| "The branch's name is not UTF-8: use a shell".to_owned())?;
    let branch = full
        .strip_prefix("refs/heads/")
        .ok_or_else(detached)?
        .to_owned();
    check_branch(&branch)?;
    Ok(branch)
}

/// Where `branch` pushes and pulls; nothing if git cannot say.
fn tracking(git: &Git, branch: &str) -> Tracking {
    let refs = format!("refs/heads/{branch}");
    let words = ["for-each-ref", remote::TRACKING_FORMAT, &refs];
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    git.run(&words, &[], MAX_SHORT)
        .map(|out| Tracking::parse(&out))
        .unwrap_or_default()
}

/// The remotes `git remote` lists, at most [`MAX_LISTED`], each a name with no control
/// character.
pub(super) fn remotes(git: &Git) -> Result<Vec<String>, String> {
    let out = git
        .run(&[OsStr::new("remote")], &[], MAX_LIST)
        .map_err(|e| e.to_string())?;
    Ok(listed(&out, |_| true))
}

/// What `e` picks from: `REMOTE/BRANCH` for `branch` on each remote, then each remote branch
/// the repository tracks, but `HEAD`s.
fn targets(git: &Git, branch: &str) -> Result<Vec<String>, String> {
    let (remotes, out) = tracked_branches(git)?;
    let mut targets: Vec<String> = (remotes.iter())
        .map(|remote| format!("{remote}/{branch}"))
        .collect();
    let own = targets.len();
    for tracked in listed(&out, |name| !name.ends_with("/HEAD")) {
        // `for-each-ref` lists each name once: only the branch's own names may come again.
        if !targets[..own].contains(&tracked) && targets.len() < MAX_LISTED {
            targets.push(tracked);
        }
    }
    Ok(targets)
}

/// What a pull's `e` picks from (ADR 0225): each remote branch the repository tracks, but
/// `HEAD`s, the branch checked out's own name on each remote first, at most [`MAX_LISTED`].
pub(super) fn pull_sources(git: &Git) -> Result<Vec<String>, String> {
    let branch = current_branch(git)?;
    let (remotes, out) = tracked_branches(git)?;
    let own: HashSet<String> = (remotes.iter())
        .map(|remote| format!("{remote}/{branch}"))
        .collect();
    // In the order `for-each-ref` sorts them, the branch's own names first, cut only after, so
    // that none of them is lost past the cut.
    let (mut sources, others): (Vec<&str>, Vec<&str>) =
        lines(&out, |name| !name.ends_with("/HEAD")).partition(|name| own.contains(*name));
    sources.extend(others);
    Ok(sources
        .into_iter()
        .take(MAX_LISTED)
        .map(str::to_owned)
        .collect())
}

/// The remotes, refused when there are none, and what `for-each-ref` lists of the remote
/// branches the repository tracks, one `REMOTE/BRANCH` a line, at most [`MAX_LIST`] bytes.
fn tracked_branches(git: &Git) -> Result<(Vec<String>, Vec<u8>), String> {
    let remotes = remotes(git)?;
    if remotes.is_empty() {
        return Err("The repository has no remote: git remote add makes one".into());
    }
    let words = [
        "for-each-ref",
        "--format=%(refname:lstrip=2)",
        "refs/remotes",
    ]
    .map(OsStr::new);
    let out = git.run(&words, &[], MAX_LIST).unwrap_or_default();
    Ok((remotes, out))
}

/// The lines of `out` that are UTF-8 with no control character, that `keep` keeps, at most
/// [`MAX_LISTED`].
fn listed(out: &[u8], keep: impl Fn(&str) -> bool) -> Vec<String> {
    (lines(out, keep).take(MAX_LISTED))
        .map(str::to_owned)
        .collect()
}

/// The lines of `out` that are UTF-8 with no control character, that `keep` keeps.
fn lines(out: &[u8], keep: impl Fn(&str) -> bool) -> impl Iterator<Item = &str> {
    (out.split(|&byte| byte == b'\n'))
        .filter_map(|line| std::str::from_utf8(line).ok())
        .filter(move |line| !line.is_empty() && remote::plain(line) && keep(line))
}

/// The commit the local ref `track` is at, as hex, if it is one.
pub(super) fn tip_of(git: &Git, track: &str) -> Option<String> {
    let at = format!("{track}^{{commit}}");
    let words = ["rev-parse", "--verify", "--quiet", &at];
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let out = git.run(&words, &[], MAX_SHORT).ok()?;
    let id = std::str::from_utf8(trim_line(&out)).ok()?;
    (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| id.to_owned())
}

/// The commits the revisions `range` name (as `HEAD..TIP`, or a tip `--not` others): the first
/// [`MAX_DROPPED`], each `ID SUBJECT` escaped on one line, and how many in all; `None` if git
/// cannot say, which a question says rather than that nothing goes. With no more than it
/// names, the log's lines are the count, and the history is walked once.
pub(super) fn dropped(git: &Git, range: &[&str]) -> Option<(Vec<String>, usize)> {
    let most = format!("--max-count={}", MAX_DROPPED + 1);
    let mut words = vec![
        "log",
        "--no-show-signature",
        "--no-color",
        "--format=%h %s",
        &most,
    ];
    words.extend(range);
    words.push("--");
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let out = git.run(&words, &[], MAX_LIST).ok()?;
    let mut named: Vec<String> = (String::from_utf8_lossy(&out).lines())
        .filter(|line| !line.is_empty())
        .map(|line| row_text(&line.chars().take(MAX_SUBJECT).collect::<String>()))
        .collect();
    if named.len() <= MAX_DROPPED {
        let all = named.len();
        return Some((named, all));
    }
    named.truncate(MAX_DROPPED);
    let mut count = vec!["rev-list", "--count"];
    count.extend(range);
    count.push("--");
    let count: Vec<&OsStr> = count.iter().map(OsStr::new).collect();
    let all: usize = (git.run(&count, &[], MAX_SHORT).ok())
        .and_then(|out| std::str::from_utf8(trim_line(&out)).ok()?.parse().ok())?;
    Some((named, all))
}
