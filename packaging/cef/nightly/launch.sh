#!/bin/bash
# The nightly CEF job's launcher (ADR 0267, decision 3). `just cef-nightly-install` copies it
# out of the repository, and launchd runs that copy, never a script of a working checkout:
#
#   /bin/bash --noprofile --norc launch.sh ROOT [--anytime]
#
# It brings the job's own clone of oso (ROOT/oso) to origin/main with git's settings off,
# removes anything else in it, and runs packaging/cef/nightly/nightly.py from there with the
# system's Python, in an environment of only HOME, USER, LOGNAME, LANG and PATH. Nothing of a
# shell profile reaches the job.
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}

[ $# -ge 1 ] || die "usage: launch.sh ROOT [--anytime]"
root=$1
shift
[[ "$root" = /* ]] && [ -d "$root" ] && [ ! -L "$root" ] || die "$root is not a folder's absolute path"
clone=$root/oso
[ -d "$clone/.git" ] || die "no clone of oso in $clone: run just cef-nightly-install"
case "${1:-}" in "" | --anytime) ;; *) die "the only option is --anytime" ;; esac

g() {
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
        git -C "$clone" -c core.hooksPath=/dev/null "$@"
}
g fetch -q origin main
g checkout -q --force --detach FETCH_HEAD
g clean -q -ffdx

user=$(id -un)
exec /usr/bin/env -i HOME="$HOME" USER="$user" LOGNAME="$user" LANG=en_US.UTF-8 \
    PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    /usr/bin/python3 -I "$clone/packaging/cef/nightly/nightly.py" run --root "$root" "$@"
