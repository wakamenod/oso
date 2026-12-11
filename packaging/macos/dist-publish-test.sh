#!/usr/bin/env bash
# Tests dist-publish.sh's `index-add` on sample indexes (ADR 0211), and how it calls ssh to
# take the zip. Publishes nothing and reaches no network; `just script-tests` runs it, and so `just ci`.
set -euo pipefail

case "$(uname -s)" in
    Darwin | Linux) ;;
    *) echo "skip dist-publish-test.sh: dist-publish runs on macOS"; exit 0 ;;
esac

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
failed=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cef=146.0.6+gabcdef0+chromium-146.0.7680.65
sha=$(printf 'a%.0s' {1..64})
line() { echo "dist $1 0.1.0 $cef ${2:-157286400} $sha ${3:-123456} 2026-12-02"; }

index() {
    local name=$1
    shift
    printf '%s\n' "$@" > "$tmp/$name"
}

runs=0
# expect NAME STATUS STDOUT STDERR-PART INDEX LINE
expect() {
    local name=$1 status=$2 out=$3 err=$4 index=$5 new=$6 got_out got_err got_status=0
    runs=$((runs + 1))
    got_out=$(bash "$here/dist-publish.sh" index-add "$index" "$new" 2>"$tmp/err") \
        || got_status=$?
    got_err=$(cat "$tmp/err")
    if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
        || [[ "$got_err" != *"$err"* ]]; then
        echo "FAIL $name: status $got_status, stdout [$got_out], stderr [$got_err]"
        failed=1
    else
        echo "ok   $name"
    fi
}

index good "oso-dists 1" "$(line 3)" "$(line 7)"
index header "oso-dists 1"
expect "added to an index" 0 "oso-dists 1
$(line 3)
$(line 7)
$(line 8)" "" "$tmp/good" "$(line 8)"
expect "added to an index of no build" 0 "oso-dists 1
$(line 1)" "" "$tmp/header" "$(line 1)"
expect "the first, with no index yet" 0 "oso-dists 1
$(line 1)" "" "" "$(line 1)"
expect "the largest size" 0 "oso-dists 1
$(line 1 629145600)" "" "" "$(line 1 629145600)"

expect "the same N" 1 "" "dist-7 is not above dist-7" "$tmp/good" "$(line 7)"
expect "a lower N" 1 "" "dist-5 is not above dist-7" "$tmp/good" "$(line 5)"
expect "a size past 600 MiB" 1 "" "size is past" "$tmp/good" "$(line 8 629145601)"
expect "N with a leading zero" 1 "" "the new line does not fit" "$tmp/good" "$(line 08)"
expect "N of ten digits" 1 "" "the new line does not fit" "$tmp/good" "$(line 1234567890)"
expect "an upper-case SHA-256" 1 "" "the new line does not fit" "$tmp/good" \
    "dist 8 0.1.0 $cef 1 $(printf 'A%.0s' {1..64}) 1 2026-12-02"
expect "a short SHA-256" 1 "" "the new line does not fit" "$tmp/good" \
    "dist 8 0.1.0 $cef 1 abc 1 2026-12-02"
expect "a CEF that is no CEF version" 1 "" "the new line does not fit" "$tmp/good" \
    "dist 8 0.1.0 146.0.6 1 $sha 1 2026-12-02"
expect "a version with a letter" 1 "" "the new line does not fit" "$tmp/good" \
    "dist 8 0.1.0a $cef 1 $sha 1 2026-12-02"
expect "no asset" 1 "" "the new line does not fit" "$tmp/good" \
    "dist 8 0.1.0 $cef 1 $sha 0 2026-12-02"
expect "a date in another form" 1 "" "the new line does not fit" "$tmp/good" \
    "dist 8 0.1.0 $cef 1 $sha 1 2026/12/02"
expect "a field too many" 1 "" "the new line does not fit" "$tmp/good" "$(line 8) x"
expect "two spaces" 1 "" "the new line does not fit" "$tmp/good" \
    "dist  8 0.1.0 $cef 1 $sha 1 2026-12-02"

index noheader "$(line 3)"
expect "an index with no header" 1 "" "does not start with 'oso-dists 1'" "$tmp/noheader" "$(line 8)"
index badline "oso-dists 1" "$(line 3)" "dist 4 x"
expect "an index with a bad line" 1 "" "a line of the index does not fit" "$tmp/badline" "$(line 8)"
index unordered "oso-dists 1" "$(line 7)" "$(line 3)"
expect "an index out of order" 1 "" "dist-3 is not above dist-7 in the index" "$tmp/unordered" "$(line 8)"
index repeated "oso-dists 1" "$(line 3)" "$(line 3)"
expect "an index with N twice" 1 "" "dist-3 is not above dist-3 in the index" "$tmp/repeated" "$(line 8)"
index bigsize "oso-dists 1" "$(line 3 629145601)"
expect "an index with a size past 600 MiB" 1 "" "dist-3's size is past" "$tmp/bigsize" "$(line 8)"
printf 'oso-dists 1\n%s' "$(line 3)" > "$tmp/nonewline"
expect "an index with no last newline" 1 "" "does not end with a newline" "$tmp/nonewline" "$(line 8)"
printf 'oso-dists 1\r\n' > "$tmp/crlf"
expect "an index with a carriage return" 1 "" "not printable ASCII" "$tmp/crlf" "$(line 8)"
printf 'oso-dists 1\n%s\t\n' "$(line 3)" > "$tmp/tab"
expect "an index with a tab" 1 "" "not printable ASCII" "$tmp/tab" "$(line 8)"
: > "$tmp/empty"
expect "an empty index" 1 "" "the index is empty" "$tmp/empty" "$(line 8)"
expect "no index file" 1 "" "no index at $tmp/none" "$tmp/none" "$(line 8)"

# An index just under 64 KiB takes no line that would pass it.
echo "oso-dists 1" > "$tmp/full"
n=1
while [ $(($(wc -c < "$tmp/full") + ${#cef} + 120)) -le 65536 ]; do
    line "$n" >> "$tmp/full"
    n=$((n + 1))
done
expect "an index that would pass 64 KiB" 1 "" "would be past 65536 bytes" "$tmp/full" \
    "$(line "$n" 629145600 99999999999999999999)"
head -c 65537 /dev/zero | tr '\0' 'x' > "$tmp/huge"
expect "an index past 64 KiB" 1 "" "the index is past 65536 bytes" "$tmp/huge" "$(line 8)"

# The zip's download: stand-ins for ssh, which records its options and sends no zip, and gh.
# The publish stops at check-zip, as what ssh sent is no zip: before anything is published.
if [ "$(uname -s)" = Darwin ]; then
    mkdir "$tmp/bin"
    printf '#!/bin/bash\necho "$*" > "%s/ssh-args"\necho not a zip\n' "$tmp" > "$tmp/bin/ssh"
    printf '#!/bin/bash\nexit 1\n' > "$tmp/bin/gh"
    chmod +x "$tmp/bin/ssh" "$tmp/bin/gh"
    get() {
        rm -f "$tmp/ssh-args"
        PATH="$tmp/bin:$PATH" XDG_CONFIG_HOME=$tmp/config OSO_DIST_HOST=dist@host \
            OSO_DIST_REPOSITORY=owner/dists "$@" \
            > "$tmp/get-out" 2>&1 || true
    }
    get_check() {
        runs=$((runs + 1))
        if [ "$(cat "$tmp/ssh-args" 2>/dev/null)" = "$2" ] && grep -q "is not a zip zipinfo can list" "$tmp/get-out"; then
            echo "ok   $1"
        else
            echo "FAIL $1: ssh [$(cat "$tmp/ssh-args" 2>/dev/null)], output [$(cat "$tmp/get-out")]"
            failed=1
        fi
    }
    # At a terminal (a pseudo-terminal as stdin), the login key may ask for its passphrase.
    get python3 -I -c 'import os, subprocess, sys
_, tty = os.openpty()
sys.exit(subprocess.call(sys.argv[1:], stdin=tty))' bash "$here/dist-publish.sh" publish 2
    get_check "get at a terminal: ssh may ask for the passphrase" "-n -T -o BatchMode=no dist@host get dist-2"
    get bash "$here/dist-publish.sh" publish 2 < /dev/null
    get_check "get with no terminal: BatchMode" "-n -T -o BatchMode=yes dist@host get dist-2"
fi

exit "$failed"
