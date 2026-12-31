#!/usr/bin/env bash
# The browser's part of oso.app (ADR 0206): CEF's framework and the two helper apps in
# Contents/Frameworks, signed from the inside out with the entitlements of ADR 0206's table.
# `just install` with OSO_BROWSER=1, `just dev-bundle` and `just cef-unpack` call it:
#
#   browser-bundle.sh unpack TARBALL SHA256
#       Checks TARBALL's SHA-256 and that it holds a framework as `verified` takes it, and keeps
#       it as browser/cef/<version>/<dist>.tar.bz2 under oso's state directory, with
#       source.sha256. Nothing extracted is kept.
#   browser-bundle.sh newest
#       Prints the newest version directory under the state directory's browser/cef/ that holds
#       its tarball and is not named in cef/bad, or nothing.
#   browser-bundle.sh verified CEF_DIR WORK [self]
#       Copies CEF_DIR's tarball into the new directory WORK and checks the copy's size and
#       SHA-256: against the line of the checkout's packaging/cef/self-builds.txt when that
#       line gives the copy's SHA-256, a build oso's maintainers made (ADR 0266, ADR 0271),
#       with a warning once the line has expired; otherwise against the builds list's line for
#       its version, fetched afresh. It writes WORK/cef-source, `self SHA256` or `cdn`, extracts
#       the framework from the copy only, and prints the framework's path. Refuses on any
#       mismatch. `self`, which `just dev-bundle` passes,
#       changes nothing now: every install takes a self-built build the checkout names.
#   browser-bundle.sh verified-with CEF_DIR WORK LIST SELF_LIST
#       `verified` with the builds list LIST and the self-built list SELF_LIST in place of the
#       fetched list and the checkout's, for browser-bundle-test.sh.
#   browser-bundle.sh fetch WORK
#       For `just dist` (ADR 0205), which reads no state directory: fetches the builds list
#       afresh into the new directory WORK, takes the newest build that serves oso's API
#       version, fetches its tarball from the list's address with the list's limits, checks its
#       size and SHA-256 against its line, extracts the framework, and prints its path. When the
#       checkout's self-builds.txt names a build that serves oso's API version, is newer than
#       that one and has not expired, it takes that build instead, from OSO_CEF_SELF_DIR alone,
#       and refuses without it (ADR 0266). It writes WORK/cef-source: `cdn`, or `self SHA256`.
#   browser-bundle.sh fetch-with WORK LIST SELF_LIST
#       `fetch` with the builds list LIST and the self-built list SELF_LIST in place of the
#       fetched list and the checkout's, for browser-bundle-test.sh.
#   browser-bundle.sh self-choice SELF_LIST API CDN_VERSION TODAY
#       The self-built build `fetch` would take, as `version file size sha256`, or nothing, with
#       CDN_VERSION the CDN's newest build serving API, on the day TODAY (YYYY-MM-DD), for
#       browser-bundle-test.sh.
#   browser-bundle.sh assemble APP HELPER VERSION [FRAMEWORK]
#       Puts the two helper apps, made of the executable HELPER, into APP's Contents/Frameworks,
#       and FRAMEWORK, as `verified` or `fetch` printed it, beside them when given, with the CEF
#       version it came from in Contents/Resources/cef-version, which oso reads (ADR 0206, B7b),
#       and where it came from, as their WORK/cef-source says, in Contents/Resources/cef-source
#       (ADR 0266, ADR 0271), which oso shows and trusts for nothing.
#   browser-bundle.sh sign APP IDENTITY none|secure [keep-framework]
#       Signs APP from the inside out with IDENTITY (`-` for ad hoc), with no timestamp or a
#       secure one, the framework too unless told to keep its signature, and the view helper
#       and the session host as app-bundle.sh does (ADR 0231, ADR 0312), and prints the kind:
#       ad-hoc, local or developer-id.
#   browser-bundle.sh check APP
#       Fails unless every Mach-O in APP has the hardened runtime and exactly the entitlements
#       of the table for APP's kind of signature, and the view helper and the session host none
#       (ADR 0231, ADR 0312).
#
# The state directory is oso's (ADR 0146): $OSO_STATE_DIR when it is an absolute path, else
# ~/Library/Application Support/oso. Nothing in it is trusted when signing: what is signed comes
# from a copy of a tarball whose size and SHA-256 the builds list, fetched afresh, gives.
#
# The identity's name is never printed: a Developer ID's holds the person's name and Team ID.
set -euo pipefail

framework_name="Chromium Embedded Framework.framework"
helpers=("oso Helper" "oso Helper (Renderer)")
id=io.github.wakamenod.oso
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# The builds list (packaging/cef/README.md), the trust anchor of what an install signs, and the
# rules its fetch shares with oso's updater: HTTPS only, no redirect elsewhere, 1 MiB, 60 s.
list_url=https://raw.githubusercontent.com/wakamenod/oso/cef-builds/cef-builds.txt
# A CEF version as Spotify's index and the builds list name it (packaging/cef/list.py).
version_re='[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\+g[0-9a-f]{7,40}\+chromium-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5}'

time_re='[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z'
# An entry of the list, format 1, as list.py and the workflow check it.
line_re="^cef ($version_re) ([0-9]{5}) ([0-9]{5}) (https://cef-builds\\.spotifycdn\\.com/[A-Za-z0-9._%-]+\\.tar\\.bz2) ([0-9]{1,9}) ([0-9a-f]{64}) $time_re $time_re\$"
# The builds oso's maintainers made (ADR 0266), read from the checkout, never fetched: a dist,
# built from a dist-N tag the author signed, and an install of a kept tarball that a line gives
# (ADR 0271), the very file compiled into the oso it installs. A line as list.py's
# SELF_LINE_RE: version, API range, file name, size, SHA-256, when built, and the last day it
# may be taken.
self_list=$here/../cef/self-builds.txt
self_re="^self ($version_re) ([0-9]{5}) ([0-9]{5}) (cef_binary_[A-Za-z0-9.+_-]+\\.tar\\.bz2) ([0-9]{1,9}) ([0-9a-f]{64}) $time_re ([0-9]{4}-[0-9]{2}-[0-9]{2})\$"

# oso's state directory, as `oso_platform::privacy::state_dir` finds it on macOS.
state_dir() {
    case "${OSO_STATE_DIR:-}" in
        /*) echo "$OSO_STATE_DIR" ;;
        *) echo "$HOME/Library/Application Support/oso" ;;
    esac
}

die() {
    echo "error: $*" >&2
    exit 1
}

# Makes `dir` mode 0700 if missing; refuses a link or anything but a directory.
private_dir() {
    local dir=$1
    [ ! -L "$dir" ] || die "$dir is a symbolic link"
    [ -e "$dir" ] || mkdir -m 700 "$dir"
    [ -d "$dir" ] || die "$dir is not a directory"
    chmod 700 "$dir"
}

# Fails if anything under `dir` is not a plain file or directory, or is a file with other names.
plain_tree() {
    local dir=$1 odd
    odd=$(find "$dir" \( ! -type f ! -type d \) -o \( -type f -links +1 \))
    [ -z "$odd" ] || die "$dir holds links or special files: $odd"
}

# The distribution's name for `version`, which names its tarball and its top directory.
dist_of() {
    echo "cef_binary_$1_macosarm64_minimal"
}

# Extracts the framework from the tarball `source` into the new directory `out`, refusing
# anything but plain files and directories, and prints the framework's path. The top directory
# must be `dist`.
extract() {
    local source=$1 out=$2 dist=$3
    mkdir "$out"
    # Only the framework. bsdtar strips leading slashes, refuses `..` and does not extract
    # through a link; `plain_tree` then refuses any link at all.
    tar -xjf "$source" -C "$out" --no-same-owner --no-xattrs --no-acls --no-fflags \
        --no-mac-metadata --include="*/Release/$framework_name" \
        --include="*/Release/$framework_name/*"
    plain_tree "$out"
    local tops=("$out"/*)
    [ "${#tops[@]}" -eq 1 ] && [ "${tops[0]}" = "$out/$dist" ] \
        || die "the tarball does not hold the framework under $dist/ alone"
    local framework="$out/$dist/Release/$framework_name"
    [ -d "$framework" ] || die "the tarball has no $dist/Release/$framework_name"
    [ -f "$framework/Chromium Embedded Framework" ] || die "the framework has no library"
    [ -f "$framework/Libraries/libcef_sandbox.dylib" ] \
        || die "the framework has no Libraries/libcef_sandbox.dylib"
    echo "$framework"
}

unpack() {
    local tarball=$1 sha=$2 state
    state=$(state_dir)
    [[ "$sha" =~ ^[0-9a-f]{64}$ ]] || die "the SHA-256 is not 64 lowercase hex digits"
    [ -f "$tarball" ] || die "$tarball is not a file"
    [ -d "$state" ] || die "the state directory $state does not exist"
    local name
    name=$(basename "$tarball")
    [[ "$name" =~ ^cef_binary_($version_re)_macosarm64_minimal\.tar\.bz2$ ]] \
        || die "$name is not named cef_binary_<version>_macosarm64_minimal.tar.bz2"
    local version=${BASH_REMATCH[1]}
    private_dir "$state/browser"
    private_dir "$state/browser/cef"
    local cef=$state/browser/cef work found
    [ ! -e "$cef/$version" ] || die "$cef/$version is there already"
    work=$(mktemp -d "$cef/.unpack.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    mkdir -m 700 "$work/v"
    # The copy is what is hashed, checked and kept, so the file cannot change in between.
    cp "$tarball" "$work/v/$name"
    found=$(shasum -a 256 "$work/v/$name")
    found=${found%% *}
    [ "$found" = "$sha" ] || die "$tarball has the SHA-256 $found, not the one given"
    extract "$work/v/$name" "$work/x" "$(dist_of "$version")" >/dev/null
    printf '%s  %s\n' "$sha" "$name" > "$work/v/source.sha256"
    mv -n "$work/v" "$cef/$version"
    # Had a directory of that name appeared meanwhile, `mv` would have moved into it.
    [ ! -e "$work/v" ] && [ ! -L "$cef/$version" ] && [ -f "$cef/$version/source.sha256" ] \
        || die "$cef/$version appeared meanwhile"
    rm -rf "$work"
    trap - EXIT
    echo "kept CEF $version in $cef/$version; an install checks it against the builds list"
}

newest() {
    local cef bad="" dir name
    cef=$(state_dir)/browser/cef
    [ -d "$cef" ] || return 0
    [ ! -f "$cef/bad" ] || bad=$(cat "$cef/bad")
    local names=()
    for dir in "$cef"/*/; do
        dir=${dir%/}
        name=$(basename "$dir")
        [[ "$name" =~ ^$version_re$ ]] || continue
        local tarball
        tarball="$dir/$(dist_of "$name").tar.bz2"
        [ ! -L "$dir" ] && [ -f "$tarball" ] && [ ! -L "$tarball" ] || continue
        if [ -n "$bad" ] && grep -qxF -- "$name" <<< "$bad"; then continue; fi
        names+=("$name")
    done
    [ "${#names[@]}" -gt 0 ] || return 0
    name=$(printf '%s\n' "${names[@]}" | sort -V | tail -n 1)
    echo "$cef/$name"
}

# The CEF API version oso is built for, from oso-browser's source.
api_version() {
    local source=$here/../../crates/oso-browser/src/loader.rs found
    found=$(sed -n 's/^pub const API_VERSION: i32 = \([0-9]\{5\}\);$/\1/p' "$source")
    [[ "$found" =~ ^[0-9]{5}$ ]] || die "no API_VERSION in $source"
    echo "$found"
}

# Fetches the builds list into the new directory `work`, and prints its path.
fetch_list() {
    local work=$1
    mkdir "$work/list"
    /usr/bin/curl -q --proto =https --proto-redir =https --tlsv1.2 --fail --silent --show-error \
        --connect-timeout 20 --max-time 60 --max-filesize 1048576 \
        --output "$work/list/cef-builds.txt" --url "$list_url" \
        || die "the builds list could not be fetched from $list_url, so nothing is signed"
    local size
    size=$(stat -f %z "$work/list/cef-builds.txt")
    [ "$size" -le 1048576 ] || die "the builds list is larger than 1 MiB"
    if LC_ALL=C grep -q '[^ -~]' "$work/list/cef-builds.txt"; then
        die "the builds list holds characters other than printable ASCII"
    fi
    echo "$work/list/cef-builds.txt"
}

# Reads the builds list `list`, every line but a comment in its format, and prints, one a
# line: the newest version of all, the newest that serves oso's API version `api` (or an empty
# line), then that version's or `version`'s one line, as `address size sha256`, checked: its
# address made from its version, its API range holding `api`. Refuses otherwise.
listed() {
    local list=$1 api=$2 version=${3:-} line all="" serving="" found=()
    while IFS= read -r line; do
        [ -n "$line" ] && [ "${line#\#}" = "$line" ] || continue
        [[ "$line" =~ $line_re ]] || die "the builds list has a line not in its format: $line"
        all=$(printf '%s\n%s\n' "$all" "${BASH_REMATCH[1]}")
        if [ "${BASH_REMATCH[2]}" -le "$api" ] && [ "$api" -le "${BASH_REMATCH[3]}" ]; then
            serving=$(printf '%s\n%s\n' "$serving" "${BASH_REMATCH[1]}")
        fi
    done < "$list"
    all=$(sed '/^$/d' <<< "$all" | sort -V | tail -n 1)
    serving=$(sed '/^$/d' <<< "$serving" | sort -V | tail -n 1)
    [ -n "$version" ] || version=$serving
    [ -n "$version" ] || die "no build in the builds list serves oso's API version $api"
    while IFS= read -r line; do
        [ -n "$line" ] && [ "${line#\#}" = "$line" ] || continue
        [[ "$line" =~ $line_re ]]
        if [ "${BASH_REMATCH[1]}" = "$version" ]; then found+=("$line"); fi
    done < "$list"
    [ "${#found[@]}" -eq 1 ] \
        || die "the builds list has ${#found[@]} lines for CEF $version, not one, so it is not signed"
    [[ "${found[0]}" =~ $line_re ]]
    local min=${BASH_REMATCH[2]} last=${BASH_REMATCH[3]} address=${BASH_REMATCH[4]}
    local size=${BASH_REMATCH[5]} sha=${BASH_REMATCH[6]} dist
    dist=$(dist_of "$version")
    [ "$address" = "https://cef-builds.spotifycdn.com/${dist//+/%2B}.tar.bz2" ] \
        || die "the builds list's address for CEF $version is not its tarball's"
    [ "$min" -le "$api" ] && [ "$api" -le "$last" ] \
        || die "CEF $version serves API versions $min to $last, not oso's $api"
    printf '%s\n%s\n%s %s %s\n' "$all" "$serving" "$address" "$size" "$sha"
}

# Fails unless the file `tarball` of CEF `version` has `size` bytes and the SHA-256 `sha`
# that `what` (the builds list by default) gives.
matches() {
    local tarball=$1 version=$2 size=$3 sha=$4 what=${5:-the builds list} have
    have=$(stat -f %z "$tarball")
    [ "$have" = "$size" ] \
        || die "CEF $version's tarball has $have bytes, not the $size of $what, so it is not signed"
    have=$(shasum -a 256 "$tarball")
    have=${have%% *}
    [ "$have" = "$sha" ] \
        || die "CEF $version's tarball has the SHA-256 $have, not that of $what, so it is not signed"
    echo "CEF $version matches $what: $size bytes, SHA-256 $sha" >&2
}

# Whether the version `a` is newer than `b`, as `sort -V` orders them.
newer_than() {
    [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n 1)" = "$1" ]
}

# The lines of the self-built list `selfs`, each checked (its format, its file name made from its
# version, one line a version), or nothing when there is no such file. Refuses otherwise.
self_lines() {
    local selfs=$1 line versions=""
    [ -e "$selfs" ] || [ -L "$selfs" ] || return 0
    [ -f "$selfs" ] && [ ! -L "$selfs" ] || die "$selfs is not a file"
    if LC_ALL=C grep -q '[^ -~]' "$selfs"; then
        die "$selfs holds characters other than printable ASCII"
    fi
    while IFS= read -r line; do
        [ -n "$line" ] && [ "${line#\#}" = "$line" ] || continue
        [[ "$line" =~ $self_re ]] || die "$selfs has a line not in its format: $line"
        local version=${BASH_REMATCH[1]} file=${BASH_REMATCH[4]}
        [ "$file" = "$(dist_of "$version").tar.bz2" ] \
            || die "$selfs names $file for CEF $version, not its tarball"
        if grep -qxF -- "$version" <<< "$versions"; then
            die "$selfs has two lines for CEF $version"
        fi
        versions=$(printf '%s\n%s' "$versions" "$version")
        printf '%s\n' "$line"
    done < "$selfs"
}

# The self-built build `fetch` takes (ADR 0266), as `version file size sha256`, or nothing: the
# newest of `selfs` that serves `api`, if it is newer than `cdn`, the CDN's newest build that
# does. One the CDN has caught up with is left, with a warning to remove its line; one that
# would be taken but expired before `today` stops the dist.
self_choice() {
    local selfs=$1 api=$2 cdn=$3 today=$4 lines line best="" chosen=""
    lines=$(self_lines "$selfs")
    while IFS= read -r line; do
        [ -n "$line" ] || continue
        [[ "$line" =~ $self_re ]]
        [ "${BASH_REMATCH[2]}" -le "$api" ] && [ "$api" -le "${BASH_REMATCH[3]}" ] || continue
        if [ -z "$best" ] || newer_than "${BASH_REMATCH[1]}" "$best"; then
            best=${BASH_REMATCH[1]}
            chosen=$line
        fi
    done <<< "$lines"
    [ -n "$best" ] || return 0
    if ! newer_than "$best" "$cdn"; then
        echo "warning: the CDN's CEF $cdn is as new as the self-built $best, so it is taken: remove $best's line from packaging/cef/self-builds.txt (ADR 0266)" >&2
        return 0
    fi
    [[ "$chosen" =~ $self_re ]]
    if [[ "$today" > "${BASH_REMATCH[7]}" ]]; then
        die "the self-built CEF $best expired on ${BASH_REMATCH[7]}, and the CDN has nothing as new: remove its line or renew it in a pull request (ADR 0266)"
    fi
    printf '%s %s %s %s\n' "$best" "${BASH_REMATCH[4]}" "${BASH_REMATCH[5]}" "${BASH_REMATCH[6]}"
}

# Warns when `newest`, the newest build of the list or of those serving `api`, is newer than
# `version`: `what` says which.
warn_newer() {
    local newest=$1 version=$2 what=$3
    if [ -n "$newest" ] && [ "$newest" != "$version" ] \
        && [ "$(printf '%s\n%s\n' "$newest" "$version" | sort -V | tail -n 1)" = "$newest" ]; then
        echo "warning: the builds list has CEF $newest, newer than $version, $what" >&2
    fi
}

verified() {
    local cef=$1 work=$2 mode=${3:-} version
    version=$(basename "$cef")
    [[ "$version" =~ ^$version_re$ ]] || die "$cef is not named as a CEF version"
    [ -z "$mode" ] || [ "$mode" = self ] || die "verified takes \`self\` or nothing as its third word"
    [ ! -e "$work" ] || die "$work is there already"
    mkdir -m 700 "$work"
    local api list dist found serving line size sha own have
    api=$(api_version)
    dist=$(dist_of "$version")
    # The copy is what is checked and extracted, so the kept tarball cannot change in between.
    [ ! -L "$cef/$dist.tar.bz2" ] && [ -f "$cef/$dist.tar.bz2" ] || die "$cef holds no $dist.tar.bz2"
    cp "$cef/$dist.tar.bz2" "$work/source.tar.bz2"
    # A self-built build (ADR 0266, ADR 0271) is checked against the checkout's line, when that
    # line gives the copy's SHA-256; a CDN build of the same version, against the list.
    own=$(self_lines "$self_list" | awk -v v="$version" '$2 == v')
    if [ -n "$own" ]; then
        [[ "$own" =~ $self_re ]]
        have=$(shasum -a 256 "$work/source.tar.bz2")
        have=${have%% *}
        if [ "$have" = "${BASH_REMATCH[6]}" ]; then
            [ "${BASH_REMATCH[2]}" -le "$api" ] && [ "$api" -le "${BASH_REMATCH[3]}" ] \
                || die "the self-built CEF $version serves API versions ${BASH_REMATCH[2]} to ${BASH_REMATCH[3]}, not oso's $api"
            size=${BASH_REMATCH[5]}
            sha=${BASH_REMATCH[6]}
            local expires=${BASH_REMATCH[7]}
            matches "$work/source.tar.bz2" "$version" "$size" "$sha" packaging/cef/self-builds.txt
            printf 'self %s\n' "$sha" > "$work/cef-source"
            echo "CEF $version is self-built (ADR 0266, ADR 0271)" >&2
            if [[ "$(date -u +%Y-%m-%d)" > "$expires" ]]; then
                echo "warning: the self-built CEF $version's line expired on $expires; it is installed, as nothing older has its fixes, and a checkout with its renewal brings the renewed build" >&2
            fi
            extract "$work/source.tar.bz2" "$work/x" "$dist"
            return
        fi
        echo "CEF $version's kept tarball is not the one packaging/cef/self-builds.txt gives; checking it against the builds list" >&2
    fi
    if [ -n "${given_list:-}" ]; then
        mkdir "$work/list"
        cp "$given_list" "$work/list/cef-builds.txt"
        list=$work/list/cef-builds.txt
    else
        list=$(fetch_list "$work")
    fi
    found=$(listed "$list" "$api" "$version")
    serving=$(sed -n 2p <<< "$found")
    line=$(sed -n 3p <<< "$found")
    read -r _ size sha <<< "$line"
    matches "$work/source.tar.bz2" "$version" "$size" "$sha"
    printf 'cdn\n' > "$work/cef-source"
    # Only at an install: oso's own warning about an old build (ADR 0206, 7 days) is apart.
    warn_newer "$serving" "$version" "for API version $api"
    extract "$work/source.tar.bz2" "$work/x" "$dist"
}

fetch() {
    local work=$1 list
    [ ! -e "$work" ] || die "$work is there already"
    mkdir -m 700 "$work"
    list=$(fetch_list "$work")
    take "$work" "$list" "$self_list"
}

# `fetch`'s choice and work in WORK, with the builds list `list` and the self-built list
# `selfs`: a self-built build from OSO_CEF_SELF_DIR when `self_choice` names one, else the CDN's.
take() {
    local work=$1 list=$2 selfs=$3
    local api found all version line address size sha dist chosen
    api=$(api_version)
    found=$(listed "$list" "$api")
    all=$(sed -n 1p <<< "$found")
    version=$(sed -n 2p <<< "$found")
    line=$(sed -n 3p <<< "$found")
    chosen=$(self_choice "$selfs" "$api" "$version" "$(date -u +%F)")
    if [ -n "$chosen" ]; then
        local cdn=$version file dir=${OSO_CEF_SELF_DIR:-}
        read -r version file size sha <<< "$chosen"
        [ -n "$dir" ] \
            || die "self-builds.txt names CEF $version, newer than the CDN's $cdn: a dist takes it from OSO_CEF_SELF_DIR alone, which dist-build.sh sets (ADR 0266)"
        [[ "$dir" = /* ]] && [ ! -L "$dir" ] && [ -d "$dir" ] \
            || die "OSO_CEF_SELF_DIR is not the absolute path of a directory"
        [ ! -L "$dir/$file" ] && [ -f "$dir/$file" ] || die "$dir holds no $file"
        echo "taking the self-built CEF $version ($size bytes), newer than the CDN's $cdn (ADR 0266)" >&2
        # The copy is what is checked and extracted, so the file cannot change in between.
        cp "$dir/$file" "$work/source.tar.bz2"
        matches "$work/source.tar.bz2" "$version" "$size" "$sha" packaging/cef/self-builds.txt
        printf 'self %s\n' "$sha" > "$work/cef-source"
        extract "$work/source.tar.bz2" "$work/x" "$(dist_of "$version")"
        return
    fi
    read -r address size sha <<< "$line"
    warn_newer "$all" "$version" "which no longer serves oso's API version $api: oso needs a raised pin (ADR 0206)"
    dist=$(dist_of "$version")
    echo "fetching CEF $version ($size bytes)" >&2
    # As the list: HTTPS only, no redirect followed, and no more than the list's size, which
    # the file size limit holds even when the server gives no length (ulimit -f counts KiB).
    ( ulimit -f $(( size / 1024 + 1 ))
      /usr/bin/curl -q --proto =https --proto-redir =https --tlsv1.2 --fail --silent --show-error \
          --connect-timeout 20 --max-time 900 --max-filesize "$size" \
          --output "$work/source.tar.bz2" --url "$address" ) \
        || die "CEF $version could not be fetched from $address"
    matches "$work/source.tar.bz2" "$version" "$size" "$sha"
    printf 'cdn\n' > "$work/cef-source"
    extract "$work/source.tar.bz2" "$work/x" "$dist"
}

assemble() {
    local app=$1 helper=$2 version=$3 framework=${4:-}
    [ -d "$app/Contents" ] || die "$app has no Contents"
    [ -f "$helper" ] || die "no helper executable at $helper"
    local frameworks=$app/Contents/Frameworks name suffix
    mkdir -p "$frameworks"
    for name in "${helpers[@]}"; do
        suffix=$(tr -d ' ()' <<< "${name#oso Helper}" | tr '[:upper:]' '[:lower:]')
        rm -rf "${frameworks:?}/$name.app"
        mkdir -p "$frameworks/$name.app/Contents/MacOS"
        cp "$helper" "$frameworks/$name.app/Contents/MacOS/$name"
        chmod 755 "$frameworks/$name.app/Contents/MacOS/$name"
        sed -e "s/@NAME@/$name/g" -e "s/@ID@/$id.helper${suffix:+.$suffix}/g" \
            -e "s/@VERSION@/$version/g" "$here/Helper-Info.plist" \
            > "$frameworks/$name.app/Contents/Info.plist"
        plutil -lint -s "$frameworks/$name.app/Contents/Info.plist"
    done
    if [ -n "$framework" ]; then
        [ "$(basename "$framework")" = "$framework_name" ] && [ ! -L "$framework" ] \
            && [ -d "$framework" ] || die "$framework is no framework"
        plain_tree "$framework"
        local dist
        dist=$(basename "$(dirname "$(dirname "$framework")")")
        [[ "$dist" =~ ^cef_binary_($version_re)_macosarm64_minimal$ ]] \
            || die "$framework is not in a distribution named as a CEF version"
        rm -rf "${frameworks:?}/$framework_name"
        ditto "$framework" "$frameworks/$framework_name"
        mkdir -p "$app/Contents/Resources"
        printf '%s\n' "${BASH_REMATCH[1]}" > "$app/Contents/Resources/cef-version"
        # WORK/x/<dist>/Release/<framework>, as `extract` made it: WORK/cef-source beside x.
        local source
        source=$(dirname "$(dirname "$(dirname "$(dirname "$framework")")")")/cef-source
        rm -f "$app/Contents/Resources/cef-source"
        if [ -f "$source" ] && [ ! -L "$source" ] \
            && grep -qxE '(cdn|self [0-9a-f]{64})' "$source" && [ "$(wc -l < "$source")" -eq 1 ]; then
            cp "$source" "$app/Contents/Resources/cef-source"
        fi
    fi
}

# The kind of signature `path` has: ad-hoc, developer-id or local.
kind_of() {
    local details
    details=$(codesign --display --verbose=2 "$1" 2>&1)
    if grep -q '^Signature=adhoc' <<< "$details"; then
        echo ad-hoc
    elif grep -q '^Authority=Developer ID Application:' <<< "$details"; then
        echo developer-id
    else
        echo local
    fi
}

# The entitlements file for `what` (app, helper or renderer) and `kind`, or nothing for none.
entitlements_of() {
    case "$1:$2" in
        app:developer-id | helper:developer-id) ;;
        renderer:developer-id) echo "$here/entitlements-jit.plist" ;;
        app:* | helper:*) echo "$here/entitlements-dlv.plist" ;;
        renderer:*) echo "$here/entitlements-jit-dlv.plist" ;;
    esac
}

# Runs codesign with the options `opts` and `args`, as `sign` sets them. What codesign says
# when it fails names the identity; that name is left out (but not every `-` of ad hoc).
sign_one() {
    local said
    said=$(codesign "${opts[@]}" "$@" 2>&1) && return 0
    [ "$identity" = - ] || said=${said//"$identity"/the identity}
    die "codesign could not sign ${*: -1}: $said"
}

sign() {
    local app=$1 identity=$2 stamp keep=${4:-}
    case "$3" in
        none) stamp=--timestamp=none ;;
        secure) stamp=--timestamp ;;
        *) die "the timestamp is none or secure" ;;
    esac
    local frameworks=$app/Contents/Frameworks
    local framework=$frameworks/$framework_name
    local opts=(--force --sign "$identity" --options runtime "$stamp")
    local kind="" lib
    [ "$identity" != - ] || kind=ad-hoc
    if [ -d "$framework" ] && [ "$keep" != keep-framework ]; then
        for lib in "$framework"/Libraries/*.dylib; do
            sign_one "$lib"
        done
        sign_one "$framework"
        [ -n "$kind" ] || kind=$(kind_of "$framework")
    elif [ -z "$kind" ] && [ -d "$framework" ]; then
        kind=$(kind_of "$framework")
    elif [ -z "$kind" ]; then
        # No framework to read the kind from: sign the first helper plainly, read it, and sign
        # it again below with its entitlements.
        sign_one "$frameworks/${helpers[0]}.app"
        kind=$(kind_of "$frameworks/${helpers[0]}.app")
    fi
    local name what ents
    for name in "${helpers[@]}"; do
        what=helper
        [ "$name" = "${helpers[0]}" ] || what=renderer
        ents=$(entitlements_of "$what" "$kind")
        sign_one ${ents:+--entitlements "$ents"} "$frameworks/$name.app"
    done
    # The view helper, the session host and the device helper beside oso, with no entitlements
    # whatever the kind (ADR 0231, ADR 0312, ADR 0357).
    "$here/app-bundle.sh" sign-view-helper "$app" "$identity" "$3"
    "$here/app-bundle.sh" sign-session-host "$app" "$identity" "$3"
    "$here/app-bundle.sh" sign-device-helper "$app" "$identity" "$3"
    ents=$(entitlements_of app "$kind")
    sign_one --identifier "$id" ${ents:+--entitlements "$ents"} "$app"
    echo "$kind"
}

# The entitlements `path` is signed with, one `"key":value` a line, sorted. Fails, rather
# than saying none, when they cannot be read.
entitlements_in() {
    local xml json
    xml=$(codesign --display --entitlements - --xml "$1" 2>/dev/null) || return 1
    [ -n "$xml" ] || return 0
    json=$(plutil -convert json -o - - <<< "$xml") || return 1
    tr -d '{}' <<< "$json" | tr ',' '\n' | sort
}

# The same lines for an entitlements file, or nothing.
entitlements_expected() {
    local json
    [ -n "$1" ] || return 0
    json=$(plutil -convert json -o - "$1") || return 1
    tr -d '{}' <<< "$json" | tr ',' '\n' | sort
}

# Fails unless `path` has the hardened runtime and exactly the entitlements of `file`.
check_one() {
    local path=$1 file=$2 details
    details=$(codesign --display --verbose=1 "$path" 2>&1)
    grep -Eq '^CodeDirectory .* flags=0x[0-9a-f]+\([^)]*runtime' <<< "$details" \
        || die "$path has no hardened runtime"
    local want=none found expected
    [ -z "$file" ] || want="those of $(basename "$file")"
    found=$(entitlements_in "$path") || die "the entitlements of $path could not be read"
    expected=$(entitlements_expected "$file") || die "$file could not be read"
    [ "$found" = "$expected" ] || die "$path is not signed with $want as entitlements"
}

# Every Mach-O file under `dir`, by its magic number, one a line, sorted.
mach_os() {
    local dir=$1 file magic
    while IFS= read -r -d '' file; do
        magic=$(head -c 4 "$file" | xxd -p)
        case "$magic" in
            cffaedfe | cefaedfe | feedfacf | feedface | cafebabe | bebafeca) echo "$file" ;;
        esac
    done < <(find "$dir" -type f -print0)
}

check() {
    local app=$1 kind name what lib
    local frameworks=$app/Contents/Frameworks
    local framework=$frameworks/$framework_name
    # Only the Mach-Os signed here, each checked below: nothing else of CEF's runs unchecked.
    local signed=("$app/Contents/MacOS/oso" "$app/Contents/MacOS/oso-view-helper"
        "$app/Contents/MacOS/oso-session-host")
    # Whether it must be there is app-bundle.sh's to say: a dist may hold none.
    [ ! -e "$app/Contents/MacOS/oso-device-helper" ] || signed+=("$app/Contents/MacOS/oso-device-helper")
    for name in "${helpers[@]}"; do
        signed+=("$frameworks/$name.app/Contents/MacOS/$name")
    done
    if [ -d "$framework" ]; then
        signed+=("$framework/Chromium Embedded Framework" "$framework"/Libraries/*.dylib)
    fi
    local found expected
    found=$(mach_os "$app" | sort)
    expected=$(printf '%s\n' "${signed[@]}" | sort)
    [ "$found" = "$expected" ] || die "$app holds Mach-O files that are not signed and checked here:
$(comm -23 <(echo "$found") <(echo "$expected"))"
    kind=$(kind_of "$app")
    check_one "$app" "$(entitlements_of app "$kind")"
    for name in "${helpers[@]}"; do
        what=helper
        [ "$name" = "${helpers[0]}" ] || what=renderer
        [ -d "$frameworks/$name.app" ] || die "$app has no $name.app"
        check_one "$frameworks/$name.app" "$(entitlements_of "$what" "$kind")"
    done
    if [ -d "$framework" ]; then
        check_one "$framework" ""
        for lib in "$framework"/Libraries/*.dylib; do
            check_one "$lib" ""
        done
    fi
    "$here/app-bundle.sh" check-view-helper "$app"
    "$here/app-bundle.sh" check-session-host "$app"
    "$here/app-bundle.sh" check-device-helper "$app"
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    unpack:2) unpack "$@" ;;
    newest:0) newest ;;
    verified:2 | verified:3) verified "$@" ;;
    verified-with:4)
        given_list=$3 self_list=$4
        verified "$1" "$2" ;;
    fetch:1) fetch "$@" ;;
    fetch-with:3)
        [ ! -e "$1" ] || die "$1 is there already"
        mkdir -m 700 "$1"
        take "$@" ;;
    self-choice:4) self_choice "$@" ;;
    assemble:3 | assemble:4) assemble "$@" ;;
    sign:3 | sign:4) sign "$@" ;;
    check:1) check "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
