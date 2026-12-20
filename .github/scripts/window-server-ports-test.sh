#!/bin/sh
# Tests window-server-ports.sh on stand-ins for uname, pgrep and top, so that it runs on every
# system and reads no real process. `just script-tests` runs it, and so `just ci`.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
cat > "$tmp/bin/uname" <<'STUB'
#!/bin/sh
echo "${FAKE_SYSTEM:-Darwin}"
STUB
cat > "$tmp/bin/pgrep" <<'STUB'
#!/bin/sh
case "$2" in
    WindowServer) [ -n "${FAKE_SERVER+set}" ] && echo 11 ;;
    CursorUIViewService) [ -n "${FAKE_CURSORS:-}" ] && printf '21\n22\n' ;;
esac
STUB
# As top prints: a summary, then the column names and the process.
cat > "$tmp/bin/top" <<'STUB'
#!/bin/sh
[ "$1 $2 $3 $5 $6" = "-l 1 -pid -stats pid,ports" ] || exit 64
case "$4" in
    11) count=$FAKE_SERVER ;;
    *) count=100 ;;
esac
printf 'Processes: 800 total\n11 99999 in a summary line of another form\n\nPID    #PORTS\n' | sed 2d
printf '%s  %s \n' "$4" "$count"
STUB
chmod +x "$tmp/bin/"*

failed=0
runs=0
# expect NAME STATUS PATTERN MODE [VARIABLE=VALUE...]: PATTERN empty means no output at all.
expect() {
    name=$1 want=$2 pattern=$3 mode=$4
    shift 4
    runs=$((runs + 1))
    status=0
    out=$(env -u GITHUB_ACTIONS -u GITHUB_STEP_SUMMARY PATH="$tmp/bin:$PATH" "$@" \
        sh "$here/window-server-ports.sh" "$mode" 2>&1) || status=$?
    if [ "$status" = "$want" ] && { [ -n "$pattern" ] || [ -z "$out" ]; } &&
        printf '%s\n' "$out" | grep -q -e "$pattern"; then
        echo "ok: $name"
    else
        failed=$((failed + 1))
        echo "FAILED: $name: status $status, not $want, or no '$pattern' in: $out"
    fi
}

expect "under the limit" 0 "holds 5000 Mach ports before the run" check FAKE_SERVER=5000
expect "at the limit" 0 "holds 200000 " check FAKE_SERVER=200000
expect "over the limit" 1 "^error: .*holds 200001 .*restart the Mac" check FAKE_SERVER=200001
expect "over it, on GitHub" 1 "^::error title=" check FAKE_SERVER=200001 GITHUB_ACTIONS=true
expect "a count top marks as grown" 0 "holds 5000 " check FAKE_SERVER=5000+
expect "over the limit after a run" 0 "holds 200001 Mach ports after" show FAKE_SERVER=200001
expect "two logins' services add up" 0 "Service holds 200$" check FAKE_SERVER=5000 FAKE_CURSORS=1
expect "no service" 0 "Service holds none$" check FAKE_SERVER=5000
expect "no WindowServer" 1 "^error: cannot read" check
expect "no number from top" 1 "^error: cannot read" check FAKE_SERVER=N/A
expect "no number after a run" 0 "^warning: cannot read" show FAKE_SERVER=N/A
expect "another system" 0 "" check FAKE_SYSTEM=Linux FAKE_SERVER=999999
expect "a wrong mode" 2 "^usage:" other FAKE_SERVER=5000
expect "a job's summary" 0 "holds 5000 " check FAKE_SERVER=5000 GITHUB_STEP_SUMMARY="$tmp/summary"
grep -q "^- WindowServer holds 5000 " "$tmp/summary" ||
    { failed=$((failed + 1)); echo "FAILED: the job's summary has no line"; }

[ "$failed" = 0 ] || { echo "window-server-ports-test.sh: $failed of $runs failed"; exit 1; }
echo "window-server-ports-test.sh: $runs passed"
