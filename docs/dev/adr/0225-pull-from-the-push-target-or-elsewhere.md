# 0225. Pulling from the push target or elsewhere

- Status: Accepted
- Date: 2026-12-04

## Context

[ADR 0127](0127-source-control-and-github.md)'s pull menu, `F` in a git status, has one head,
`u`, which pulls the upstream: fast-forward only, `- r` rebases and `- m` merges (step 3a). Its
step 2 put magit's other heads off: "the pull menu has `u` alone ... not magit's push-remote
heads". The push menu has all three: `p` pushes where git pushes (`@{push}`, the branch's own
name on the push remote when git names only a remote), `u` to the upstream, and `e` to a
`REMOTE/BRANCH` read in a prompt.

The author asked for magit's other two pull heads: `F p`, magit's `magit-pull-from-pushremote`,
and `F e`, magit's `magit-pull-branch`. magit's push remote is `branch.NAME.pushRemote`, else
`remote.pushDefault`, and with neither it offers to set one in a prompt. oso's `P p` reads git's
own `@{push}` instead (step 2, Q4), which `push.default` decides and which may be the upstream;
it never writes the configuration but for `P u`'s `--set-upstream`.

## Decision

The coordinator approved the plan on 2026-12-04.

- **`F p` (`git-pull-push-remote`)** pulls from where `P p` pushes, read on the run thread the
  same way: `for-each-ref`'s `%(push:remotename)` and `%(push:remoteref)`, the remote's ref read
  from the local ref that tracks it when git leaves it empty (`push.default=simple`), and the
  branch's own name there when neither says. `P p` and `F p` name the same place, by one reading
  of git's configuration, not magit's `pushRemote` alone.
- **With no push target, `F p` is refused**, naming the configuration that would give one: "main
  has no push target: git config branch.main.pushRemote or remote.pushDefault sets one; F e pulls
  from a branch named". It asks no remote and sets nothing, unlike `P p`, which asks for a remote
  to push this once, and unlike magit, which offers to set the push remote. oso writes git's
  configuration only where the person asked for it (`P u`).
- **`F e` (`git-pull-elsewhere`)** is planned on the run thread as `P e` is, for its list: the
  remote branches the repository tracks (`refs/remotes`, but `HEAD`s, at most 5,000), the
  branch's own name on each remote first where it is tracked. The prompt `Pull from
  (REMOTE/BRANCH): ` (`git-pull-from`) completes over them and takes one typed, as a branch not
  fetched yet; the remote must be one `git remote` lists and the branch must pass `P e`'s check.
  The prompt is held as a push's: its answer runs only for the status it was asked over, with the
  switches the menu had then, and a prompt closed without it is forgotten. A push's prompt does
  not take a pull's answer, nor the other way.
- **The run** is `git pull` with `u`'s words for each switch, then `-- REMOTE refs/heads/BRANCH`,
  the ref in full, so that it is not read as a pattern or a tag. `u` keeps naming nothing, as
  git's own `pull` finds the upstream.
- **A remote whose name starts with `-` is refused** for `p` and `e` before git runs, saying to
  pull from a shell: `git pull` hands the remote to `git fetch` with no `--` before it, so the
  `--` oso passes does not keep `-x`, or `--upload-pack=COMMAND`, from being read as an option
  there (seen with git 2.54). A push takes such a remote after its own `--` (step 2).
- **The log line** of every remote's run, a push's too, leaves out an address's user and
  password, as the echo area does: with `p`, a remote from git's configuration now shows in a
  pull's line.
- **The same rules as `u`:** refused while something is stopped, for a detached `HEAD`, outside
  a trusted project, and while another run or plan is under way in the repository; a dirty tree
  is git's to refuse; the run thread, the repository's hooks, no time limit, `$` for the output,
  `C-g` to stop. The log names the place, and the echo area too for `e` (`git pull --ff-only
  origin/feature`) and for a failure; while `p` runs, the echo area says `from the push target`,
  as the run thread finds the place only once it starts.
- **The menu** lists `p` "its push target", `u` "its upstream" and `e` "elsewhere", as the push
  menu does. Each head does not show the place it would use, as magit's does: a menu's notes see
  the editor, and where a branch pushes and pulls is read on the status's thread into the app's
  state, not the editor's.
- **Library items** (approved): `oso_core::editor::PullFrom` (`Upstream`, `PushRemote`,
  `Elsewhere`, `Named`) and `GitRequest::Pull::from`.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0127](0127-source-control-and-github.md), step 2, deviation (3): "The pull menu has `u`
  alone, and the fetch menu `u` and `a`, not magit's push-remote heads." What holds now: the pull
  menu has `p`, `u` and `e`; the fetch menu still has `u` and `a`.
- ADR 0127, step 2, "Pull and fetch": "`F u` runs `git pull --ff-only --no-rebase --progress`".
  `F p` and `F e` run the same words, with the remote and the ref after `--`.

## Consequences

- A branch whose push remote is a fork takes what was pushed there from another machine with
  `F p`, and any remote branch is pulled without leaving the status.
- With no push target, `F p` costs a `git config` in a shell, or `F e` once.
- The pull's prompt shares the push's waiting state, so one prompt, push or pull, waits per
  repository, as one run does.

## Alternatives considered

- **magit's push remote alone** (`branch.NAME.pushRemote`, else `remote.pushDefault`): `F p`
  and `P p` would name different places where `push.default` pushes to the upstream with no push
  remote set. Refused: the author asked that they name the same place.
- **Asking for a remote with no push target**, as `P p` does: a pull from the branch's own name
  on a remote picked once is `F e`'s, which completes it.
- **Offering to set the push remote**, as magit does: oso writes no configuration the person did
  not ask for.
- **Showing each head's place in the menu:** the editor would have to hold each status's
  tracking, for a note the status's head already shows (`Upstream:`, `Push:`).
