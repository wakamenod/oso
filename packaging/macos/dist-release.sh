#!/usr/bin/env bash
# The author's one command after a merge: a dist from main, built, signed and published
# (ADR 0267, decision 5). `just dist-release N` runs it from the checkout, on the author's Mac.
#
#   dist-release.sh release [N [publish]]
#       In order, stopping at the first mismatch, with every prompt in the first minute or so:
#       1. Preflight: N above dists.txt's last; the commit is origin/main's (or, when the
#          tag dist-N exists already, its commit); the self-built CEF lines of that commit's
#          packaging/cef/self-builds.txt that have not expired, read with `git show`. With no
#          N, it picks one (see pick-n) and says which and why, in one line, asking nothing.
#          Before anything else: the login key (the first IdentityFile `ssh -G OSO_DIST_HOST`
#          names) must not be the signing key. Then the signing key is checked (signing-key)
#          and the tag signed here, its touch or passphrase asked first. A login key with no
#          passphrase, as dist-build.md has it, needs nothing more; one with a passphrase goes
#          into ssh-agent for an hour (`ssh-add -t`), unless the agent holds it, and is removed
#          (`ssh-add -d`) however this ends, so that no ssh asks mid-way and times out.
#       2. Each such tarball into /usr/local/oso-dist/cef on this Mac, which builds the dist
#          too (ADR 0272), unless it is there with its SHA-256: checked here
#          (OSO_CEF_TARBALLS, ~/cef-build/dist by default), then installed root-owned by one
#          `sudo -k` in which the author types their own password. As root, it copies the
#          tarball into a new folder of root's, checks that copy and the installed one, and
#          removes tarballs the commit's list no longer names. -k: sudo asks every time and
#          leaves no ticket on the terminal. Then `just cef-self-publish COMMIT` puts the same
#          tarballs in the private repository for dev installs (ADR 0271), skipping those it
#          lists already; it asks nothing.
#       3. The tag, signed in step 1 with `git tag -s` and the author's own key, once
#          signing-key has found that the key cannot sign without the author: pushed, and read
#          back from GitHub.
#       4. `ssh -t OSO_DIST_HOST dist-N`, under caffeinate so the Mac does not sleep on power
#          (sleep locks the keychain): the author types the keychain password. Its output
#          must name the commit and, for a self-built CEF, that line's SHA-256.
#       5. `just dist-publish N`, whose SHA-256 must be step 4's.
#       With `publish`, it starts at step 5, for a dist-N the dist user built already. Run
#       again with the same N, it skips what is done (the tarball installed, the tag pushed).
#       No password or key is stored or passed: each is typed at the prompt that asks for it
#       (the signing key's, ssh-add's for a login key with a passphrase, sudo's, and the
#       keychain's, at the build's start).
#       The output of steps 4 and 5 is kept in target/dist-release/.
#   dist-release.sh self-lines FILE TODAY
#       The lines of the self-built list FILE that have not expired on TODAY (YYYY-MM-DD), as
#       `version file size sha256`, each checked as browser-bundle.sh checks them.
#   dist-release.sh last-n FILE
#       The highest N of a dists.txt (an empty file: 0).
#   dist-release.sh signing-key KEY
#       Whether KEY, as git's user.signingkey names it (a private key file, its .pub, or
#       `key::` and a public key), cannot sign without the author: a security key's (`sk-*`),
#       which asks for a touch itself, or a file key that is encrypted and not loaded in
#       ssh-agent, which needs its passphrase. Prints which; anything else stops, with why.
#   dist-release.sh login-key HOST
#       The login key's private file for HOST: the first IdentityFile of `ssh -G HOST` that is
#       there with its .pub beside it.
#   dist-release.sh pick-n TAGS LAST
#       The N to release when none is typed, from TAGS (the output of `git ls-remote --tags
#       origin 'dist-*'`) and LAST (dists.txt's last N): `N resuming` when the highest
#       dist-<number> tag is above LAST (pushed, but never published), else `N new`, one above
#       both. Other tags are ignored.
#   dist-release.sh build-result FILE N
#       From the output of `ssh -t oso-dist dist-N` in FILE: `commit zip-sha256 cef-version
#       cdn|SHA256`.
#   dist-release.sh publish-result FILE N
#       From the output of `just dist-publish N` in FILE: the zip's SHA-256.
#
# OSO_DIST_HOST (dist@oso-dist, the Host of ~/.ssh/config that reaches the build's own sshd on
# 127.0.0.1) and OSO_DIST_REPOSITORY (OWNER/DISTS) are dist-publish.sh's. Neither is in this
# repository. Each the environment leaves unset or empty is taken from
# ~/.config/oso/dist.env, if there (dist-env.sh).
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}

# The settings file, ~/.config/oso/dist.env, for what the environment leaves unset.
# shellcheck source=packaging/macos/dist-env.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/dist-env.sh"

cef_dir=/usr/local/oso-dist/cef
version_re='[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\+g[0-9a-f]{7,40}\+chromium-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5}'
time_re='[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z'
# As browser-bundle.sh's self_re and list.py's SELF_LINE_RE.
self_re="^self ($version_re) ([0-9]{5}) ([0-9]{5}) (cef_binary_[A-Za-z0-9.+_-]+\\.tar\\.bz2) ([0-9]{1,9}) ([0-9a-f]{64}) $time_re ([0-9]{4}-[0-9]{2}-[0-9]{2})\$"
login_re='^[A-Za-z0-9._-]+@[A-Za-z0-9._-]+$'

number() {
    [[ "$1" =~ ^[1-9][0-9]{0,8}$ ]] || die "'$1' is not a dist number: 1 to 9 digits, no leading zero"
}

# The unexpired lines of the self-built list `file` on `today`, as `version file size sha256`.
self_lines() {
    local file=$1 today=$2 line versions=""
    [[ "$today" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || die "'$today' is not a date"
    if LC_ALL=C grep -q '[^ -~]' "$file"; then
        die "the self-built list holds characters other than printable ASCII"
    fi
    while IFS= read -r line || [ -n "$line" ]; do
        [ -n "$line" ] && [ "${line#\#}" = "$line" ] || continue
        [[ "$line" =~ $self_re ]] || die "the self-built list has a line not in its format: $line"
        local version=${BASH_REMATCH[1]} name=${BASH_REMATCH[4]} size=${BASH_REMATCH[5]}
        local sha=${BASH_REMATCH[6]} expires=${BASH_REMATCH[7]}
        [ "$name" = "cef_binary_${version}_macosarm64_minimal.tar.bz2" ] \
            || die "the self-built list names $name for CEF $version, not its tarball"
        if grep -qxF -- "$version" <<< "$versions"; then
            die "the self-built list has two lines for CEF $version"
        fi
        versions=$(printf '%s\n%s' "$versions" "$version")
        if [[ "$today" > "$expires" ]]; then
            echo "note: the self-built CEF $version expired on $expires; it is not installed" >&2
            continue
        fi
        printf '%s %s %s %s\n' "$version" "$name" "$size" "$sha"
    done < "$file"
}

# Every file name the self-built list `file` names, expired or not.
self_names() {
    sed -n 's/^self [^ ]* [0-9]* [0-9]* \(cef_binary_[A-Za-z0-9.+_-]*\.tar\.bz2\) .*/\1/p' "$1"
}

last_n() {
    local file=$1 line first=1 last=0
    while IFS= read -r line || [ -n "$line" ]; do
        if [ "$first" = 1 ]; then
            [ "$line" = "oso-dists 1" ] || die "dists.txt does not start with 'oso-dists 1'"
            first=0
            continue
        fi
        [[ "$line" =~ ^dist\ ([1-9][0-9]{0,8})\  ]] || die "a line of dists.txt does not fit: $line"
        [ "${BASH_REMATCH[1]}" -gt "$last" ] || die "dists.txt is not in rising N"
        last=${BASH_REMATCH[1]}
    done < "$file"
    echo "$last"
}

# `commit zip-sha256 cef cdn|SHA256` from dist-build.sh's output (a terminal's, so with CRs).
build_result() {
    local file=$1 n=$2 text commit sums sum made cef source
    text=$(tr -d '\r' < "$file")
    commit=$(sed -n "s/^dist-$n: commit \([0-9a-f]\{40\}\)\$/\1/p" <<< "$text")
    [ "$(wc -l <<< "$commit" | tr -d ' ')" = 1 ] && [ -n "$commit" ] \
        || die "the build's output names no one commit of dist-$n"
    sums=$(sed -n 's/^  SHA-256 \([0-9a-f]\{64\}\)$/\1/p' <<< "$text")
    [ "$(wc -l <<< "$sums" | tr -d ' ')" = 1 ] && [ -n "$sums" ] \
        || die "the build's output gives no one SHA-256 of the zip"
    sum=$sums
    made=$(grep '^made .* with CEF ' <<< "$text" || true)
    [ "$(wc -l <<< "$made" | tr -d ' ')" = 1 ] && [ -n "$made" ] \
        || die "the build's output has no one line saying what it made"
    if [[ "$made" =~ \ with\ CEF\ ($version_re)\ \(self-built,\ ADR\ 0266,\ SHA-256\ ([0-9a-f]{64})\),\ signed ]]; then
        cef=${BASH_REMATCH[1]}
        source=${BASH_REMATCH[2]}
    elif [[ "$made" =~ \ with\ CEF\ ($version_re),\ signed ]]; then
        cef=${BASH_REMATCH[1]}
        source=cdn
    else
        die "the build's output does not say which CEF it took"
    fi
    printf '%s %s %s %s\n' "$commit" "$sum" "$cef" "$source"
}

publish_result() {
    local file=$1 n=$2 sum
    sum=$(tr -d '\r' < "$file" \
        | sed -n "s/^published dist-$n: .*, SHA-256 \([0-9a-f]\{64\}\)\$/\1/p")
    [ "$(wc -l <<< "$sum" | tr -d ' ')" = 1 ] && [ -n "$sum" ] \
        || die "the publish's output gives no one SHA-256 of dist-$n"
    echo "$sum"
}

sha_of() {
    local sum
    sum=$(shasum -a 256 "$1")
    echo "${sum%% *}"
}

# Step 2 for one tarball: in cef_dir with its SHA-256, or put there as root's.
install_cef() {
    local version=$1 name=$2 size=$3 sha=$4 keep=$5 have local_dir script
    if [ -f "$cef_dir/$name" ]; then
        have=$(sha_of "$cef_dir/$name")
        if [ "$have" = "$sha" ]; then
            echo "this Mac holds CEF $version with its SHA-256 already"
            return
        fi
    fi
    local_dir=${OSO_CEF_TARBALLS:-$HOME/cef-build/dist}
    [ -f "$local_dir/$name" ] && [ ! -L "$local_dir/$name" ] \
        || die "no $name in $local_dir (OSO_CEF_TARBALLS)"
    [ "$(stat -f %z "$local_dir/$name")" = "$size" ] \
        || die "$name here does not have the $size bytes of its line"
    [ "$(sha_of "$local_dir/$name")" = "$sha" ] \
        || die "$name here does not have the SHA-256 of its line"
    echo "CEF $version here matches its line: $size bytes, SHA-256 $sha"
    # Run by root as one argument of bash -c; its arguments are checked names, sizes and
    # hashes. Root reads the tarball from its standard input, opened here as this user, so it
    # opens no path this user can change, reads at most one byte past the size, checks its own
    # copy, so a change to the file here after the check above is caught, and installs it.
    # shellcheck disable=SC2016 # expanded by root's bash, not here
    script='set -eu
PATH=/usr/bin:/bin:/usr/sbin:/sbin
dir=$1 name=$2 size=$3 sha=$4
shift 4
staging=$(mktemp -d /private/tmp/oso-cef.XXXXXX)
trap "rm -rf \"$staging\"" EXIT
head -c $((size + 1)) > "$staging/$name"
have=$(stat -f %z "$staging/$name")
if [ "$have" != "$size" ]; then
    echo "error: the copy as root has $have bytes, not $size" >&2
    exit 1
fi
have=$(shasum -a 256 "$staging/$name" | cut -d " " -f 1)
if [ "$have" != "$sha" ]; then
    echo "error: the copy as root has the SHA-256 $have, not $sha" >&2
    exit 1
fi
install -d -o root -g wheel -m 755 "$dir"
install -o root -g wheel -m 644 "$staging/$name" "$dir/$name"
have=$(shasum -a 256 "$dir/$name" | cut -d " " -f 1)
if [ "$have" != "$sha" ]; then
    rm -f "$dir/$name"
    echo "error: the installed copy has the SHA-256 $have, not $sha; it is removed" >&2
    exit 1
fi
for old in "$dir"/cef_binary_*_macosarm64_minimal.tar.bz2; do
    [ -e "$old" ] || continue
    kept=0
    for k in "$@"; do
        if [ "$k" = "${old##*/}" ]; then kept=1; fi
    done
    if [ "$kept" = 0 ]; then
        rm -f "$old"
        echo "removed ${old##*/}, which the list no longer names"
    fi
done
ls -l "$dir"'
    echo "Type your password, for sudo to install $name as root:"
    # shellcheck disable=SC2086,SC2024 # `keep` is checked file names, one argument each; the
    # tarball is opened as this user on purpose.
    /usr/bin/sudo -k /bin/bash -c "$script" oso-cef-install "$cef_dir" "$name" "$size" "$sha" \
        $keep < "$local_dir/$name" || die "installing CEF $version failed; nothing is built"
    [ "$(sha_of "$cef_dir/$name")" = "$sha" ] || die "$cef_dir/$name does not have its SHA-256"
    echo "installed CEF $version in $cef_dir: SHA-256 $sha"
}

# Step 3: dist-N signed, pushed and read back, at `commit`.
# Signs dist-N here, unless GitHub or this checkout has it: the first thing that asks.
sign_tag() {
    local n=$1 commit=$2 kind
    if [ -n "$(git ls-remote origin "refs/tags/dist-$n")" ]; then
        git fetch -q origin "refs/tags/dist-$n:refs/tags/dist-$n" \
            || die "could not fetch the tag dist-$n"
    elif ! git rev-parse -q --verify "refs/tags/dist-$n" >/dev/null; then
        [ "$(git config gpg.format || true)" = ssh ] \
            || die "git's gpg.format is not ssh: the dist build checks ssh signatures alone"
        kind=$(signing_key "$(git config user.signingkey || true)")
        echo "signing dist-$n at $commit with $kind"
        git tag -s -m "dist-$n" "dist-$n" "$commit" || die "could not sign dist-$n"
    fi
}

# Checks dist-N, signed by sign_tag, pushes it unless GitHub has it, and reads it back.
tag() {
    local n=$1 commit=$2 local_id remote object
    remote=$(git ls-remote origin "refs/tags/dist-$n" | cut -f 1)
    object=$(git cat-file -p "refs/tags/dist-$n")
    grep -qx "object $commit" <<< "$object" && grep -qx 'type commit' <<< "$object" \
        && grep -qx "tag dist-$n" <<< "$object" \
        || die "the tag dist-$n is not an annotated tag of $commit named dist-$n; if it is an" \
            "old one here that GitHub does not have, remove it (git tag -d dist-$n)"
    grep -qx -- '-----BEGIN SSH SIGNATURE-----' <<< "$object" || die "the tag dist-$n is not signed"
    if [ -n "$(git config gpg.ssh.allowedSignersFile || true)" ]; then
        git verify-tag "dist-$n" 2>/dev/null || die "the tag dist-$n does not verify"
    fi
    local_id=$(git rev-parse "refs/tags/dist-$n")
    if [ -z "$remote" ]; then
        git push -q origin "refs/tags/dist-$n" || die "could not push dist-$n"
        remote=$(git ls-remote origin "refs/tags/dist-$n" | cut -f 1)
    fi
    [ "$remote" = "$local_id" ] || die "GitHub's dist-$n is not the tag here"
    echo "dist-$n is signed and on GitHub, at $commit"
}

# Whether the key `key` (git's user.signingkey) cannot sign without the author: see the
# comment at the top. It replaces asking the author whether the key asked (ADR 0267).
signing_key() {
    local key=$1 public="" private="" type blob
    key_halves "$key"
    read -r type blob _ <<< "$public"
    [[ "$type" =~ ^(sk-)?(ssh|ecdsa)-[A-Za-z0-9@.-]+$ ]] && [[ "$blob" =~ ^[A-Za-z0-9+/]+=*$ ]] \
        || die "the signing key $key is not an ssh public key"
    if [[ "$type" = sk-* ]]; then
        echo "a security key ($type): it asks for a touch itself"
        return
    fi
    # An agent signs with no passphrase: the key must not be in it. No agent, or an empty one,
    # lists nothing.
    if in_agent "$type" "$blob"; then
        die "the signing key $key is loaded in ssh-agent, so it signs without you; remove it" \
            "(ssh-add -d) or sign with a security key (ADR 0267)"
    fi
    [ -n "$private" ] || die "the signing key $key names no private key file, so only an agent" \
        "could sign with it (ADR 0267)"
    [ -f "$private" ] && [ -r "$private" ] || die "cannot read the signing key's private key $private"
    if ssh-keygen -y -P "" -f "$private" >/dev/null 2>&1; then
        die "the signing key $private is not encrypted, so it signs without you; give it a" \
            "passphrase (ssh-keygen -p -f $private) (ADR 0267)"
    fi
    echo "an encrypted key not in ssh-agent ($type): it asks for its passphrase"
}

# Whether ssh-agent holds the public key `type blob`.
in_agent() {
    ssh-add -L 2>/dev/null | awk -v t="$1" -v b="$2" '$1 == t && $2 == b { f = 1 } END { exit !f }'
}

# Sets `public` (its line) and `private` (its file, or empty) from git's user.signingkey.
key_halves() {
    local key=$1
    case $key in
        "") die "git's user.signingkey is not set" ;;
        key::*) public=${key#key::} ;;
        ssh-* | sk-* | ecdsa-*) public=$key ;;
        *)
            # shellcheck disable=SC2088 # a literal ~/ from git's config, expanded here
            case $key in "~/"*) key=$HOME/${key#"~/"} ;; esac
            if [[ "$key" = *.pub ]]; then
                private=${key%.pub}
                public=$(cat "$key" 2>/dev/null) || die "cannot read the signing key $key"
            else
                private=$key
                public=$(cat "$key.pub" 2>/dev/null) || die "cannot read $key.pub, the signing key's public half"
            fi ;;
    esac
}

# The login key's private file for `host`: the first IdentityFile `ssh -G` names that is there
# with its .pub beside it (ssh-add -d removes it by that .pub, asking nothing).
login_key() {
    local host=$1 file
    while read -r file; do
        # shellcheck disable=SC2088 # a literal ~/ from ssh -G, expanded here
        case $file in "~/"*) file=$HOME/${file#"~/"} ;; esac
        if [ -f "$file" ] && [ -f "$file.pub" ]; then
            echo "$file"
            return
        fi
    done < <(ssh -G "$host" 2>/dev/null | awk '$1 == "identityfile" { print $2 }')
    return 1
}

# Refuses a login key that is the signing key (`sign_type sign_blob`); with `check`, nothing
# more. Otherwise a login key with a passphrase goes into ssh-agent for the run, unless the
# agent holds it, with the trap that removes it; one with none needs nothing.
agent_key=""
load_login_key() {
    local host=$1 sign_type=$2 sign_blob=$3 only=${4:-} file type blob rc=0
    if ! file=$(login_key "$host"); then
        [ -n "$only" ] || echo "no IdentityFile with its .pub for $host: ssh asks for the login key as it does"
        return
    fi
    read -r type blob _ < "$file.pub"
    if [ "$type" = "$sign_type" ] && [ "$blob" = "$sign_blob" ]; then
        die "the login key $file is the signing key, which must never sit in ssh-agent: make a" \
            "login key of its own, with no passphrase, as docs/dev/dist-build.md says under" \
            "\"The login key\" (ssh-keygen, one sudo line for dist's authorized_keys, and" \
            "IdentityFile in ~/.ssh/config)"
    fi
    # `check`: that alone, before the tag is signed.
    [ -z "$only" ] || return 0
    if [[ "$type" = sk-* ]] || ssh-keygen -y -P "" -f "$file" >/dev/null 2>&1; then
        echo "the login key $file needs no passphrase: ssh asks nothing"
        return
    fi
    ssh-add -l >/dev/null 2>&1 || rc=$?
    if [ "$rc" = 2 ]; then
        echo "no ssh-agent: ssh asks for the login key's passphrase at each step"
        return
    fi
    if in_agent "$type" "$blob"; then
        echo "the login key $file is in ssh-agent already"
        return
    fi
    echo "the login key $file into ssh-agent for an hour, removed when this ends:"
    agent_key=$file.pub
    trap 'ssh-add -d "$agent_key" >/dev/null 2>&1 || true' EXIT
    trap 'exit 130' INT TERM HUP
    ssh-add -t 3600 "$file" || die "could not load the login key $file into ssh-agent"
}

# The N to release when none is typed: see the comment at the top.
pick_n() {
    local tags=$1 last=$2 top
    top=$(sed -n 's#^[0-9a-f]\{40\}[[:space:]]refs/tags/dist-\([1-9][0-9]\{0,8\}\)$#\1#p' "$tags" \
        | sort -n | tail -n 1)
    top=${top:-0}
    if [ "$top" -gt "$last" ]; then
        echo "$top resuming"
    else
        echo "$((last + 1)) new"
    fi
}

release() {
    local n=${1:-} from=${2:-} host=${OSO_DIST_HOST:-} repo=${OSO_DIST_REPOSITORY:-}
    local work commit index last lines keep="" line built published
    local result b_commit b_sum b_cef b_source p_sum picked="" how
    [ -z "$n" ] || number "$n"
    case "$from" in "" | publish) ;; *) die "the step to start from is 'publish' or none" ;; esac
    [[ "$host" =~ $login_re ]] || die "OSO_DIST_HOST is not set as dist@oso-dist (USER@HOST)"
    [[ "$repo" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] \
        || die "OSO_DIST_REPOSITORY is not set as OWNER/NAME"
    git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "run it from oso's checkout"
    work=target/dist-release
    mkdir -p "$work"

    if [ "$from" != publish ]; then
        # 1. Preflight.
        index=$(mktemp "$work/dists.XXXXXX")
        # gh's status first: on a 404 its output is no base64 for base64 -D to read.
        if content=$(gh api "repos/$repo/contents/dists.txt" --jq .content 2>"$index.err"); then
            printf '%s\n' "$content" | base64 -D > "$index" || die "dists.txt in $repo is not base64"
        else
            grep -q 'HTTP 404' "$index.err" || die "could not read dists.txt in $repo"
            : > "$index"
        fi
        last=0
        [ ! -s "$index" ] || last=$(last_n "$index")
        rm -f "$index" "$index.err"
        if [ -z "$n" ]; then
            git ls-remote --tags origin 'dist-*' > "$work/tags" || die "could not list origin's tags"
            read -r n picked < <(pick_n "$work/tags" "$last")
            if [ "$picked" = resuming ]; then
                echo "no N typed: resuming dist-$n, whose tag is on GitHub but not in dists.txt" \
                    "(last dist-$last). If the dist user built it already, the build refuses it:" \
                    "then run just dist-release $n publish"
            else
                echo "no N typed: dist-$n, one above dists.txt's last (dist-$last) and every dist tag"
            fi
        fi
        # Above the last, as dist-publish.sh and dist-build.sh ask: a build that was never
        # published, or a failed one, uses up its N.
        [ "$n" -gt "$last" ] || die "dists.txt's last is dist-$last, so N must be above it, not $n"
        git fetch -q origin || die "could not fetch origin"
        commit=$(git ls-remote origin "refs/tags/dist-$n^{}" | cut -f 1)
        if [ -n "$commit" ]; then
            echo "dist-$n is on GitHub already, at $commit: going on from there"
        else
            commit=$(git rev-parse "refs/remotes/origin/main^{commit}")
        fi
        [[ "$commit" =~ ^[0-9a-f]{40}$ ]] || die "no commit to build"
        how=new
        [ -z "$(git ls-remote origin "refs/tags/dist-$n")" ] || how=resuming
        echo "dist-$n at commit $commit ($how)"

        built=$work/dist-$n.build.log
    fi

    # The keys, before anything is done, every prompt here: the login key apart from the
    # signing key, the tag signed (its touch or passphrase), then a login key with a
    # passphrase into ssh-agent for the run.
    local sign_key sign_type="" sign_blob=""
    sign_key=$(git config user.signingkey || true)
    if [ -n "$sign_key" ]; then
        read -r sign_type sign_blob _ < <(key_halves "$sign_key" 2>/dev/null && printf '%s\n' "$public" || true)
    fi
    load_login_key "$host" "$sign_type" "$sign_blob" check
    [ "$from" = publish ] || sign_tag "$n" "$commit"
    load_login_key "$host" "$sign_type" "$sign_blob"

    if [ "$from" != publish ]; then
        # 2. The self-built CEF, if the commit lists one.
        lines=""
        if git cat-file -e "$commit:packaging/cef/self-builds.txt" 2>/dev/null; then
            git show "$commit:packaging/cef/self-builds.txt" > "$work/self-builds.txt"
            lines=$(self_lines "$work/self-builds.txt" "$(date -u +%F)")
            keep=$(self_names "$work/self-builds.txt" | tr '\n' ' ')
        fi
        if [ -n "$lines" ]; then
            # The list on fd 3, so that stdin stays the terminal, where sudo asks.
            while read -r version name size sha <&3; do
                install_cef "$version" "$name" "$size" "$sha" "$keep" 3<&-
            done 3<<< "$lines"
            # The same tarballs to the private repository, for dev installs' updaters
            # (ADR 0271), before the tag: a dist never carries a CEF they cannot fetch.
            just cef-self-publish "$commit" || die "publishing the self-built CEF failed; nothing is built"
        else
            echo "the commit lists no self-built CEF in use: the dist takes the CDN's"
        fi

        # 3. The tag.
        tag "$n" "$commit"

        # 4. The build.
        echo "building dist-$n as $host; type the dist user's keychain password when asked"
        # caffeinate: a Mac that sleeps mid-build locks the keychain, and the build fails.
        caffeinate -i -s ssh -t "$host" "dist-$n" | tee "$built" \
            || die "the build of dist-$n failed; see $built"
        result=$(build_result "$built" "$n")
        read -r b_commit b_sum b_cef b_source <<< "$result"
        [ "$b_commit" = "$commit" ] || die "dist-$n was built from $b_commit, not $commit"
        if [ "$b_source" = cdn ]; then
            echo "dist-$n took the CDN's CEF $b_cef"
        else
            line=$(grep -F " $b_source" <<< "$lines" || true)
            [ -n "$line" ] && [ "${line%% *}" = "$b_cef" ] \
                || die "dist-$n took a self-built CEF $b_cef that is not the commit's line"
            echo "dist-$n took the self-built CEF $b_cef, SHA-256 $b_source"
        fi
    fi

    # 5. The publish.
    built=$work/dist-$n.build.log published=$work/dist-$n.publish.log
    just dist-publish "$n" | tee "$published" || die "publishing dist-$n failed; see $published"
    p_sum=$(publish_result "$published" "$n")
    if [ -f "$built" ]; then
        result=$(build_result "$built" "$n")
        read -r _ b_sum _ _ <<< "$result"
        [ "$p_sum" = "$b_sum" ] || die "the published zip's SHA-256 $p_sum is not the built $b_sum"
        echo "released dist-$n: the published zip is the one built, SHA-256 $p_sum"
    else
        echo "released dist-$n, SHA-256 $p_sum; no build output of it here to compare with"
    fi
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    release:0 | release:1 | release:2)
        [ "${1:-}" != publish ] || die "publish needs the N of the dist built: release N publish"
        dist_env
        release "$@" ;;
    pick-n:2) pick_n "$@" ;;
    signing-key:1) signing_key "$@" ;;
    login-key:1) login_key "$@" ;;
    self-lines:2) self_lines "$@" ;;
    last-n:1) last_n "$@" ;;
    build-result:2) build_result "$@" ;;
    publish-result:2) publish_result "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
