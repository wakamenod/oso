#!/usr/bin/env bash
# Tests kept-host.sh (ADR 0320, as amended) on stand-in apps in a temporary directory, whose
# session hosts are programs compiled here that wait, with a state directory of their own. The
# processes are real, so that what lsof and the system say of a moved file is too; only this
# test's own are started and ended.
# `just script-tests` runs it, and so `just ci`.
set -euo pipefail

[ "$(uname -s)" = Darwin ] || { echo "skip kept-host-test.sh: session hosts are kept on macOS only"; exit 0; }

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
script=$here/kept-host.sh
host=Contents/MacOS/oso-session-host
failed=0
runs=0
pids=()
tmp=$(mktemp -d)
cleanup() {
    [ "${#pids[@]}" = 0 ] || kill "${pids[@]}" 2>/dev/null || true
    chmod -R u+w "$tmp"
    rm -rf "$tmp"
}
trap cleanup EXIT

check() {
    local name=$1
    shift
    runs=$((runs + 1))
    if "$@"; then
        echo "ok: $name"
    else
        echo "FAILED: $name"
        failed=1
    fi
}

# Two hosts whose code differs, as two builds' do. Each says it runs, then waits.
for build in 1 2 3; do
    cat > "$tmp/$build.c" <<C
#include <stdio.h>
#include <unistd.h>
int main(void) { puts("build $build"); fflush(stdout); for (;;) pause(); }
C
    cc -o "$tmp/build-$build" "$tmp/$build.c"
done

# A new app and state directory for the test `name`.
fresh() {
    app=$tmp/$1/oso.app
    export OSO_STATE_DIR=$tmp/$1/state
    kept=$OSO_STATE_DIR/browser/kept
    mkdir -p "$app/Contents/MacOS" "$OSO_STATE_DIR"
}

# Puts build `n` in the app as the install does: renamed over what is there.
put() {
    cp "$tmp/build-$1" "$app/new"
    mv -f "$app/new" "$app/$host"
}

# Starts the app's host and waits until it runs: a program renamed in its first milliseconds may
# be ended (ADR 0320). Its process is `pid`. macOS scans a new program at its first start, which can take
# many seconds on a busy machine, so the wait is long: a minute.
start() {
    local said=$tmp/said
    : > "$said"
    "$app/$host" > "$said" &
    pid=$!
    pids+=("$pid")
    for _ in $(seq 1200); do
        [ ! -s "$said" ] || { sleep 0.3; return 0; }
        sleep 0.05
    done
    echo "the stand-in host did not start"
    exit 1
}

# Ends the host `1` and waits for it.
finish() {
    kill "$1"
    wait "$1" 2>/dev/null || true
}

install() {
    said=$("$script" keep "$app" 2>&1)
    put "$1"
    "$script" sweep
}

entries() { find "$kept" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l | tr -d ' '; }
kept_are() { [ "$(entries)" = "$1" ]; }
# Whether the system finds the code the process runs, as oso's proof of a host needs.
proven() { codesign --verify "$1" 2>/dev/null; }
not() { ! "$@"; }
same() { [ "$1" = "$2" ]; }
says() { grep -qF -- "$2" <<< "$1"; }

fresh none
check "no host there: nothing to check" "$script" check "$app"
check "no host there: nothing kept" same "$("$script" keep "$app")" ""
check "nothing kept: nothing to sweep" "$script" sweep

fresh unused
put 1
install 2
check "a host no process runs from is written over" same "$said" ""
check "and not kept" kept_are 0
put 1
said=$("$script" keep "$app")
check "it is aside until the sweep, as a session may start from it" kept_are 1
check "and nothing is at its place meanwhile" not test -e "$app/$host"
"$script" sweep
check "which removes it" kept_are 0
put 1
chmod 500 "$OSO_STATE_DIR/browser" "$kept"
said=$("$script" keep "$app" 2>&1)
check "one not in use that cannot be moved is no reason to stop" same "$said" ""
check "and stays to be written over" test -f "$app/$host"
chmod 700 "$OSO_STATE_DIR/browser" "$kept"

fresh replaced
put 1
start
put 2
check "a host written over is proven no more: what this is for" not proven "$pid"

fresh several
put 1
start
first=$pid
check "a host in use can be kept" "$script" check "$app"
install 2
check "one process runs from it" same "$said" 1
check "the old host is kept" kept_are 1
check "the new one is in its place" cmp -s "$tmp/build-2" "$app/$host"
check "the old host is proven still" proven "$first"
check "its directory is private" same "$(stat -f %Lp "$kept"/oso-*)" 700
start
second=$pid
install 3
check "each install keeps the host it replaces" kept_are 2
check "the first is proven still" proven "$first"
check "the second too" proven "$second"
# Its command still names the app's path, where another file is now.
install 3
check "a host kept before does not hold the app's own" same "$said" ""
check "and both stay" kept_are 2
finish "$first"
"$script" sweep
check "one that ended goes" kept_are 1
check "the one that runs stays" proven "$second"
finish "$second"
"$script" sweep
check "the last goes with its process" kept_are 0

fresh two
put 1
start
start
check "every process that runs from it is counted" same "$("$script" keep "$app")" 2

fresh others
mkdir -p "$kept/oso-0123456789abcdef/oso.app/$(dirname "$host")" "$kept/dist-3-0123456789abcdef" "$kept/oso-x"
cp "$tmp/build-1" "$kept/oso-0123456789abcdef/oso.app/$host"
touch "$kept/oso-0123456789abcdef/oso.app/Contents/Info.plist"
mkdir "$tmp/elsewhere"
ln -s "$tmp/elsewhere" "$kept/oso-fedcba9876543210"
"$script" sweep
check "the updater's bundles, other names and links are left" kept_are 4

fresh cut-short
half=$OSO_STATE_DIR/browser/.oso-0123456789abcdef
mkdir -p "$half/oso.app/$(dirname "$host")"
cp "$tmp/build-1" "$half/oso.app/$host"
"$script" sweep
check "what an install cut short left goes" not test -e "$half"

# refused NAME WHY: neither `check` nor `keep` takes the app, and its host stays where it was.
refused() {
    local name=$1 why=$2 out
    out=$("$script" check "$app" 2>&1) && out="it passed"
    [ "${3:-}" = late ] || check "$name: said before the build" says "$out" "$why"
    out=$("$script" keep "$app" 2>&1) && out="it passed"
    check "$name: the install stops" says "$out" "$why"
    check "$name: and says what to do" says "$out" "End the native sessions in oso"
    check "$name: the host stays" cmp -s "$tmp/build-1" "$app/$host"
    check "$name: and is proven" proven "$pid"
}

bin=$tmp/bin
mkdir "$bin"
# Another volume: the state directory's device is not the app's.
cat > "$bin/stat" <<'S'
#!/bin/sh
case "$*" in *oso-session-host) echo 1 ;; *) echo 2 ;; esac
S
chmod +x "$bin/stat"
fresh volume
put 1
start
PATH=$bin:$PATH refused "another volume" "on another volume"

fresh link
put 1
start
mkdir -p "$OSO_STATE_DIR/browser"
ln -s "$tmp/elsewhere" "$kept"
refused "kept/ is a link" "is not a directory"

fresh locked
put 1
start
mkdir -p "$kept"
chmod 500 "$OSO_STATE_DIR/browser"
refused "browser/ cannot be written" "could not be made" late
chmod 700 "$OSO_STATE_DIR/browser"

fresh full
put 1
start
mkdir -p "$kept"
cat > "$bin/mv" <<'S'
#!/bin/sh
case "$*" in *"/kept/"*) exit 1 ;; esac
exec /bin/mv "$@"
S
chmod +x "$bin/mv"
rm "$bin/stat"
PATH=$bin:$PATH refused "a second rename that fails" "could not be moved" late
check "nothing half-made is left" same "$(find "$OSO_STATE_DIR/browser" -name '*oso-*')" ""

# lsof that cannot tell: in use.
rm "$bin/mv"
printf '#!/bin/sh\necho "lsof: it broke" >&2\nexit 1\n' > "$bin/lsof"
chmod +x "$bin/lsof"
fresh unknown
put 1
PATH=$bin:$PATH said=$(PATH=$bin:$PATH "$script" keep "$app")
check "when lsof fails, the host is kept" same "$said" unknown
PATH=$bin:$PATH "$script" sweep
check "and not swept" kept_are 1

echo "$runs checks"
exit "$failed"
