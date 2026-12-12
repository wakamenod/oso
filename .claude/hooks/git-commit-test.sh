#!/usr/bin/env bash
# Tests git-commit.awk, the pre-commit hook's match for `git commit`. Run by
# `just script-tests`. Each case is an expected result and a command; a
# nested case (`$(`, `bash -c`, eval, xargs) passes when it is caught at all.
# The cases are commands as text: `$` in them must not expand.
# shellcheck disable=SC2016
set -euo pipefail

awk_file="$(dirname "$0")/git-commit.awk"
failed=0
count=0

check() {
    local want=$1 cmd=$2 got
    count=$((count + 1))
    got=$(printf '%s' "$cmd" | awk -f "$awk_file") || got="awk failed"
    if [ "$got" != "$want" ]; then
        printf 'FAIL: want %s, got %s, for:\n%s\n---\n' "$want" "$got" "$cmd"
        failed=$((failed + 1))
    fi
}

nl=$'\n'

# Commits.
check commit 'git commit -m x'
check commit 'git commit'
check commit 'git commit --amend --no-edit'
check commit 'git -c user.name=x commit -m x'
check commit 'git -c core.hooksPath=/dev/null commit -m x'
check commit 'git --no-pager commit -m x'
check commit 'git --namespace n commit'
check commit '/usr/bin/git commit -m x'
check commit '"git" commit -m x'
check commit "g'i't commit -m x"
check commit 'g\it commit'
check commit 'git "commit" -m x'
check commit 'X=1 git commit -m x'
check commit 'GIT_EDITOR=true GIT_AUTHOR_NAME="a b" git commit'
check commit 'env X=1 git commit -m x'
check commit 'env -i PATH=/usr/bin git commit'
check commit 'env -u HOME git commit'
check commit 'nice -n 19 git commit -m x'
check commit 'nice git commit'
check commit 'timeout 600 git commit'
check commit 'timeout -s KILL 10m git commit'
check commit 'command git commit'
check commit 'exec git commit'
check commit 'time git commit'
check commit 'nohup git commit &'
check commit '! git commit'
check commit '(git commit -m x)'
check commit "git \\${nl}  commit -m x"
check commit "git commit -F - <<'EOF'${nl}Subject${nl}${nl}Body.${nl}EOF"
check commit "git commit -F - <<-EOF${nl}	Subject${nl}	EOF"
check commit "git commit -m 'it is: git log; echo'"
check commit '2>/dev/null git commit'
check commit '> log git commit'
check commit 'sudo git commit -m x'
check commit 'caffeinate -i git commit -m x'
check commit 'git commit -m x 2>&1'
check commit 'git commit -m x >log'
check commit 'git commit -m x > log'
check commit 'git commit -m x --'
check commit 'git commit -m -a'
check commit 'git commit -ma'
check commit 'git commit -F -'
check commit 'git commit --message=x'
check commit 'git commit --message x'
check commit 'git commit --mess x'
check commit 'git commit -s -v -m x'
check commit 'git commit -C HEAD'
check commit 'git commit -c HEAD'
check commit 'git commit --fixup HEAD'
check commit 'git commit --squash=HEAD'
check commit 'git commit -S -m x'
check commit 'git commit -Skey -m x'
check commit 'git commit -uno -m x'
check commit 'git commit --untracked-files=no -m x'
check commit 'git commit --allow-empty -m x'
check commit 'git commit --no-verify -m x'
check commit 'git commit --author "A <a@b>" -m x'
check commit 'git commit --trailer "k: v" -m x'
check commit 'GIT_COMMITTER_DATE=now git commit -m x'

# "$(cat <<'EOF' ... EOF)" inside double quotes is data: its delimiter is
# quoted, so nothing in it expands.
check commit "git commit -m \"\$(cat <<'EOF'${nl}Subject; rm -rf x${nl}${nl}Body \"quoted\" \$(x) \`y\`${nl}EOF${nl})\""
check commit "git commit -m \"\$(cat <<\"EOF\"${nl}x${nl}EOF${nl}  )\""
check none "gh pr create --title t --body \"\$(cat <<'EOF'${nl}Then git commit -m x; git add a.${nl}EOF${nl})\""

# Commits with other commands: an earlier one may stage what the hook did not
# see, so the commit must run alone.
check mixed '{ git commit; }'
check mixed 'just fmt && git commit -am x'
check mixed 'false || git commit -m x'
check mixed 'git add -A; git commit -m x'
check mixed 'git add -A & git commit -m x'
check mixed 'true | git commit -F -'
check mixed "git add a${nl}git commit -m x"
check mixed "git add a &&${nl}  git commit -m x"
check mixed "cat <<'EOF' >msg${nl}text${nl}EOF${nl}git commit -F msg"
check mixed 'git commit -m x 2>&1 | tail -n 5'
check mixed 'if true; then git commit -m x; fi'
check mixed 'for f in a; do git commit -m "$f"; done'
check mixed 'git status # look first
git commit'
check mixed 'git commit -m a; git commit --amend -m b'
check mixed "git add a && git commit -m \"\$(cat <<'EOF'${nl}x${nl}EOF${nl})\""
check mixed "git commit -m \"\$(cat <<EOF${nl}x${nl}EOF${nl})\""
check mixed "git commit -m \"\$(cat <<'EOF'${nl}x${nl}EOF${nl}) \$(git add a)\""
check mixed "git commit -m \"\$(cat <<'EOF' | sed s/a/b/${nl}x${nl}EOF${nl})\""

# Commits that take more or less than the index.
check widened 'git commit -a -m x'
check widened 'git commit -am x'
check widened 'git commit -qam x'
check widened 'git commit --all -m x'
check widened 'git commit --al -m x'
check widened 'git commit -i a -m x'
check widened 'git commit --include a -m x'
check widened 'git commit -o a -m x'
check widened 'git commit --only -m x a'
check widened 'git commit -p'
check widened 'git commit --patch'
check widened 'git commit --interactive'
check widened 'git commit --inter'
check widened 'git commit --pathspec-from-file=f -m x'
check widened 'git commit --pathspec-from-file f -m x'
check widened 'git commit a.rs'
check widened 'git commit -m x a.rs'
check widened 'git commit -m x -- a.rs'
check widened 'git commit -m x -'
check widened 'GIT_INDEX_FILE=/tmp/i git commit -m x'
check widened 'GIT_WORK_TREE=/tmp git commit -m x'
check widened 'env GIT_DIR=x git commit -m x'
check widened 'GIT_EDITOR=true GIT_OBJECT_DIRECTORY=/tmp/o git commit'
check widened 'sudo git commit -am x'
check widened 'find . -maxdepth 0 -exec git commit -m x \;'

# Nested code: caught by the loose fallback, and refused, as what it runs
# before the commit is not known.
check mixed 'x=$(git commit -m x)'
check mixed 'echo "$(git commit -m x)"'
check mixed 'echo `git commit -m x`'
check mixed "bash -c 'git commit -m x'"
check mixed 'sh -lc "git commit"'
check mixed 'bash -o pipefail -c "git commit"'
check mixed 'bash -euo pipefail -c "git commit"'
check mixed 'bash <<< "git commit -m x"'
check mixed 'bash -s <<<"git commit"'
check mixed "bash <<'EOF'${nl}git commit -m x${nl}EOF"
check mixed "sh -e <<'EOF'${nl}git commit -m x${nl}EOF"
check mixed 'eval "git commit -m x"'
check mixed 'echo a | xargs git commit -m'
check mixed '$GIT commit -m x'
check mixed '"$(command -v git)" commit'
check mixed 'env -S "git commit"'
check mixed 'git commit -m "unclosed'
check mixed "cat <<EOF${nl}git commit${nl}"
check mixed 'git commit -m "$(cat msg)"'

# Commits that may run in another checkout.
check elsewhere 'git -C /tmp/x commit -m x'
check elsewhere 'git -c a=b -C ../other commit'
check elsewhere 'git --git-dir=.git commit'
check elsewhere 'git --git-dir .git commit'
check elsewhere 'git --work-tree=/tmp commit'
check elsewhere 'env -C /tmp git commit'
check elsewhere 'cd sub && git commit -m x'
check elsewhere 'pushd sub; git commit -m x'
check elsewhere "cd sub && bash -c 'git commit'"
check elsewhere 'git -C x commit -m "$(cat msg)"'
check elsewhere 'sudo git -C /tmp commit'

# Mentions that are not commits.
check none 'echo git commit'
check none 'echo "git commit"'
check none "echo 'git -C x commit'"
check none "printf '%s\\n' 'git commit -m x'"
check none "grep -n 'git.*commit' .claude/hooks/pre-commit.sh"
check none 'grep -En "git[[:space:]]+commit" docs'
check none "rg 'git commit' docs/"
check none 'gh pr create --title "Fix the git commit hook" --body "No git commit runs here."'
check none "gh pr view 991 --json title | grep commit"
check none "cat <<'EOF' >/tmp/m${nl}git commit -m x${nl}EOF"
check none "cat <<EOF${nl}git commit -m x${nl}EOF${nl}echo done"
check none "cat <<-'EOF'${nl}	git commit${nl}	EOF"
check none 'cat <<< "git commit"'
check none 'git log --grep=commit'
check none 'git log --grep commit'
check none 'git log -1 --format=%H; echo commit'
check none 'git help commit'
check none 'git show HEAD:.claude/hooks/pre-commit.sh'
check none 'git commit-tree HEAD^{tree} -m x'
check none 'git commit-graph write'
check none 'git status && echo "ready to commit"'
check none 'just ci # then git commit'
check none 'git -C /tmp/x log --oneline | grep commit'
check none 'cd /tmp && git status'
check none 'ls -la'
check none ''
check none "echo 'it'\"'\"'s git commit'"
check none 'echo "a \"git commit\" b"'
# A shell that runs a script file is opaque, as any program is.
check none 'bash .claude/hooks/git-commit-test.sh'
check none 'sh -e .claude/hooks/pre-commit-test.sh'
check none 'bash -o pipefail x/git-commit.sh'
check none "python3 - f <<'EOF'${nl}s = 'git commit -m \"\$(x)\"'${nl}EOF${nl}bash t.sh"

if [ "$failed" -ne 0 ]; then
    echo "git-commit-test: $failed of $count cases failed"
    exit 1
fi
echo "git-commit-test: $count cases passed"
