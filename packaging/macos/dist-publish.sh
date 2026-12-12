#!/usr/bin/env bash
# Publishes a dist the dist user built, as the author's own user on the same Mac (ADR 0211,
# ADR 0272).
#
#   dist-publish.sh publish N
#       Takes dist-N's zip from the dist user (`ssh oso-dist get dist-N`), checks it again here,
#       runs app-bundle.sh's smoke on it, and publishes it to the private repository with the
#       author's own `gh` login: a draft release dist-N with the zip, the line added to
#       dists.txt, then the release made public. OSO_DIST_HOST names the ssh destination
#       (dist@oso-dist) and OSO_DIST_REPOSITORY the private repository (OWNER/DISTS); neither
#       is in this repository. Each the environment leaves unset or empty is taken from
#       ~/.config/oso/dist.env (dist-env.sh).
#   dist-publish.sh index-add INDEX LINE
#       Checks the index INDEX (an empty path for none yet) and the line LINE, and prints the
#       index with LINE added. Fails, saying why, when either does not fit the format or N is
#       not above every N in it. dist-publish-test.sh tests it on sample files.
#   dist-publish.sh cef [COMMIT]
#       Publishes the self-built CEF tarballs that COMMIT's packaging/cef/self-builds.txt lists
#       and that have not expired (origin/main, fetched now, by default) to the private
#       repository, for dev installs' updaters to fetch (ADR 0271). For each line that
#       cef-self.txt does not list yet: the tarball from OSO_CEF_TARBALLS (~/cef-build/dist by
#       default), checked against the line; a draft release cef-<version, + as ->-<first 12 of
#       its SHA-256> with that one asset, under a name with no `+`, read back; the line added
#       to cef-self.txt; then the release made public. A line listed already is skipped.
#       `just cef-self-publish` and `just dist-release` run it.
#   dist-publish.sh cef-index-add INDEX LINE
#       As index-add, for cef-self.txt.
#
# The index (ADR 0211): printable ASCII, at most 64 KiB, `oso-dists 1` and then one line per
# build in rising N: `dist N VERSION CEF SIZE SHA256 ASSET DATE`.
#
# The self-built CEF's index, cef-self.txt (ADR 0271): printable ASCII, at most 64 KiB,
# `oso-cef-self 1` and then one line per tarball published, in that order: `self VERSION SIZE
# SHA256 ASSET DATE`, SIZE at most 400 MiB, each SHA-256 once. A renewal of a version is a
# new line with a new SHA-256. Only the SHA-256 that oso compiles in from self-builds.txt is
# ever taken from it: this index only says where a tarball is.
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}

# The settings file, ~/.config/oso/dist.env, for what the environment leaves unset.
# shellcheck source=packaging/macos/dist-env.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/dist-env.sh"

most_index=65536
most_zip=629145600
cef_re='[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\+g[0-9a-f]{7,40}\+chromium-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5}'
line_re="^dist ([1-9][0-9]{0,8}) ([0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}) ($cef_re) ([1-9][0-9]{0,8}) ([0-9a-f]{64}) ([1-9][0-9]{0,19}) ([0-9]{4}-[0-9]{2}-[0-9]{2})$"
most_cef=419430400
cef_line_re="^self ($cef_re) ([1-9][0-9]{0,8}) ([0-9a-f]{64}) ([1-9][0-9]{0,19}) ([0-9]{4}-[0-9]{2}-[0-9]{2})$"
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

# Prints the highest N of a good index on stdin, 0 for one with no build yet.
index_last() {
    local line first=1 last=0 n
    while IFS= read -r line || { [ -n "$line" ] && die "the index does not end with a newline"; }; do
        if [ "$first" = 1 ]; then
            [ "$line" = "oso-dists 1" ] || die "the index does not start with 'oso-dists 1'"
            first=0
            continue
        fi
        [[ "$line" =~ $line_re ]] || die "a line of the index does not fit: $(printf '%q' "$line")"
        n=${BASH_REMATCH[1]}
        [ "${BASH_REMATCH[4]}" -le "$most_zip" ] || die "dist-$n's size is past $most_zip"
        [ "$n" -gt "$last" ] || die "dist-$n is not above dist-$last in the index"
        last=$n
    done
    [ "$first" = 0 ] || die "the index is empty"
    echo "$last"
}

# The bytes are checked before any line is read: printable ASCII and newlines only.
index_bytes() {
    local file=$1 size
    size=$(wc -c < "$file" | tr -d ' ')
    [ "$size" -le "$most_index" ] || die "the index is past $most_index bytes"
    LC_ALL=C grep -q '[^ -~]' "$file" && die "the index holds a byte that is not printable ASCII"
    return 0
}

index_add() {
    local index=$1 line=$2 last=0 n size=0
    if [ -n "$index" ]; then
        [ -f "$index" ] || die "no index at $index"
        index_bytes "$index"
        last=$(index_last < "$index")
        size=$(wc -c < "$index" | tr -d ' ')
    fi
    [[ "$line" =~ $line_re ]] || die "the new line does not fit: $(printf '%q' "$line")"
    n=${BASH_REMATCH[1]}
    [ "${BASH_REMATCH[4]}" -le "$most_zip" ] || die "dist-$n's size is past $most_zip"
    [ "$n" -gt "$last" ] || die "dist-$n is not above dist-$last in the index"
    [ -n "$index" ] || size=12 # oso-dists 1
    [ $((size + ${#line} + 1)) -le "$most_index" ] || die "the index would be past $most_index bytes"
    if [ -n "$index" ]; then cat "$index"; else printf 'oso-dists 1\n'; fi
    printf '%s\n' "$line"
}

publish() {
    local n=$1 host=${OSO_DIST_HOST:-} repo=${OSO_DIST_REPOSITORY:-} work app said version cef build
    local zip size sum read index_sha release assets asset_id asset_name asset_size asset_digest line
    [[ "$n" =~ ^[1-9][0-9]{0,8}$ ]] || die "N is a number from 1, with no leading zero"
    [ "$(uname -s)" = Darwin ] || die "just dist-publish runs on macOS"
    [ -n "$host" ] || die "set OSO_DIST_HOST to the dist user's ssh destination, as dist@oso-dist"
    [[ "$repo" =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] \
        || die "set OSO_DIST_REPOSITORY to the private repository, as OWNER/NAME"
    command -v gh >/dev/null || die "needs gh, logged in"
    umask 077
    work=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$work'" EXIT

    # The zip, and nothing else, held to the largest size the index allows.
    echo "taking dist-$n's zip from the dist user"
    # The login key may ask for its passphrase, which ssh reads from the terminal, not from
    # stdin (-n): BatchMode, which forbids asking, only when no one is at a terminal.
    local batch=no
    [ -t 0 ] || batch=yes
    (ulimit -f $((most_zip / 1024 + 1)); ssh -n -T -o BatchMode=$batch "$host" "get dist-$n" \
        > "$work/download.zip") || die "could not take dist-$n from the dist user"
    size=$(wc -c < "$work/download.zip" | tr -d ' ')
    [ "$size" -gt 0 ] && [ "$size" -le "$most_zip" ] || die "the zip is empty or too large"

    # Checked again here, as another user than the one that made it (ADR 0272). A `._` entry would land as a file in
    # the sealed app, and fail below as a broken seal: said here as what it is.
    "$(dirname "${BASH_SOURCE[0]}")/app-bundle.sh" check-zip "$work/download.zip"
    mkdir "$work/unpacked"
    ditto -x -k --norsrc --noextattr --noqtn --noacl "$work/download.zip" "$work/unpacked" \
        || die "the zip does not unpack"
    [ "$(ls -A "$work/unpacked")" = oso.app ] || die "the zip holds more than oso.app"
    app=$work/unpacked/oso.app
    [ -d "$app" ] && [ ! -L "$app" ] || die "oso.app in the zip is not a folder"
    codesign --verify --strict --deep "$app" 2>/dev/null \
        || die "the app's signature does not verify (codesign --verify --strict --deep)"
    xcrun stapler validate "$app" >/dev/null 2>&1 || die "the app holds no valid ticket"
    # spctl names the identity, so only the source line is read.
    said=$(spctl --assess --type execute -vv "$app" 2>&1) \
        || die "Gatekeeper refuses the app"
    grep -q '^source=Notarized Developer ID$' <<< "$said" \
        || die "Gatekeeper does not take the app as a notarized Developer ID one"
    unset said
    [ -f "$app/Contents/Resources/distribution" ] && [ ! -L "$app/Contents/Resources/distribution" ] \
        && [ "$(cat "$app/Contents/Resources/distribution")" = 1 ] \
        || die "the app is not marked as a dist"
    version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist") \
        || die "the app has no version"
    [[ "$version" =~ ^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}$ ]] || die "the app's version does not fit"
    # The build number (ADR 0212): the N it is published as.
    build=$(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist") \
        || die "the app has no build number"
    [ "$build" = "$n" ] || die "the app's build number is $(printf '%q' "$build"), not $n"
    cef=$(cat "$app/Contents/Resources/cef-version") || die "the app has no cef-version"
    [[ "$cef" =~ ^$cef_re$ ]] || die "the app's cef-version does not fit"
    zip=$work/oso-$version-arm64.zip
    mv "$work/download.zip" "$zip"
    # The very bytes published, unpacked afresh by this other user and started with scratch
    # folders (ADR 0211).
    "$(dirname "${BASH_SOURCE[0]}")/app-bundle.sh" smoke "$zip"
    sum=$(shasum -a 256 "$zip" | cut -d ' ' -f 1)

    # The index as it is now, and the blob it was read at.
    if read=$(gh api "repos/$repo/contents/dists.txt" --jq '.sha + " " + .encoding' 2>"$work/gh.err"); then
        index_sha=${read%% *}
        [ "${read#* }" = base64 ] || die "GitHub gave dists.txt in another encoding"
        gh api "repos/$repo/contents/dists.txt" --jq .content | base64 -D > "$work/index"
    elif grep -q 'HTTP 404' "$work/gh.err"; then
        index_sha=""
        : > "$work/index"
    else
        die "could not read dists.txt in $repo: $(head -c 300 "$work/gh.err")"
    fi
    if [ -n "$index_sha" ]; then
        index_add "$work/index" "dist $n $version $cef $size $sum 1 2000-01-01" > /dev/null
    fi
    gh release view "dist-$n" --repo "$repo" --json tagName >/dev/null 2>&1 \
        && die "$repo has a release dist-$n already"

    echo "publishing dist-$n (oso $version, CEF $cef) to the private repository"
    gh release create "dist-$n" "$zip" --repo "$repo" --draft --title "dist-$n" \
        --notes "oso $version with CEF $cef. SHA-256 $sum." >/dev/null
    release=$(gh release view "dist-$n" --repo "$repo" --json databaseId --jq .databaseId)
    [[ "$release" =~ ^[0-9]+$ ]] || die "the draft dist-$n has no id; it stays a draft"
    assets=$(gh api "repos/$repo/releases/$release" \
        --jq '.assets[] | "\(.id) \(.name) \(.size) \(.digest // "none")"') \
        || die "could not read the draft dist-$n back; it stays a draft"
    [ "$(wc -l <<< "$assets" | tr -d ' ')" = 1 ] || die "the draft dist-$n holds more than one asset"
    read -r asset_id asset_name asset_size asset_digest <<< "$assets"
    [ "$asset_name" = "oso-$version-arm64.zip" ] && [ "$asset_size" = "$size" ] \
        && [[ "$asset_id" =~ ^[1-9][0-9]{0,19}$ ]] \
        || die "the uploaded zip does not read back as sent; the draft dist-$n stays"
    case $asset_digest in
        none | "sha256:$sum") ;;
        *) die "GitHub gives the uploaded zip another SHA-256; the draft dist-$n stays" ;;
    esac

    line="dist $n $version $cef $size $sum $asset_id $(date -u +%Y-%m-%d)"
    if [ -n "$index_sha" ]; then
        index_add "$work/index" "$line" > "$work/index.new"
    else
        index_add "" "$line" > "$work/index.new"
    fi
    # Naming the blob it read, so a publish that wrote it meanwhile is not overwritten.
    if [ -n "$index_sha" ]; then
        gh api -X PUT "repos/$repo/contents/dists.txt" -f message="dist-$n" \
            -f content="$(base64 -i "$work/index.new")" -f sha="$index_sha" >/dev/null \
            || die "could not write dists.txt; the draft dist-$n stays"
    else
        gh api -X PUT "repos/$repo/contents/dists.txt" -f message="dist-$n" \
            -f content="$(base64 -i "$work/index.new")" >/dev/null \
            || die "could not write dists.txt; the draft dist-$n stays"
    fi
    gh release edit "dist-$n" --repo "$repo" --draft=false >/dev/null \
        || die "dists.txt lists dist-$n, but the release is still a draft: publish it by hand"
    echo "published dist-$n: oso $version, CEF $cef, $size bytes, SHA-256 $sum"
}

# Checks a cef-self.txt on stdin, whose bytes index_bytes has checked: its header and its
# lines, each SHA-256 once. Prints each line's SHA-256.
cef_index_lines() {
    local line first=1 shas=""
    while IFS= read -r line || { [ -n "$line" ] && die "cef-self.txt does not end with a newline"; }; do
        if [ "$first" = 1 ]; then
            [ "$line" = "oso-cef-self 1" ] || die "cef-self.txt does not start with 'oso-cef-self 1'"
            first=0
            continue
        fi
        [[ "$line" =~ $cef_line_re ]] || die "a line of cef-self.txt does not fit: $(printf '%q' "$line")"
        [ "${BASH_REMATCH[2]}" -le "$most_cef" ] || die "CEF ${BASH_REMATCH[1]}'s size is past $most_cef"
        if grep -qxF -- "${BASH_REMATCH[3]}" <<< "$shas"; then
            die "cef-self.txt lists the SHA-256 ${BASH_REMATCH[3]} twice"
        fi
        shas=$(printf '%s\n%s' "$shas" "${BASH_REMATCH[3]}")
        echo "${BASH_REMATCH[3]}"
    done
    [ "$first" = 0 ] || die "cef-self.txt is empty"
}

cef_index_add() {
    local index=$1 line=$2 shas="" size=0
    if [ -n "$index" ]; then
        [ -f "$index" ] || die "no cef-self.txt at $index"
        index_bytes "$index"
        shas=$(cef_index_lines < "$index")
        size=$(wc -c < "$index" | tr -d ' ')
    fi
    [[ "$line" =~ $cef_line_re ]] || die "the new line does not fit: $(printf '%q' "$line")"
    [ "${BASH_REMATCH[2]}" -le "$most_cef" ] || die "CEF ${BASH_REMATCH[1]}'s size is past $most_cef"
    if grep -qxF -- "${BASH_REMATCH[3]}" <<< "$shas"; then
        die "cef-self.txt lists the SHA-256 ${BASH_REMATCH[3]} already"
    fi
    [ -n "$index" ] || size=15 # oso-cef-self 1
    [ $((size + ${#line} + 1)) -le "$most_index" ] || die "cef-self.txt would be past $most_index bytes"
    if [ -n "$index" ]; then cat "$index"; else printf 'oso-cef-self 1\n'; fi
    printf '%s\n' "$line"
}

# One self-built tarball to the private repository: see the comment at the top. `work` is a
# private folder holding cef-self.txt as read; `index_sha` is the blob it was read at (empty
# for none yet). Both are updated here.
cef_publish_one() {
    local repo=$1 work=$2 version=$3 name=$4 size=$5 sha=$6 dir tag safe copy release assets
    local asset_id asset_name asset_size asset_digest line
    dir=${OSO_CEF_TARBALLS:-$HOME/cef-build/dist}
    tag=cef-${version//+/-}-${sha:0:12}
    safe=cef_binary_${version//+/-}_macosarm64_minimal.tar.bz2
    [ -f "$dir/$name" ] && [ ! -L "$dir/$name" ] || die "no $name in $dir (OSO_CEF_TARBALLS)"
    if gh release view "$tag" --repo "$repo" --json tagName >/dev/null 2>&1; then
        die "$repo has a release $tag that cef-self.txt does not list, as a failed publish" \
            "leaves its draft: delete it (gh release delete $tag --repo $repo) and run again"
    fi
    # The copy is what is checked and uploaded, under a name GitHub keeps as it is.
    copy=$work/$safe
    cp "$dir/$name" "$copy" || die "could not copy $name"
    [ "$(stat -f %z "$copy")" = "$size" ] || die "$name does not have the $size bytes of its line"
    [ "$(shasum -a 256 "$copy" | cut -d ' ' -f 1)" = "$sha" ] \
        || die "$name does not have the SHA-256 of its line"
    echo "publishing the self-built CEF $version ($size bytes, SHA-256 $sha) as $tag"
    gh release create "$tag" "$copy" --repo "$repo" --draft --title "$tag" \
        --notes "Self-built CEF $version (ADR 0266, ADR 0271). SHA-256 $sha." >/dev/null \
        || die "could not create the draft $tag"
    rm -f "$copy"
    release=$(gh release view "$tag" --repo "$repo" --json databaseId --jq .databaseId)
    [[ "$release" =~ ^[0-9]+$ ]] || die "the draft $tag has no id; it stays a draft"
    assets=$(gh api "repos/$repo/releases/$release" \
        --jq '.assets[] | "\(.id) \(.name) \(.size) \(.digest // "none")"') \
        || die "could not read the draft $tag back; it stays a draft"
    [ "$(wc -l <<< "$assets" | tr -d ' ')" = 1 ] || die "the draft $tag holds more than one asset"
    read -r asset_id asset_name asset_size asset_digest <<< "$assets"
    [ "$asset_name" = "$safe" ] && [ "$asset_size" = "$size" ] \
        && [[ "$asset_id" =~ ^[1-9][0-9]{0,19}$ ]] \
        || die "the uploaded tarball does not read back as sent; the draft $tag stays"
    case $asset_digest in
        none | "sha256:$sha") ;;
        *) die "GitHub gives the uploaded tarball another SHA-256; the draft $tag stays" ;;
    esac

    # Naming the blob it read, so a publish that wrote it meanwhile is not overwritten.
    line="self $version $size $sha $asset_id $(date -u +%Y-%m-%d)"
    if [ -n "$index_sha" ]; then
        cef_index_add "$work/cef-self.txt" "$line" > "$work/cef-self.new"
        index_sha=$(gh api -X PUT "repos/$repo/contents/cef-self.txt" -f message="cef $version" \
            -f content="$(base64 -i "$work/cef-self.new")" -f sha="$index_sha" --jq .content.sha) \
            || die "could not write cef-self.txt; the draft $tag stays"
    else
        cef_index_add "" "$line" > "$work/cef-self.new"
        index_sha=$(gh api -X PUT "repos/$repo/contents/cef-self.txt" -f message="cef $version" \
            -f content="$(base64 -i "$work/cef-self.new")" --jq .content.sha) \
            || die "could not write cef-self.txt; the draft $tag stays"
    fi
    [[ "$index_sha" =~ ^[0-9a-f]{40}$ ]] \
        || die "GitHub gave no blob for the new cef-self.txt; the release $tag is still a draft"
    mv "$work/cef-self.new" "$work/cef-self.txt"
    gh release edit "$tag" --repo "$repo" --draft=false >/dev/null \
        || die "cef-self.txt lists $tag, but the release is still a draft: publish it by hand"
    echo "published the self-built CEF $version: asset $asset_id, SHA-256 $sha"
}

cef_publish() {
    local commit=${1:-} repo=${OSO_DIST_REPOSITORY:-} work lines read version name size sha
    local index_sha=""
    [ "$(uname -s)" = Darwin ] || die "just cef-self-publish runs on macOS"
    [[ "$repo" =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] \
        || die "set OSO_DIST_REPOSITORY to the private repository, as OWNER/NAME"
    command -v gh >/dev/null || die "needs gh, logged in"
    git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "run it from oso's checkout"
    if [ -z "$commit" ]; then
        git fetch -q origin || die "could not fetch origin"
        commit=origin/main
    fi
    commit=$(git rev-parse -q --verify "$commit^{commit}") || die "no commit ${1:-origin/main}"
    umask 077
    work=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$work'" EXIT
    if ! git cat-file -e "$commit:packaging/cef/self-builds.txt" 2>/dev/null; then
        echo "commit $commit has no self-built list: nothing to publish"
        return
    fi
    git show "$commit:packaging/cef/self-builds.txt" > "$work/self-builds.txt"
    lines=$(bash "$here/dist-release.sh" self-lines "$work/self-builds.txt" "$(date -u +%F)")
    if [ -z "$lines" ]; then
        echo "commit $commit lists no self-built CEF in use: nothing to publish"
        return
    fi

    # cef-self.txt as it is now, and the blob it was read at.
    if read=$(gh api "repos/$repo/contents/cef-self.txt" --jq '.sha + " " + .encoding' 2>"$work/gh.err"); then
        index_sha=${read%% *}
        [ "${read#* }" = base64 ] || die "GitHub gave cef-self.txt in another encoding"
        gh api "repos/$repo/contents/cef-self.txt" --jq .content | base64 -D > "$work/cef-self.txt" \
            || die "could not read cef-self.txt in $repo"
        index_bytes "$work/cef-self.txt"
        cef_index_lines < "$work/cef-self.txt" > /dev/null
    elif grep -q 'HTTP 404' "$work/gh.err"; then
        : > "$work/cef-self.txt"
    else
        die "could not read cef-self.txt in $repo: $(head -c 300 "$work/gh.err")"
    fi

    # The lines on fd 3, so that gh never reads them.
    while read -r version name size sha <&3; do
        if awk -v v="$version" -v s="$size" -v h="$sha" \
            '$1 == "self" && $2 == v && $3 == s && $4 == h { f = 1 } END { exit !f }' \
            "$work/cef-self.txt"; then
            echo "the self-built CEF $version (SHA-256 $sha) is published already"
            continue
        fi
        cef_publish_one "$repo" "$work" "$version" "$name" "$size" "$sha" 3<&-
    done 3<<< "$lines"
    echo "cef-self.txt in $repo lists every self-built CEF in use at $commit"
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    publish:1)
        dist_env
        publish "$@" ;;
    index-add:2) index_add "$@" ;;
    cef:0 | cef:1)
        dist_env
        cef_publish "$@" ;;
    cef-index-add:2) cef_index_add "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
