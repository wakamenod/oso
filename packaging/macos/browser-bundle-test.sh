#!/usr/bin/env bash
# Tests browser-bundle.sh's choice of a self-built CEF for a dist (ADR 0266): `self-choice`, and
# `fetch-with` taking a self-built tarball from OSO_CEF_SELF_DIR, on made-up lists and a
# made-up tarball. Fetches nothing from the network: no test reaches the CDN's branch.
# `just script-tests` runs it, and so `just ci`.
set -euo pipefail

# bsdtar's options and BSD stat, as the script itself needs.
[ "$(uname -s)" = Darwin ] || { echo "skip browser-bundle-test.sh: the browser is macOS only"; exit 0; }

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
script=$here/browser-bundle.sh
failed=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset OSO_CEF_SELF_DIR

cdn=158.0.6+g23f1736+chromium-158.0.8127.89
own=160.0.3+g958fac9+chromium-160.0.8195.7
newer=160.0.9+g1234abc+chromium-160.0.8195.20
framework="Chromium Embedded Framework.framework"

# A minimal distribution of `own` holding a framework as `extract` takes it.
dist=cef_binary_${own}_macosarm64_minimal
mkdir -p "$tmp/fx/$dist/Release/$framework/Libraries" "$tmp/fx/$dist/include"
echo library > "$tmp/fx/$dist/Release/$framework/Chromium Embedded Framework"
echo sandbox > "$tmp/fx/$dist/Release/$framework/Libraries/libcef_sandbox.dylib"
echo header > "$tmp/fx/$dist/include/cef_version.h"
mkdir "$tmp/self"
tar -cjf "$tmp/self/$dist.tar.bz2" -C "$tmp/fx" "$dist"
size=$(stat -f %z "$tmp/self/$dist.tar.bz2")
sha=$(shasum -a 256 "$tmp/self/$dist.tar.bz2" | cut -d ' ' -f 1)

# The CDN's list, with `cdn` alone; no test fetches its tarball.
cdn_line() {
    printf 'cef %s 13300 15800 https://cef-builds.spotifycdn.com/cef_binary_%s_macosarm64_minimal.tar.bz2 1000 %064d 2026-11-25T05:31:04Z 2026-11-30T13:06:40Z\n' \
        "$1" "${1//+/%2B}" 0
}
cdn_line "$cdn" > "$tmp/cdn.txt"

# self_line VERSION API_MIN API_LAST SIZE SHA EXPIRES
self_line() {
    printf 'self %s %s %s cef_binary_%s_macosarm64_minimal.tar.bz2 %s %s 2026-12-11T09:00:00Z %s\n' \
        "$1" "$2" "$3" "$1" "$4" "$5" "$6"
}
# A list of one line, in a file of its own: write NAME LINE...
write() {
    local name=$1
    shift
    { echo "# a comment"; echo; printf '%s\n' "$@"; } > "$tmp/$name"
}
live=$(self_line "$own" 13300 15800 "$size" "$sha" 2999-12-31)

runs=0
# expect NAME STATUS STDOUT STDERR-PART COMMAND...
expect() {
    local name=$1 status=$2 out=$3 err=$4 got_out got_status=0
    shift 4
    runs=$((runs + 1))
    got_out=$("$@" 2>"$tmp/err") || got_status=$?
    if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
        || [[ "$(cat "$tmp/err")" != *"$err"* ]]; then
        echo "FAIL $name: status $got_status, stdout [$got_out], stderr [$(cat "$tmp/err")]"
        failed=1
    else
        echo "ok   $name"
    fi
}
# shellcheck disable=SC2329 # run by expect
choice() { bash "$script" self-choice "$tmp/$1" 15800 "$2" 2026-12-12; }
# shellcheck disable=SC2329 # run by expect
chosen_file() { choice "$@" | cut -d ' ' -f 2; }

# --- self-choice -------------------------------------------------------------------------
write live.txt "$live"
expect "a newer self-built build is chosen" 0 "$own $dist.tar.bz2 $size $sha" "" choice live.txt "$cdn"
expect "no self-built list" 0 "" "" choice none.txt "$cdn"
expect "the CDN as new: the CDN's, with a warning" 0 "" "remove $own's line" choice live.txt "$own"
expect "the CDN newer: the CDN's" 0 "" "remove $own's line" choice live.txt "$newer"
write other-api.txt "$(self_line "$own" 13300 15600 "$size" "$sha" 2999-12-31)"
expect "another API range: the CDN's" 0 "" "" choice other-api.txt "$cdn"
write two.txt "$live" "$(self_line "$newer" 13300 15800 1 "$sha" 2999-12-31)"
expect "the newest of two" 0 "cef_binary_${newer}_macosarm64_minimal.tar.bz2" "" \
    chosen_file two.txt "$cdn"
write expired.txt "$(self_line "$own" 13300 15800 "$size" "$sha" 2026-12-11)"
expect "expired, the CDN older: refused" 1 "" "expired on 2026-12-11" choice expired.txt "$cdn"
expect "expired, the CDN as new: the CDN's" 0 "" "remove $own's line" choice expired.txt "$own"
write today.txt "$(self_line "$own" 13300 15800 "$size" "$sha" 2026-12-12)"
expect "its last day: chosen" 0 "$own $dist.tar.bz2 $size $sha" "" choice today.txt "$cdn"
write cef-kind.txt "$(cdn_line "$own")"
expect "a CDN line: refused" 1 "" "not in its format" choice cef-kind.txt "$cdn"
write odd-name.txt "${live/$dist/cef_binary_${newer}_macosarm64_minimal}"
expect "a file name not its version's: refused" 1 "" "not its tarball" choice odd-name.txt "$cdn"
write twice.txt "$live" "$live"
expect "two lines of a version: refused" 1 "" "two lines for CEF $own" choice twice.txt "$cdn"
write upper.txt "${live/$sha/$(tr a-f A-F <<< "$sha")}"
expect "an upper-case SHA-256: refused" 1 "" "not in its format" choice upper.txt "$cdn"
printf 'self caf\xc3\xa9\n' > "$tmp/utf8.txt"
expect "not ASCII: refused" 1 "" "printable ASCII" choice utf8.txt "$cdn"

# --- fetch-with ---------------------------------------------------------------------------
n=$((runs + 1))
taken="$tmp/work-$n/x/$dist/Release/$framework"
expect "taken from OSO_CEF_SELF_DIR" 0 "$taken" "taking the self-built CEF $own" \
    env OSO_CEF_SELF_DIR="$tmp/self" bash "$script" fetch-with "$tmp/work-$n" "$tmp/cdn.txt" \
    "$tmp/live.txt"
if [ "$(cat "$tmp/work-$n/cef-source" 2>/dev/null)" = "self $sha" ] \
    && [ -f "$taken/Libraries/libcef_sandbox.dylib" ]; then
    echo "ok   cef-source says self, and the framework is whole"
else
    echo "FAIL cef-source or the framework: [$(cat "$tmp/work-$n/cef-source" 2>/dev/null)]"
    failed=1
fi

# fetch_in NAME STATUS STDERR-PART LIST [OSO_CEF_SELF_DIR]
fetch_in() {
    local name=$1 status=$2 err=$3 list=$4 dir=${5-$tmp/self}
    expect "$name" "$status" "" "$err" \
        env ${dir:+OSO_CEF_SELF_DIR="$dir"} bash "$script" fetch-with "$tmp/work-$((runs + 1))" \
        "$tmp/cdn.txt" "$tmp/$list"
}
fetch_in "no OSO_CEF_SELF_DIR: refused" 1 "OSO_CEF_SELF_DIR alone" live.txt ""
fetch_in "a relative OSO_CEF_SELF_DIR: refused" 1 "not the absolute path" live.txt self
ln -s "$tmp/self" "$tmp/self-link"
fetch_in "OSO_CEF_SELF_DIR a link: refused" 1 "not the absolute path" live.txt "$tmp/self-link"
mkdir "$tmp/empty"
fetch_in "no tarball: refused" 1 "holds no $dist.tar.bz2" live.txt "$tmp/empty"
mkdir "$tmp/linked"
ln -s "$tmp/self/$dist.tar.bz2" "$tmp/linked/$dist.tar.bz2"
fetch_in "the tarball a link: refused" 1 "holds no $dist.tar.bz2" live.txt "$tmp/linked"
write wrong-sha.txt "$(self_line "$own" 13300 15800 "$size" "$(printf '%064d' 1)" 2999-12-31)"
fetch_in "another SHA-256: refused" 1 "not that of packaging/cef/self-builds.txt" wrong-sha.txt
write wrong-size.txt "$(self_line "$own" 13300 15800 $((size + 1)) "$sha" 2999-12-31)"
fetch_in "another size: refused" 1 "not the $((size + 1)) of packaging/cef/self-builds.txt" wrong-size.txt
write gone.txt "$(self_line "$own" 13300 15800 "$size" "$sha" 2000-01-01)"
fetch_in "expired: refused" 1 "expired on 2000-01-01" gone.txt

exit "$failed"
