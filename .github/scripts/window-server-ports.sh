#!/bin/sh
# Says how many Mach ports macOS's WindowServer holds, and refuses a run that opens windows
# when it holds too many. macOS kills a WindowServer that holds about 305,000: every login on
# the Mac ends, and with it the CI runners. Each window opened can leave a few ports behind,
# and only a new WindowServer gives them back.
#
#   window-server-ports.sh check   before a run: exits 1 over the limit, or with no count
#   window-server-ports.sh show    after one: says the count, and always exits 0
#
# Prints counts alone, as CI's logs are public. CursorUIViewService is macOS's too, one for
# each login, and has held most of the ports on a Mac where they grew fast. On other systems
# it says and checks nothing. `just e2e`, `e2e-remote`, `perf` and `perf-remote` run it.
set -eu

# A full e2e run has left up to 15,000 ports, so seven more fit between this and the kill.
LIMIT=200000

mode=${1:-}
case "$mode" in
    check | show) ;;
    *) echo "usage: window-server-ports.sh check|show" >&2; exit 2 ;;
esac
[ "$(uname -s)" = Darwin ] || exit 0

# The ports of every process named $1, added up; nothing if there is none or top says no
# number. top is setuid root on macOS, so this needs no sudo, also for another user's.
ports() {
    total=
    for pid in $(pgrep -x "$1" || true); do
        count=$(top -l 1 -pid "$pid" -stats pid,ports 2>/dev/null |
            awk -v pid="$pid" '$1 == pid { sub(/[-+]$/, "", $2); if ($2 ~ /^[0-9]+$/) print $2 }')
        [ -z "$count" ] || total=$((${total:-0} + count))
    done
    echo "$total"
}

# On GitHub, an error or a warning on the run's page too.
report() {
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
        echo "::$1 title=WindowServer's Mach ports::$2"
    else
        echo "$1: $2"
    fi
}

held=$(ports WindowServer)
if [ -z "$held" ]; then
    message="cannot read WindowServer's Mach ports with top"
    [ "$mode" = check ] || { report warning "$message"; exit 0; }
    report error "$message, so no window is opened"
    exit 1
fi
cursor=$(ports CursorUIViewService)
when=before
[ "$mode" = check ] || when=after
line="WindowServer holds $held Mach ports $when the run (limit $LIMIT); CursorUIViewService holds ${cursor:-none}"
echo "$line"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "- $line" >> "$GITHUB_STEP_SUMMARY"

if [ "$mode" = check ] && [ "$held" -gt "$LIMIT" ]; then
    report error "WindowServer holds $held Mach ports, over the limit of $LIMIT, so no window is opened. At about 305,000 macOS kills it and every login on this Mac ends. No code change caused this failure: log every user out and in again, or restart the Mac, then run this again."
    exit 1
fi
