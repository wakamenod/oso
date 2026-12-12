#!/usr/bin/env bash
# Tests pre-commit.sh's refusal of a commit whose work tree differs from the
# index (ADR 0289), on a throwaway repository, with `just` and `gitleaks`
# stubbed out. Run by `just script-tests`. It also checks that the hook never
# writes the index, a ref or the work tree.
set -euo pipefail

hook="$(cd "$(dirname "$0")" && pwd)/pre-commit.sh"
command -v jq >/dev/null || { echo "pre-commit-test: jq is needed"; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY

mkdir "$tmp/bin"
printf '#!/bin/sh\ntouch "%s/just-ran"\n' "$tmp" >"$tmp/bin/just"
printf '#!/bin/sh\nexit 0\n' >"$tmp/bin/gitleaks"
chmod +x "$tmp/bin/just" "$tmp/bin/gitleaks"
PATH="$tmp/bin:$PATH"

repo="$tmp/repo"
git init -q "$repo"
cd "$repo"
git config user.name t
git config user.email t@example.com
printf 'a\n' >a.rs
printf '/target\n' >.gitignore
git add a.rs .gitignore
git commit -q -m init

failed=0
count=0
nl=$'\n'

# check WANT CMD: run the hook on CMD, in auto mode, from the repository.
# WANT is `pass`, or a word the refusal must hold.
check() {
    local want=$1 cmd=$2 out rc before after
    count=$((count + 1))
    rm -f "$tmp/just-ran"
    before=$(state)
    rc=0
    out=$(jq -n --arg c "$cmd" --arg d "$repo" \
        '{tool_input: {command: $c}, cwd: $d, permission_mode: "auto"}' |
        sh "$hook" 2>&1) || rc=$?
    after=$(state)
    if [ "$before" != "$after" ]; then
        printf 'FAIL: the hook changed the index, a ref or the work tree, for: %s\n' "$cmd"
        failed=$((failed + 1))
    elif [ "$want" = pass ]; then
        if [ "$rc" -ne 0 ] || [ ! -e "$tmp/just-ran" ]; then
            printf 'FAIL: want a pass, got %s, for: %s\n%s\n---\n' "$rc" "$cmd" "$out"
            failed=$((failed + 1))
        fi
    elif [ "$rc" -ne 2 ] || [ -e "$tmp/just-ran" ] || [[ "$out" != *"$want"* ]]; then
        printf 'FAIL: want a refusal naming %s, got %s, for: %s\n%s\n---\n' \
            "$want" "$rc" "$cmd" "$out"
        failed=$((failed + 1))
    fi
}

# What the hook must leave alone: the index's bytes, every ref, the work tree.
state() {
    {
        cksum <"$(git rev-parse --git-path index)"
        git for-each-ref
        git rev-parse HEAD
        find . -path ./.git -prune -o -type f -print | LC_ALL=C sort | xargs cksum
    } 2>&1
}

# A staged change and nothing else.
printf 'b\n' >>a.rs
git add a.rs
check pass 'git commit -m x'
check pass "git commit -m \"\$(cat <<'EOF'${nl}x${nl}EOF${nl})\""
check pass 'git commit --amend --no-edit'

# Ignored by the tracked .gitignore: not committed, and not refused.
mkdir target
printf 'x\n' >target/out
check pass 'git commit -m x'

# The commit must run alone and take the index as it is.
check 'alone in its Bash call' 'git add a.rs && git commit -m x'
check 'commit the index as it is' 'git commit -am x'
check 'commit the index as it is' 'git commit -m x a.rs'

# An unstaged change to a tracked file.
printf 'c\n' >>a.rs
check 'Not staged' 'git commit -m x'
git checkout -q -- a.rs

# An untracked file.
printf 'mod b;\n' >b.rs
check 'Untracked' 'git commit -m x'

# Hidden by .git/info/exclude: still refused.
printf 'b.rs\n' >>"$(git rev-parse --git-path info/exclude)"
check 'Untracked' 'git commit -m x'
rm b.rs

# Under .claude/, .git/info/exclude may hide Claude Code's state.
mkdir .claude
printf 'state\n' >.claude/scheduled_tasks.lock
printf '.claude/scheduled_tasks.lock\n' >>"$(git rev-parse --git-path info/exclude)"
check pass 'git commit -m x'
# But not anything else under .claude/.
printf 'x\n' >.claude/other
check 'Untracked' 'git commit -m x'
rm .claude/other

# A change git diff would not show: assume-unchanged and skip-worktree.
git update-index --assume-unchanged a.rs
printf 'd\n' >>a.rs
check 'Assume-unchanged' 'git commit -m x'
git update-index --no-assume-unchanged a.rs
git checkout -q -- a.rs
git update-index --skip-worktree .gitignore
check 'Assume-unchanged' 'git commit -m x'
git update-index --no-skip-worktree .gitignore

# Back to clean.
check pass 'git commit -m x'

if [ "$failed" -ne 0 ]; then
    echo "pre-commit-test: $failed of $count cases failed"
    exit 1
fi
echo "pre-commit-test: $count cases passed"
