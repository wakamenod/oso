#!/bin/sh
# PreToolUse hook (matcher: Bash), ADR 0021. Before `git commit`:
# - block (exit 2) unless the commit runs alone and takes the index as it is,
#   and the work tree equals the index, so that the checks see exactly what
#   is committed (ADR 0289);
# - block unless `just ci` and gitleaks pass, or, when only documentation is
#   staged, `just ci-docs` and gitleaks (ADR 0342);
# - ask the human if the commit touches files that need approval.
# Any unexpected failure also exits 2, so the hook fails closed.
set -u

log=
list=
extra=
# shellcheck disable=SC2329 # invoked by the EXIT trap
on_exit() {
    rc=$?
    rm -f ${log:+"$log"} ${list:+"$list"} ${extra:+"$extra"}
    [ "$rc" -eq 0 ] || exit 2
}
trap on_exit EXIT

block() {
    echo "pre-commit hook: $1; commit blocked." >&2
    exit 2
}

input=$(cat) || block "cannot read hook input"
if ! command -v jq >/dev/null 2>&1; then
    # Without jq the command cannot be split into simple commands, so whether
    # it commits the index alone is unknown.
    printf '%s' "$input" | grep -Eq 'git.*commit'
    case $? in
        0) block "the hook needs jq to tell what a command commits; install jq" ;;
        1) exit 0 ;;
        *) block "grep failed" ;;
    esac
fi
cmd=$(printf '%s' "$input" | jq -r '.tool_input.command // empty') ||
    block "cannot parse hook input"
cwd=$(printf '%s' "$input" | jq -r '.cwd // empty') ||
    block "cannot parse hook input"
mode=$(printf '%s' "$input" | jq -r '.permission_mode // empty') ||
    block "cannot parse hook input"

# git-commit.awk finds a `git commit` run as a command, not one only named in
# text, and falls back to a loose match on nested code.
match=$(printf '%s' "$cmd" | awk -f "$(dirname "$0")/git-commit.awk") ||
    block "git-commit.awk failed"
case $match in
    none) exit 0 ;;
    commit) ;;
    # The checks below run in Claude's working directory, which these would
    # bypass.
    elsewhere) block "run git commit from the checkout itself, not with git -C, --git-dir, --work-tree or after cd" ;;
    # The hook runs before the command: it cannot see what an earlier part
    # of it stages.
    mixed) block "run git commit alone in its Bash call, after staging in an earlier call: the hook checks the tree before the command runs, so it cannot see what another command in the same call stages or changes. Give a long message with git commit -F - <<'EOF' (or -m \"\$(cat <<'EOF' ... EOF)\", with the quoted EOF), not other nested code" ;;
    widened) block "commit the index as it is: stage with git add in an earlier call, and do not pass -a, -i, -o, -p, --interactive, --pathspec-from-file, paths, or GIT_* variables other than GIT_EDITOR, GIT_AUTHOR_* and GIT_COMMITTER_*" ;;
    *) block "git-commit.awk printed '$match'" ;;
esac

# `cwd` follows Claude into a worktree, while $CLAUDE_PROJECT_DIR stays where
# the session started.
if [ -n "$cwd" ]; then
    root=$(git -C "$cwd" rev-parse --show-toplevel 2>/dev/null) ||
        block "$cwd is not in a git checkout"
else
    root=${CLAUDE_PROJECT_DIR:?}
fi
cd "$root" || block "cannot cd to $root"
log=$(mktemp) || block "mktemp failed"
list=$(mktemp) || block "mktemp failed"
extra=$(mktemp) || block "mktemp failed"

fail() {
    {
        echo "pre-commit hook: $1 failed in $root; commit blocked."
        tail -n 30 "$log"
    } >&2
    exit 2
}

# The checks run on the work tree and the commit takes the index, so the two
# must be the same tree (ADR 0289). Git's shortcuts that could hide a
# difference are off: a file system monitor, the untracked cache and trusting
# the index's stat data alone; assume-unchanged and skip-worktree entries are
# refused below.
exact() {
    git -c core.fsmonitor=false -c core.untrackedCache=false \
        -c core.ignoreStat=false -c core.trustctime=true \
        -c core.checkStat=default "$@"
}
# Unstaged changes to tracked files.
exact diff --name-only --no-ext-diff >"$list" 2>"$log" || fail "git diff"
# Entries git diff does not compare: lowercase tags are assume-unchanged, S is
# skip-worktree.
exact ls-files -v >"$log" 2>&1 || fail "git ls-files -v"
hidden=$(grep -E '^([a-z]|S) ' "$log")
[ "$?" -le 1 ] || fail "grep"
printf '%s' "$hidden" | sed 's/^. //' >"$extra"
# Untracked files. Only the repository's tracked .gitignore files can hide
# one: .git/info/exclude and the global excludes file are anyone's to write,
# and a new source file hidden there would leave the commit. Under a .claude/
# directory, where Claude Code keeps its state, they count as well.
std=$(exact ls-files --others --exclude-standard 2>"$log") ||
    fail "git ls-files --others"
strict=$(exact ls-files --others --exclude-per-directory=.gitignore 2>"$log") ||
    fail "git ls-files --others"
strict=$(printf '%s\n' "$strict" | grep -Ev '(^|/)\.claude/')
[ "$?" -le 1 ] || fail "grep"
printf '%s\n%s\n' "$std" "$strict" | grep -v '^$' >"$log"
if [ -s "$list" ] || [ -s "$extra" ] || [ -s "$log" ]; then
    show() {
        [ -s "$2" ] || return 0
        echo "$1:"
        sort -u "$2" | head -n 20 | sed 's/^/  /'
        n=$(sort -u "$2" | wc -l)
        [ "$n" -le 20 ] || echo "  and $((n - 20)) more"
    }
    {
        echo "pre-commit hook: the work tree differs from the index, so the checks would not see what is committed; commit blocked."
        show "Not staged" "$list"
        show "Untracked" "$log"
        show "Assume-unchanged or skip-worktree (git update-index --no-assume-unchanged --no-skip-worktree)" "$extra"
        echo "Stage what the commit needs, and set the rest aside (git stash push -u -m <unique tag>, or move it out of the checkout; delete what is not needed). Then run git commit alone."
    } >&2
    exit 2
fi

# Documentation alone needs no build (ADR 0342). Any doubt means the full
# checks: an error in docs-only.sh, or a checkout from before `ci-docs`.
checks=ci
if sh "$(dirname "$0")/docs-only.sh" >/dev/null 2>&1 &&
    just --show ci-docs >/dev/null 2>&1; then
    checks=ci-docs
fi
just "$checks" >"$log" 2>&1 || fail "just $checks"

# Scan staged and unstaged changes, and untracked files. The work tree now
# equals the index, but the scans stay as a second net. gitleaks:allow
# comments are ignored.
leaks() { gitleaks "$@" --redact --no-banner --ignore-gitleaks-allow; }
leaks git --pre-commit --staged >"$log" 2>&1 || fail "gitleaks (staged)"
leaks git --pre-commit >"$log" 2>&1 || fail "gitleaks (unstaged)"
git ls-files -z --others --exclude-standard >"$list" || fail "git ls-files"
xargs -r -0 -I{} gitleaks dir --redact --no-banner --ignore-gitleaks-allow \
    ./{} <"$list" >"$log" 2>&1 || fail "gitleaks (untracked)"

# Auto mode needs no approval for files (ADR 0043).
[ "$mode" = auto ] && exit 0

# Files that need human approval (AGENTS.md). The edit hook does not see edits
# made through Bash, so ask again here.
. "$(dirname "$0")/gated-paths.sh" || fail "reading the gated paths"
{
    git diff --name-only HEAD 2>/dev/null || git diff --name-only --cached
    git ls-files --others --exclude-standard
} >"$log" || fail "git diff"
touched=$(grep -E "$gated_paths" "$log")
case $? in
    0) ;;
    1) exit 0 ;;
    *) fail "grep" ;;
esac
reason="Commit touches files that need approval: $(printf '%s' "$touched" | tr '\n' ' ')"
jq -n --arg r "$reason" '{hookSpecificOutput: {hookEventName: "PreToolUse",
    permissionDecision: "ask", permissionDecisionReason: $r}}'
exit 0
