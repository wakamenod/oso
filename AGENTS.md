# AGENTS.md

oso is an Emacs-like GUI editor in Rust. Priorities, in order: **speed,
security, developer extensibility, fast iteration**. Read
`docs/dev/architecture.md` before larger changes. Decisions are in
`docs/dev/adr/`; do not contradict an accepted ADR without proposing a new
one. Open topics are in `docs/dev/open-questions.md`.

## Language

- Everything in the repo is English: code, comments (`//`, `///`, `//!`),
  identifiers, commit messages and docs.
- The repo is public. Never commit secrets, personal paths or environment
  details, employer or client names, or unfixed vulnerabilities.

## Hard rules

- Never block the UI thread on I/O, parsing or processes.
- Opening a file or project must never execute anything.
- Spawn processes only through `oso-platform::process`. oso has no network
  code.
- Use only the `regex` crate for regular expressions.
- No `unsafe` in `oso-core`. Elsewhere, every `unsafe` block needs a
  `// SAFETY:` comment.
- Commands are plain functions over host-owned state, with no globals. They
  operate on the window's selection set (multiple cursors).
- Ask before adding or upgrading dependencies, and before editing the
  protected files below. In auto mode, do not ask before editing files; ask
  only about design changes and new dependencies (ADR 0043).
- Dev-only code (control socket, hot reload) stays behind dev cargo features.
- The agent channel ships in release builds, off by default (ADR 0085). Every
  command declares its reach; anything that needs a person at the keyboard,
  spawns a process or touches what secret buffers withhold is `Person`.
- Respect the dependency direction and layer rules (ADR 0038,
  `guardrails/layers.txt`). A new crate, a new crate edge, a new public
  trait or module in a library crate, or a change to the layer rules needs
  an ADR. Each crate's own rules are in its `AGENTS.md`.

## Protected files

These need the author's approval. `.claude/hooks/gated-paths.sh` holds the
same list: outside auto mode, the hooks ask before an edit or a commit that
touches one (ADR 0048). Keep the two in step.

- `AGENTS.md` (any crate's), `REVIEW.md`: the rules agents and reviewers
  follow.
- `.claude/` (but not `.claude/worktrees/`): the hooks, settings, skills and
  agents that steer and guard agents.
- `Cargo.toml`, `Cargo.lock`, `deny.toml`, `patches/`: what code oso builds
  and trusts; `patches/` holds oso's copies of third-party crates (ADR 0157).
- `Justfile`, `clippy.toml`, `rust-toolchain.toml`, `.cargo/`, `.github/`,
  gitleaks config: they define the checks and CI.
- `guardrails/` (layers, size allowlist, public API snapshots): the
  architecture and API guards.
- `crates/*/tests/` (e2e flows, guard tests, fakes): a weakened test hides a
  regression.
- `crates/oso/examples/perf/`: the benchmarks and their thresholds.
- `packaging/`: signing and release.

`REVIEW.md` names the other changes that need approval: new dependencies,
`unsafe`, process spawning, file writing, the trust model, the control socket
and the agent channel.

## Workflow

- Commits go through the pre-commit hook (`.claude/hooks/pre-commit.sh`),
  which runs `just ci` (check, lint, fmt-check, script-tests, test) and
  gitleaks, and blocks the commit if either fails. When only `docs/**/*.md` is
  staged, it runs `just ci-docs` instead of `just ci` (ADR 0342). Never bypass
  it (no `--no-verify`). Commit from the checkout itself, not with `git -C` or
  after `cd`. Stage first, then run `git commit` alone in its Bash call, with
  nothing unstaged or untracked left in the tree (ADR 0289).
- Run `just clippy-windows` before every push: it lints for Windows from any
  OS, with stub C tools, as no Mac has the headers the grammars' C needs (ADR
  0111). Run `just deny` and `just audit` when dependencies change, and
  `just release-safety` when dev features change.
- When a change touches the control socket, the input path, the rendering
  pipeline, file opening or the restart handoff (ADR 0049), run the e2e flows
  it touches. They open windows, so they are not part of `just ci`. The full
  suite runs in CI or on the remote Mac (`just e2e-remote`): a full local
  `just e2e` once killed WindowServer through a mach-port leak.
- Check user-visible changes in the running app with the `verify-in-app`
  skill.
- Features: a worktree branch, then a PR. Small chores may go to `main`.
- Review your own changes against `REVIEW.md` before asking for review.
- When a decision is made, record it as an ADR (`docs/dev/adr/`) and update
  the related docs.
