#!/usr/bin/env bash
# Tests browser-bundle.sh's choice of a self-built CEF for a dist (ADR 0266): `self-choice`, and
# `fetch-with` taking a self-built tarball from OSO_CEF_SELF_DIR; an install's check of a kept
# tarball against the self-built line or the list (`verified-with`, ADR 0271); and the
# cef-source `assemble` writes; on made-up lists and made-up tarballs. Fetches nothing from the
# network: no test reaches the CDN's branch.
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

# --- verified-with: an install of a kept tarball (ADR 0271) --------------------------------
# A kept build of `own` as the updater keeps it, and a CDN build of the same version.
mkdir -p "$tmp/kept/$own" "$tmp/cdn-kept/$own" "$tmp/fx2/$dist/Release/$framework/Libraries"
cp "$tmp/self/$dist.tar.bz2" "$tmp/kept/$own/"
cp -R "$tmp/fx/$dist" "$tmp/fx2/"
echo other > "$tmp/fx2/$dist/Release/$framework/Resources"
tar -cjf "$tmp/cdn-kept/$own/$dist.tar.bz2" -C "$tmp/fx2" "$dist"
cdn_size=$(stat -f %z "$tmp/cdn-kept/$own/$dist.tar.bz2")
cdn_sha=$(shasum -a 256 "$tmp/cdn-kept/$own/$dist.tar.bz2" | cut -d ' ' -f 1)
printf 'cef %s 13300 15800 https://cef-builds.spotifycdn.com/%s.tar.bz2 %s %s 2026-11-25T05:31:04Z 2026-11-30T13:06:40Z\n' \
    "$own" "${dist//+/%2B}" "$cdn_size" "$cdn_sha" > "$tmp/cdn-own.txt"

# installed NAME STATUS STDERR-PART KEPT LIST SELF_LIST: `verified-with` in a new WORK.
installed() {
    local name=$1 status=$2 err=$3 kept=$4 list=$5 selfs=$6 work=$tmp/work-$((runs + 1)) out=""
    [ "$status" != 0 ] || out="$work/x/$dist/Release/$framework"
    expect "$name" "$status" "$out" "$err" \
        bash "$script" verified-with "$tmp/$kept/$own" "$work" "$tmp/$list" "$tmp/$selfs"
}
# source_is NAME WANTED: the last run's WORK/cef-source.
source_is() {
    local got
    got=$(cat "$tmp/work-$runs/cef-source" 2>/dev/null || true)
    runs=$((runs + 1))
    if [ "$got" = "$2" ]; then echo "ok   $1"; else echo "FAIL $1: [$got]"; failed=1; fi
}
installed "a kept self-built build: its line, no list" 0 "is self-built" kept none.txt live.txt
self_work=$tmp/work-$runs
source_is "its cef-source says self" "self $sha"
installed "its line expired: installed, with a warning" 0 "line expired on 2000-01-01" \
    kept none.txt gone.txt
write old-api.txt "$(self_line "$own" 13300 15600 "$size" "$sha" 2999-12-31)"
installed "its line serves another API: refused" 1 "serves API versions 13300 to 15600" \
    kept none.txt old-api.txt
installed "a CDN build of the same version: the list's" 0 "checking it against the builds list" \
    cdn-kept cdn-own.txt live.txt
cdn_work=$tmp/work-$runs
source_is "its cef-source says cdn" "cdn"
installed "a CDN build, no line: the list's" 0 "matches the builds list" cdn-kept cdn-own.txt none.txt
installed "a self-built build the list lacks, no line: refused" 1 "0 lines for CEF $own" \
    kept cdn.txt none.txt

# --- assemble: cef-source beside the framework --------------------------------------------
cp /usr/bin/true "$tmp/helper"
# assembled NAME WORK WANTED: assemble with WORK's framework, and the bundle's cef-source.
assembled() {
    local app=$tmp/app-$runs/oso.app got
    runs=$((runs + 1))
    mkdir -p "$app/Contents/Resources"
    echo "self $(printf '%064d' 7)" > "$app/Contents/Resources/cef-source"
    if bash "$script" assemble "$app" "$tmp/helper" 0.1.0 "$2/x/$dist/Release/$framework" \
        2> "$tmp/err"; then
        got=$(cat "$app/Contents/Resources/cef-source" 2>/dev/null || echo none)
    else
        got="failed: $(cat "$tmp/err")"
    fi
    if [ "$got" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: [$got]"; failed=1; fi
}
assembled "a self-built framework: the bundle says self" "$self_work" "self $sha"
assembled "a CDN framework: the bundle says cdn" "$cdn_work" "cdn"
echo "self ../../x" > "$cdn_work/cef-source"
assembled "a cef-source not in its format: none, not the old one" "$cdn_work" "none"

exit "$failed"
