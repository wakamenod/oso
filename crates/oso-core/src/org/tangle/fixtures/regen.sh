#!/usr/bin/env bash
# Regenerate the expected output of oso's Org tangle golden fixtures with Emacs (dev only, not
# in CI). Usage: regen.sh [CASE_DIR...]; with none, every case here. Each case is a directory
# holding case.org and, optionally, args ("4 LINE" or "16 LINE"). The case is tangled in a
# scratch directory with HOME set to a scratch home and `emacs -Q`, so no init file is read;
# the files it writes go to out/work/... and out/home/..., and their modes to modes.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
version=$(HOME=$(mktemp -d) emacs -Q --batch --eval '(progn (require (quote org)) (princ (org-version)))')
if [ "$version" != "9.8.10" ]; then
    echo "error: need Org 9.8.10, found $version" >&2
    exit 1
fi
umask 022
failed=0
cases=("$@")
if [ ${#cases[@]} -eq 0 ]; then
    for d in "$here"/*/; do cases+=("${d%/}"); done
fi
for case in "${cases[@]}"; do
    case=$(cd "$case" && pwd)
    tmp=$(mktemp -d)
    mkdir -p "$tmp/work" "$tmp/home"
    cp "$case/case.org" "$tmp/work/case.org"
    args=()
    if [ -f "$case/args" ]; then read -r -a args < "$case/args"; fi
    out=$(cd "$tmp/work" && HOME="$tmp/home" emacs -Q --batch -l "$here/tangle.el" "$tmp/work/case.org" "${args[@]}" 2>/dev/null </dev/null)
    if [ -n "$out" ]; then
        echo "$(basename "$case"): $out" >&2
        failed=1
        rm -rf "$tmp"
        continue
    fi
    rm -f "$tmp/work/case.org"
    rm -rf "$case/out" "$case/modes"
    mkdir -p "$case/out"
    (cd "$tmp" && find work home -type f | LC_ALL=C sort) | while IFS= read -r f; do
        mkdir -p "$case/out/$(dirname "$f")"
        cp "$tmp/$f" "$case/out/$f"
        printf '%s\t%s\n' "$(stat -f %Lp "$tmp/$f" 2>/dev/null || stat -c %a "$tmp/$f")" "$f" >> "$case/modes"
    done
    touch "$case/modes"
    rm -rf "$tmp"
done
exit "$failed"
