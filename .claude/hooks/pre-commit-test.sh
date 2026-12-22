#!/usr/bin/env bash
# Tests pre-commit.sh's refusal of a commit whose work tree differs from the
# index (ADR 0289), and its choice between `just ci` and `just ci-docs`
# (ADR 0342), on a throwaway repository, with `just` and `gitleaks` stubbed
# out. Run by `just script-tests`. It also checks that the hook never writes
# the index, a ref or the work tree.
set -euo pipefail

hook="$(cd "$(dirname "$0")" && pwd)/pre-commit.sh"
command -v jq >/dev/null || { echo "pre-commit-test: jq is needed"; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY

mkdir "$tmp/bin"
# Notes the recipe it ran. `--show` succeeds, as with a Justfile that has
# ci-docs, unless the file no-ci-docs is there.
cat >"$tmp/bin/just" <<EOF
#!/bin/sh
if [ "\$1" = --show ]; then
    [ ! -e "$tmp/no-ci-docs" ]
    exit
fi
echo "\$*" >>"$tmp/just-ran"
[ ! -e "$tmp/just-fails" ]
EOF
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
        find . -path ./.git -prune -o -type f -exec cksum {} + | LC_ALL=C sort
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

# Which recipe the hook runs for what is staged (ADR 0342).

# recipe WANT WHAT: run the hook on a plain commit; it must pass, having run
# `just WANT` and nothing else.
recipe() {
    local want=$1 what=$2 ran
    check pass 'git commit -m x'
    ran=$(cat "$tmp/just-ran" 2>/dev/null || true)
    if [ "$ran" != "$want" ]; then
        printf 'FAIL: want just %s, got just %s, for: %s\n' "$want" "$ran" "$what"
        failed=$((failed + 1))
    fi
}

git reset -q --hard
mkdir -p docs/dev/adr src
for file in docs/a.md docs/dev/adr/0001-b.md docs/data.txt README.md src/a.md; do
    printf 'a\n' >"$file"
done
git add -A
git commit -q -m docs

# Back to that commit.
fresh() {
    git reset -q --hard
    git clean -fdq
}

fresh
recipe ci 'nothing staged'
printf 'b\n' >>docs/a.md
git add -A
recipe ci-docs 'a changed document'
printf 'b\n' >docs/dev/adr/0002-c.md
git add -A
recipe ci-docs 'a changed and an added document'

# A failure of the short checks blocks, too.
touch "$tmp/just-fails"
count=$((count + 1))
rc=0
out=$(jq -n --arg d "$repo" \
    '{tool_input: {command: "git commit -m x"}, cwd: $d, permission_mode: "auto"}' |
    sh "$hook" 2>&1) || rc=$?
if [ "$rc" -ne 2 ] || [[ "$out" != *'just ci-docs failed'* ]]; then
    printf 'FAIL: want a refusal naming just ci-docs, got %s:\n%s\n' "$rc" "$out"
    failed=$((failed + 1))
fi
rm "$tmp/just-fails"

# A checkout whose Justfile has no ci-docs.
touch "$tmp/no-ci-docs"
recipe ci 'documents, with no ci-docs recipe'
rm "$tmp/no-ci-docs"

# The detection fails: a git whose diff-index does.
real=$(command -v git)
cat >"$tmp/bin/git" <<EOF
#!/bin/sh
case " \$* " in *' diff-index '*) exit 128 ;; esac
exec "$real" "\$@"
EOF
chmod +x "$tmp/bin/git"
hash -r
recipe ci 'documents, with git diff-index failing'
rm "$tmp/bin/git"
hash -r
recipe ci-docs 'documents, with git working again'

# full WHAT: the change made since the last call, beside a changed document,
# takes the full checks.
full() {
    git add -A
    recipe ci "$1"
    fresh
    printf 'b\n' >>docs/a.md
}
fresh
printf 'b\n' >>docs/a.md
printf 'b\n' >>a.rs; full 'code'
printf 'b\n' >>README.md; full 'a README outside docs/'
printf 'b\n' >>src/a.md; full 'Markdown outside docs/'
printf 'b\n' >>docs/data.txt; full 'a file in docs/ that is not Markdown'
printf 'b\n' >docs/AGENTS.md; full 'AGENTS.md in docs/'
printf 'b\n' >docs/dev/claude.local.md; full 'a CLAUDE file in docs/'
mkdir -p docs/.claude/skills/x
printf 'b\n' >docs/.claude/skills/x/a.md; full 'a hidden directory in docs/'
mkdir -p x/docs
printf 'b\n' >x/docs/a.md; full 'another docs/'
printf 'b\n' >'docs/a b.md'; full 'a name with a space'
printf 'b\n' >docs/é.md; full 'a name outside ASCII'
git rm -q docs/dev/adr/0001-b.md; full 'a deleted document'
git mv docs/dev/adr/0001-b.md docs/c.md; full 'a document renamed in docs/'
git mv docs/dev/adr/0001-b.md src/b.md; full 'a document moved out of docs/'
git mv src/a.md docs/b.md; full 'a file moved into docs/'
# Not on Windows, where Git keeps neither.
if [ "$(git config core.filemode)" = true ]; then
    chmod +x docs/dev/adr/0001-b.md; full 'a document made executable'
    ln -s ../a.rs docs/link.md; full 'a symbolic link in docs/'
fi

if [ "$failed" -ne 0 ]; then
    echo "pre-commit-test: $failed of $count cases failed"
    exit 1
fi
echo "pre-commit-test: $count cases passed"
