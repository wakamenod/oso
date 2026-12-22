# 0342. A docs-only commit runs only the checks that read docs

- Status: Accepted (the author, 2026-12-23)
- Date: 2026-12-23

## Context

The pre-commit hook runs `just ci` before every commit
([ADR 0021](0021-development-tooling.md),
[ADR 0289](0289-the-pre-commit-hook-checks-what-is-committed.md)). That builds the workspace and
takes minutes, also when the commit changes only prose. Of all that `just ci` runs, one check
reads `docs/`: the architecture test for conflict markers
([ADR 0038](0038-architecture-guardrails.md)). `just markers` makes the same check without a
build, in about a second. No other Rust test and no script test was found to read a file under
`docs/`.

## Decision

When only documentation is staged, the hook runs `just ci-docs` in place of `just ci`. Its other
checks stay: the commit runs alone, the work tree equals the index, gitleaks scans, and
protected files are asked about.

- **Documentation** is a regular file under `docs/` that ends in `.md`, added or modified against
  `HEAD` in the index. Every staged entry must be one. A deletion, a rename, another mode, a
  symbolic link, a name with a character outside `[A-Za-z0-9._-]`, a part that starts with a dot
  or a dash, and a file whose name starts with `AGENTS`, `CLAUDE` or `SKILL` in any case are not.
  Nor is Markdown outside `docs/`.
- **`.claude/hooks/docs-only.sh` decides.** Only its exit status 0 means documentation. An empty
  change, an error in git or in the script, or a checkout whose Justfile has no `ci-docs` means
  `just ci`.
- **`just ci-docs` runs `just markers`.** A check added to `just ci` that reads `docs/` is added
  there too. `just markers` now also finds a marker on a line that ends in CR LF, as the
  architecture test does.
- `.claude/hooks/pre-commit-test.sh` runs the hook on a throwaway repository and checks which
  recipe it ran for each of these cases.

CI does not change: a push to `main` runs `just ci` whatever it changes.

## Changes to accepted ADRs

- **[ADR 0021](0021-development-tooling.md), "Commit checks":** "It runs `just ci`" now holds
  for every commit but a docs-only one, which runs `just ci-docs`.
- **[ADR 0289](0289-the-pre-commit-hook-checks-what-is-committed.md), "Decision":** "`just ci`
  keeps running in the work tree" likewise.

## Consequences

- A docs-only commit takes seconds and needs no build.
- A docs-only commit no longer checks the code it sits on. If `HEAD` holds code that no hook
  checked, as after a rebase or a merge, `just ci` has to be run by hand, or the next commit of
  code or `main`'s CI finds what is wrong.
- Nothing enforces that `ci-docs` keeps up with `just ci`. If a check that reads `docs/` is
  added to `just ci` alone, `main`'s CI finds what the hook missed.

## Alternatives considered

- **Run the architecture tests alone:** the same check, but it needs a build of the `oso`
  crate's tests.
- **Count all Markdown, or deletions in `docs/`:** `AGENTS.md`, `REVIEW.md` and skills steer
  agents, a check reads `patches/README.md`, and the marker test needs
  `docs/dev/adr/README.md` to exist.
