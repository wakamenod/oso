#!/usr/bin/env bash
# Tests dist-publish.sh's `index-add` on sample indexes (ADR 0211), and how it calls ssh to
# take the zip; `cef-index-add` on samples and `cef` against a stand-in gh (ADR 0271).
# Publishes nothing and reaches no network; `just script-tests` runs it, and so `just ci`.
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

# --- cef-self.txt (ADR 0271): cef-index-add on sample indexes.
own=160.0.2+g958fac9+chromium-160.0.8195.7
sha_b=$(printf 'b%.0s' {1..64})
cef_line() { echo "self ${1:-$own} ${2:-143729714} ${3:-$sha} ${4:-123456} 2026-12-12"; }
cef_expect() {
    local name=$1 status=$2 out=$3 err=$4 index=$5 new=$6 got_out got_err got_status=0
    runs=$((runs + 1))
    got_out=$(bash "$here/dist-publish.sh" cef-index-add "$index" "$new" 2>"$tmp/err") \
        || got_status=$?
    got_err=$(cat "$tmp/err")
    if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
        || [[ "$got_err" != *"$err"* ]]; then
        echo "FAIL cef-index-add: $name: status $got_status, stdout [$got_out], stderr [$got_err]"
        failed=1
    else
        echo "ok   cef-index-add: $name"
    fi
}
index cef-good "oso-cef-self 1" "$(cef_line)"
cef_expect "the first, with no index yet" 0 "oso-cef-self 1
$(cef_line)" "" "" "$(cef_line)"
cef_expect "a renewal of the same version" 0 "oso-cef-self 1
$(cef_line)
$(cef_line "$own" 1 "$sha_b")" "" "$tmp/cef-good" "$(cef_line "$own" 1 "$sha_b")"
cef_expect "the same SHA-256 again" 1 "" "lists the SHA-256 $sha already" "$tmp/cef-good" "$(cef_line "$own" 1)"
cef_expect "the largest size" 0 "oso-cef-self 1
$(cef_line "$own" 419430400)" "" "" "$(cef_line "$own" 419430400)"
cef_expect "a size past 400 MiB" 1 "" "size is past 419430400" "" "$(cef_line "$own" 419430401)"
cef_expect "an upper-case SHA-256" 1 "" "the new line does not fit" "" \
    "$(cef_line "$own" 1 "$(printf 'A%.0s' {1..64})")"
cef_expect "no CEF version" 1 "" "the new line does not fit" "" "$(cef_line 160.0.2)"
cef_expect "asset 0" 1 "" "the new line does not fit" "" "$(cef_line "$own" 1 "$sha" 0)"
cef_expect "a dists.txt line" 1 "" "the new line does not fit" "" "$(line 1)"
index cef-noheader "$(cef_line)"
cef_expect "an index with no header" 1 "" "does not start with 'oso-cef-self 1'" "$tmp/cef-noheader" \
    "$(cef_line "$own" 1 "$sha_b")"
index cef-dists "oso-dists 1"
cef_expect "dists.txt in its place" 1 "" "does not start with 'oso-cef-self 1'" "$tmp/cef-dists" \
    "$(cef_line "$own" 1 "$sha_b")"
index cef-twice "oso-cef-self 1" "$(cef_line)" "$(cef_line "$own" 1)"
cef_expect "an index with a SHA-256 twice" 1 "" "lists the SHA-256 $sha twice" "$tmp/cef-twice" \
    "$(cef_line "$own" 1 "$sha_b")"
printf 'oso-cef-self 1\n%s' "$(cef_line)" > "$tmp/cef-nonewline"
cef_expect "an index with no last newline" 1 "" "does not end with a newline" "$tmp/cef-nonewline" \
    "$(cef_line "$own" 1 "$sha_b")"

# --- `cef`, whole runs against a stand-in gh that keeps a private repository in $G:
# cef-self.txt with its blob, and each release as a folder. Reaches no GitHub.
if [ "$(uname -s)" = Darwin ]; then
    G=$tmp/gh
    export G
    mkdir "$tmp/gbin"
    cat > "$tmp/gbin/gh" <<'EOF'
#!/bin/bash
echo "gh $*" >> "$G/calls"
next_id() { local n; n=$(( $(cat "$G/ids" 2>/dev/null || echo 0) + 1 )); echo "$n" > "$G/ids"; echo "$n"; }
case "$1 $2" in
    "api -X")
        path=$4 sha="" content=""
        shift 4
        while [ $# -gt 0 ]; do
            case $1 in
                -f) case $2 in content=*) content=${2#content=} ;; sha=*) sha=${2#sha=} ;; esac; shift 2 ;;
                *) shift ;;
            esac
        done
        [ "$path" = repos/owner/dists/contents/cef-self.txt ] || exit 1
        [ ! -e "$G/put.fail" ] || { echo "gh: Server Error (HTTP 500)" >&2; exit 1; }
        if [ -f "$G/index" ]; then
            [ "$sha" = "$(cat "$G/index.sha")" ] || { echo "gh: sha does not match (HTTP 409)" >&2; exit 1; }
        else
            [ -z "$sha" ] || { echo "gh: no such file (HTTP 422)" >&2; exit 1; }
        fi
        printf '%s' "$content" | base64 -D > "$G/index"
        shasum "$G/index" | cut -c 1-40 > "$G/index.sha"
        cat "$G/index.sha" ;;
    "api repos/owner/dists/contents/cef-self.txt")
        [ -f "$G/index" ] || {
            echo '{"message":"Not Found","status":"404"}'
            echo "gh: Not Found (HTTP 404)" >&2
            exit 1
        }
        if [ "$4" = .content ]; then base64 -i "$G/index"; else echo "$(cat "$G/index.sha") base64"; fi ;;
    "api repos/owner/dists/releases/"*)
        id=${2##*/}
        for r in "$G"/releases/*/; do
            [ "$(cat "$r/id")" = "$id" ] || continue
            echo "$((id * 10)) $(cat "$r/name") $(cat "$r/size") $(cat "$r/digest")"
            exit 0
        done
        exit 1 ;;
    "release view")
        [ -d "$G/releases/$3" ] || { echo "release not found" >&2; exit 1; }
        cat "$G/releases/$3/id" ;;
    "release create")
        r=$G/releases/$3
        mkdir -p "$r"
        next_id > "$r/id"
        basename "$4" > "$r/name"
        stat -f %z "$4" > "$r/size"
        if [ -e "$G/no-digest" ]; then echo none; elif [ -e "$G/bad-digest" ]; then
            echo "sha256:$(printf '0%.0s' {1..64})"
        else echo "sha256:$(shasum -a 256 "$4" | cut -d ' ' -f 1)"; fi > "$r/digest"
        touch "$r/draft" ;;
    "release edit")
        [ "$6" = --draft=false ] && rm "$G/releases/$3/draft" ;;
    *) echo "gh: unexpected $*" >&2; exit 1 ;;
esac
EOF
    chmod +x "$tmp/gbin/gh"
    tb=$tmp/tarballs
    tar_name=cef_binary_${own}_macosarm64_minimal.tar.bz2
    safe_name=cef_binary_${own//+/-}_macosarm64_minimal.tar.bz2
    gone=160.0.1+g1111111+chromium-160.0.8195.1
    self_line() {
        printf 'self %s 13300 15800 cef_binary_%s_macosarm64_minimal.tar.bz2 %s %s 2026-12-11T09:00:00Z %s\n' \
            "$1" "$1" "$2" "$3" "$4"
    }
    # cef_fresh: a new repository of the stand-in, tarball folder and checkout whose list
    # names `own` (live) and `gone` (expired).
    cef_fresh() {
        rm -rf "$G" "$tb" "$tmp/cw"
        mkdir -p "$G/releases" "$tb" "$tmp/cw/packaging/cef"
        echo "a minimal distribution" > "$tb/$tar_name"
        own_size=$(stat -f %z "$tb/$tar_name")
        own_sha=$(shasum -a 256 "$tb/$tar_name" | cut -d ' ' -f 1)
        own_tag=cef-${own//+/-}-${own_sha:0:12}
        { echo "# the list"; self_line "$own" "$own_size" "$own_sha" 2999-12-31
          self_line "$gone" 1000 "$sha" 2026-12-01; } > "$tmp/cw/packaging/cef/self-builds.txt"
        git -C "$tmp/cw" init -q
        git -C "$tmp/cw" add -A
        git -C "$tmp/cw" -c user.name=t -c user.email=t@example.com commit -q -m one
    }
    cef_run() {
        (cd "$tmp/cw" && PATH="$tmp/gbin:$PATH" XDG_CONFIG_HOME=$tmp/config \
            OSO_DIST_REPOSITORY=owner/dists OSO_CEF_TARBALLS=$tb \
            bash "$here/dist-publish.sh" cef HEAD)
    }
    expect_run() {
        local name=$1 status=$2 out=$3 err=$4 got_out got_status=0
        runs=$((runs + 1))
        : > "$G/calls"
        got_out=$(cef_run 2>"$tmp/err") || got_status=$?
        printf '%s\n' "$got_out" > "$tmp/out"
        if [ "$got_status" != "$status" ] || [[ "$got_out" != *"$out"* ]] \
            || [[ "$(cat "$tmp/err")" != *"$err"* ]]; then
            echo "FAIL cef: $name: status $got_status, stdout [$got_out], stderr [$(cat "$tmp/err")]"
            failed=1
        else
            echo "ok   cef: $name"
        fi
    }
    check() {
        runs=$((runs + 1))
        if eval "$2"; then echo "ok   cef: $1"; else echo "FAIL cef: $1"; failed=1; fi
    }

    cef_fresh
    expect_run "the first publish, with no cef-self.txt yet" 0 \
        "published the self-built CEF $own: asset 10, SHA-256 $own_sha" ""
    check "cef-self.txt lists it, by its asset id" \
        "[ \"\$(cat '$G/index')\" = \"oso-cef-self 1
self $own $own_size $own_sha 10 \$(date -u +%Y-%m-%d)\" ]"
    check "one release, public, tagged by version and SHA-256, its asset named with no +" \
        "[ \"\$(ls '$G/releases')\" = '$own_tag' ] && [ ! -e '$G/releases/$own_tag/draft' ] \
            && [ \"\$(cat '$G/releases/$own_tag/name')\" = '$safe_name' ]"
    check "the index is written before the release is made public" \
        "awk '/^gh api -X PUT/ { p = NR } /^gh release edit/ { e = NR } END { exit !(p && e && p < e) }' '$G/calls'"
    check "an expired line is not published" "! grep -q '${gone//+/-}' '$G/calls'"
    check "the first write names no blob" "! grep -q ' sha=' '$G/calls'"

    expect_run "run again: published already" 0 "the self-built CEF $own (SHA-256 $own_sha) is published already" ""
    check "run again: no release made, nothing written" "! grep -q '^gh release create\\|^gh api -X' '$G/calls'"

    # A renewal: the same version, a new tarball and SHA-256.
    echo "the same sources, packaged again" > "$tb/$tar_name"
    renew_size=$(stat -f %z "$tb/$tar_name")
    renew_sha=$(shasum -a 256 "$tb/$tar_name" | cut -d ' ' -f 1)
    self_line "$own" "$renew_size" "$renew_sha" 2999-12-31 > "$tmp/cw/packaging/cef/self-builds.txt"
    git -C "$tmp/cw" -c user.name=t -c user.email=t@example.com commit -q -am renew
    blob=$(cat "$G/index.sha")
    expect_run "a renewal of the same version" 0 "published the self-built CEF $own: asset 20" ""
    check "a renewal: a second line and a second release, the first kept" \
        "[ \"\$(grep -c '^self $own ' '$G/index')\" = 2 ] && [ \"\$(ls '$G/releases' | wc -l | tr -d ' ')\" = 2 ]"
    check "a renewal: the write names the blob it read" "grep -q ' sha=$blob' '$G/calls'"

    cef_fresh
    echo "another tarball" > "$tb/$tar_name"
    expect_run "a tarball that is not its line's" 1 "" "does not have the"
    check "a tarball not its line's: no release made" "! grep -q '^gh release create' '$G/calls'"

    cef_fresh
    rm "$tb/$tar_name"
    expect_run "no tarball" 1 "" "no $tar_name in $tb (OSO_CEF_TARBALLS)"

    cef_fresh
    mkdir "$G/releases/$own_tag"
    echo 7 > "$G/releases/$own_tag/id"
    expect_run "a draft left by a failed publish" 1 "" "has a release $own_tag that cef-self.txt does not list"
    check "a draft left: no release made" "! grep -q '^gh release create' '$G/calls'"

    cef_fresh
    touch "$G/put.fail"
    expect_run "cef-self.txt cannot be written" 1 "" "could not write cef-self.txt; the draft $own_tag stays"
    check "cannot be written: the release stays a draft" "[ -e '$G/releases/$own_tag/draft' ] && [ ! -f '$G/index' ]"

    cef_fresh
    touch "$G/bad-digest"
    expect_run "GitHub's digest is another SHA-256" 1 "" "another SHA-256; the draft $own_tag stays"
    check "another digest: nothing written" "! grep -q '^gh api -X' '$G/calls' && [ -e '$G/releases/$own_tag/draft' ]"

    cef_fresh
    touch "$G/no-digest"
    expect_run "GitHub gives no digest" 0 "published the self-built CEF $own" ""

    cef_fresh
    printf 'oso-dists 1\n' > "$G/index"
    echo 0123456789abcdef0123456789abcdef01234567 > "$G/index.sha"
    expect_run "a cef-self.txt that is not one" 1 "" "does not start with 'oso-cef-self 1'"
    check "not one: no release made" "! grep -q '^gh release create' '$G/calls'"

    cef_fresh
    git -C "$tmp/cw" rm -q packaging/cef/self-builds.txt
    git -C "$tmp/cw" -c user.name=t -c user.email=t@example.com commit -q -m none
    expect_run "a commit with no self-built list" 0 "has no self-built list: nothing to publish" ""
    check "no list: GitHub is not asked" "[ ! -s '$G/calls' ]"

    cef_fresh
    self_line "$gone" 1000 "$sha" 2026-12-01 > "$tmp/cw/packaging/cef/self-builds.txt"
    git -C "$tmp/cw" -c user.name=t -c user.email=t@example.com commit -q -am expired
    expect_run "a list of expired lines only" 0 "lists no self-built CEF in use: nothing to publish" ""
    check "expired only: GitHub is not asked" "[ ! -s '$G/calls' ]"
fi

exit "$failed"
