# Sourced by the hooks. The protected files of AGENTS.md ("Protected files"),
# as an extended regex over paths relative to the checkout. Keep the two in
# step. gated-edit.sh strips a leading .claude/worktrees/<name>/ first.
# shellcheck disable=SC2034 # used by the scripts that source this file
gated_paths='(^|/)AGENTS\.md$|^REVIEW\.md$|^\.claude/|(^|/)(Cargo\.(toml|lock)|deny\.toml|\.?clippy\.toml|rust-toolchain(\.toml)?|[Jj]ustfile|\.gitleaks[^/]*)$|^patches/|(^|/)\.cargo/|^\.github/|^guardrails/|^crates/[^/]+/tests/|^crates/oso/examples/perf/|^packaging/'
