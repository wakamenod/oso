# 0289. The pre-commit hook checks what is committed

- Status: Accepted, amended by 0342
- Date: 2026-12-12

## Context

The pre-commit hook ([ADR 0021](0021-development-tooling.md)) runs `just ci` in the work tree,
before the Bash command that commits. A commit takes the index. The two differ whenever a change
is not staged, or a file is untracked: `git add a.rs && git commit` with a new module left
untracked passed the hook, and only the pull request's CI failed.

The hook cannot read the index the commit will take, as it runs before the command: in
`git add a.rs && git commit`, `a.rs` is not staged yet when the hook looks.

Building the staged tree elsewhere was measured on 2026-12-12, on a laptop shared with other
sessions (load 10 to 18). Today's hook took 514 s cold, 138 s with nothing to build and 238 s
after an edit to the `oso` crate.

- A fresh export of the index's tree each time, with the worktree's target directory: 391 s, as
  every workspace crate rebuilt, and 9.8 GB more in the target. It is also unsound. Cargo
  judges freshness by modification times and leaves the checkout's path out of a package's
  hash, so the two trees share build units. After one such build, `cargo check` in the work
  tree passed with an unstaged type error in `oso-core`.
- A lasting copy of the index's tree, updated with `git read-tree -m -u` so that only changed
  files get new times, and a target of its own: 210 s after the same edit, 510 s cold, and
  18 GB more per target (3.8 GB without incremental builds, at 402 s an edit). Worktree
  targets are already 15 to 50 GB each, and the disk had no room for one more each.

## Decision

The author chose on 2026-12-12, through the space's orchestrator, to make the work tree and the
index the same tree instead of building the index elsewhere. `just ci` keeps running in the work
tree, which is then exactly what is committed.

- **The commit runs alone.** `git-commit.awk` gives two more results, and the hook blocks on
  each with what to do:
  - `mixed`: the commit is not the only simple command of the Bash call (`git add a &&
    git commit`, `;`, `|`, a loop), or nested code may commit (the loose fallback of
    [ADR 0256](0256-one-protected-file-list-and-a-command-match-for-git-commit.md)). Staging
    goes in an earlier call.
  - `widened`: the commit takes more or less than the index: `-a`, `-i`, `-o`, `-p`,
    `--interactive`, `--pathspec-from-file`, a path, or a unique prefix of these long options;
    or a `GIT_*` variable set on it other than `GIT_EDITOR`, `GIT_AUTHOR_*` and
    `GIT_COMMITTER_*` (`GIT_INDEX_FILE`, `GIT_DIR`, ...).
  - One nested form is read as data: `"$(cat <<'EOF' ... EOF)"` inside double quotes, with a
    quoted delimiter, so nothing in its body expands. It is how agents write long messages.
  - A shell given a script file (`bash x.sh`) is no longer nested code: it is as opaque as any
    other program, a known gap already. With `-c`, `-s`, a here-string or no file, it still is.
- **The work tree equals the index.** Before `just ci`, the hook refuses the commit, listing
  the files, when:
  - `git diff` shows an unstaged change to a tracked file;
  - an index entry is assume-unchanged or skip-worktree, which `git diff` does not compare;
  - a file is untracked and not ignored. Only the repository's tracked `.gitignore` files can
    hide one: `.git/info/exclude` and the global excludes file are anyone's to write. Under a
    `.claude/` directory they count as well, as Claude Code keeps its state there.
  - Git runs with `core.fsmonitor=false`, `core.untrackedCache=false`,
    `core.ignoreStat=false`, `core.trustctime=true` and `core.checkStat=default`, so that no
    shortcut hides a change.
  The message says to stage what the commit needs, set the rest aside and run `git commit`
  alone.
- Without `jq` the hook cannot split the command, so it blocks any command the loose match
  finds.
- gitleaks still scans staged, unstaged and untracked changes, and the hook still asks about
  protected files outside auto mode. Nothing it runs writes the index, a ref or the work tree.
- `.claude/hooks/pre-commit-test.sh` runs the hook on a throwaway repository with `just` and
  `gitleaks` stubbed, and checks that it leaves the index, the refs and the work tree as they
  were. `just script-tests` runs it.

## Changes to accepted ADRs

- **[ADR 0021](0021-development-tooling.md), "Commit checks":** the hook also blocks a commit
  that is not alone in its command, takes more or less than the index, or whose work tree
  differs from the index. "Known gaps": "It checks the working tree as it is before the Bash
  command runs, so a command that both edits files and commits is checked on the old state"
  no longer holds for a commit, which now runs alone.
- **[ADR 0256](0256-one-protected-file-list-and-a-command-match-for-git-commit.md),
  "Decision":** the match prints `mixed` where the loose fallback printed `commit`, and a shell
  given a script file is not nested code.

## Consequences

- What `just ci` checks is what is committed, but for the gaps below.
- Agents stage in one Bash call and commit in the next. A commit with unrelated work in the
  tree needs that work set aside first.
- An untracked file hidden only by `.git/info/exclude` or the global excludes file, outside
  `.claude/`, blocks a commit until it is removed or ignored in a tracked `.gitignore`.
- No extra disk, lock or time: the hook runs as it did, with three quick git reads first.
- Gaps that remain:
  - something else changes the index or the work tree between the hook and the commit: a
    command left running in the background, or another session in the same checkout;
  - commits the match does not see (aliases, plumbing, `merge`, `cherry-pick`, `revert`,
    `rebase`, `am`, scripts), as before;
  - ignored files the build reads: `target/` holds what cargo reuses, so stale or forged
    artifacts there can pass a check, as before; `*.snap.new` and `*.pending-snap` only make
    `just test` fail;
  - what the build reads from outside the checkout: `~/.cargo/config.toml`, a
    `.cargo/config.toml` in a directory above it (the main checkout's, for a worktree inside
    it), and variables such as `RUSTFLAGS`.

## Alternatives considered

- **Build the index's tree in a copy, with the worktree's target:** unsound, slower and larger
  (Context).
- **Build it in a lasting copy with a target of its own:** sound and as fast as today after the
  first build, but 12 to 18 GB per checkout, or one copy shared by every worktree behind a lock,
  with a first build near the hook's 600 s timeout. It would also still need the commit to run
  alone.
- **A git `pre-commit` hook,** which sees the index the commit takes: ADR 0021 rejected git
  hooks, it would run for the author's own commits too, and an agent can skip it with
  `--no-verify`.
- **Emulate `-a` or paths on a copy of the index:** more parsing in a gate, for forms agents can
  replace with `git add`.
