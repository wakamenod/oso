# 0256. One protected-file list, and a command match for `git commit`

- Status: Accepted, amended by 0289
- Date: 2026-12-09

## Context

A config audit on 2026-12-09 found two problems in how agents are guarded.

- **Several lists of protected files.** `AGENTS.md` named some files,
  `.claude/hooks/gated-paths.sh` gated a different set, and the orchestrator
  of a space also held back `crates/*/tests/` (e2e included), `packaging/`,
  all of `crates/oso/examples/perf/` and `AGENTS.md` itself, which neither
  named. An agent could not tell from the repo which files needed approval.
- **The pre-commit hook fired on text.** It matched `git.*commit` anywhere in
  a Bash command (ADR 0021: "The match is loose and errs toward extra
  runs"). An `echo`, a `grep` for the pattern, a `gh pr create --title` or a
  heredoc that only named a commit ran `just ci` and gitleaks, or was blocked
  as `git -C`. Agents worked around it by rewording commands.

## Decision

- **`AGENTS.md` holds the list.** Its "Protected files" section lists each
  group with its reason: `AGENTS.md` and `REVIEW.md`; `.claude/` except
  `.claude/worktrees/`; the Cargo files, `deny.toml` and `patches/`; the files
  that define the checks; `guardrails/`; `crates/*/tests/`;
  `crates/oso/examples/perf/`; `packaging/`. `gated-paths.sh` matches exactly
  that list, and says to keep the two in step. The edit hook judges a file in
  a worktree of the checkout by its path in that worktree.
- **The hook matches `git commit` as a command.** `.claude/hooks/git-commit.awk`
  splits the command into simple commands the way sh does, for quotes,
  backslashes, comments, heredoc bodies (data) and the separators
  `; & | ( )` and newline. It skips assignments and prefixes (`env`, `nice`,
  `timeout`, `command`, `exec`, `time`, `nohup`, `if`/`then`/`do`, `!`, `{`,
  redirections) and git's global options, and matches when git's subcommand
  is `commit`. For any other command but `echo` and `printf`, a word `git`
  followed by a word `commit` matches too, since the command may run its
  arguments (`sudo git commit`, `caffeinate -i git commit`).
  - It does not parse nested code. On `$(`, backticks, `<(`, a shell, `eval`
    or `xargs` as the command, a `$` in the command word, `env -S`, or an
    unclosed quote or heredoc, it falls back to the loose match over the
    whole text. Without `jq` the hook keeps the loose match.
  - A commit with `git -C`, `--git-dir`, `--work-tree`, `env -C`, or a `cd` or
    `pushd` in the same command is blocked, as `git -C` was: the checks run in
    the working directory.
  - `git-commit-test.sh` holds a table of commands that must and must not
    match. `just script-tests` runs it, so `just ci` and CI do.
- ADR 0048's rule stands: the hooks do not ask in auto mode.

## Changes to accepted ADRs

- **[ADR 0021](0021-development-tooling.md), "Commit checks":** "The match is
  loose and errs toward extra runs" holds only for nested code, as above. The
  hook also blocks `--git-dir`, `--work-tree`, `env -C` and a `cd` before the
  commit, besides `git -C <dir> commit`.
- **[ADR 0048](0048-permission-prompts-by-mode.md), "Decision":**
  "`.claude/hooks/gated-paths.sh` holds the one list of gated files" becomes:
  `AGENTS.md` holds the list for people, and `gated-paths.sh` enforces the
  same list.

## Consequences

- Text that names `git commit` runs no checks, and needs no rewording.
- More files prompt outside auto mode: the whole of `.claude/`, every crate's
  tests, all of `crates/oso/examples/perf/`, `packaging/`, `AGENTS.md` and
  `REVIEW.md`.
- A commit nested in a shell string or a command substitution still runs the
  checks only by the loose match, as before.
- Unchanged gaps: git aliases (`git ci`), and `git merge`, `cherry-pick`,
  `revert`, `rebase` and `am`, which also make commits. CI checks what they
  push.

## Alternatives considered

- **A full shell parser, recursing into `$(…)`, `bash -c` and `eval`:** more
  exact, but more parsing code in a security gate. The fallback covers these
  by failing closed.
- **A word-boundary regex:** cannot tell quoted text or heredoc bodies from
  commands, which is where the false matches came from.
