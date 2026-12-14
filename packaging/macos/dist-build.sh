#!/bin/bash
# Builds a dist from a tag the author signed, as the `dist` user on the author's Mac (ADR 0210,
# ADR 0272).
#
#   dist-build.sh
#       The build. The build's own sshd, on 127.0.0.1 alone, runs it as the `dist` user's
#       forced command, and the tag is what the author typed after the host: `ssh -t oso-dist
#       dist-N`. It takes nothing else from its arguments or the environment: the repository is
#       the constant below, the settings and the allowed signers are root-owned files in
#       /usr/local/etc/oso-dist, and the Rust toolchain and the tools dist-tools.lock pins
#       (just, minisign, Zig) are root-owned in /usr/local/oso-dist. Apple's tools are the
#       Command Line Tools', root's too, never Xcode's in /Applications, which an admin can
#       rename without sudo (ADR 0272). Everything else a build fetches or caches (Cargo's
#       home, the vendor directory, Zig's caches, temporary files) is new in its work
#       directory, so nothing one build leaves is used by the next. A self-built
#       CEF's tarball, when the tag's packaging/cef/self-builds.txt names one, is taken from
#       /usr/local/oso-dist/cef, root-owned too, and checked there against the tag's line
#       (ADR 0266).
#   dist-build.sh, with `get dist-N` typed: `ssh oso-dist get dist-N > FILE`
#       Writes the zip a build of dist-N left in ~/oso-dist/out/dist-N to its output, and
#       nothing else, for `just dist-publish`, run as the author's own user (ADR 0211). It
#       builds, signs and unlocks nothing.
#   dist-build.sh check-tag URL TAG SIGNERS LAST DIR
#       Fetches TAG alone from URL into the new repository DIR and checks it as the build does:
#       its name, an annotated tag that names itself TAG and points at a commit, an ssh
#       signature that SIGNERS allows, and N above LAST. Prints the commit's id. Builds
#       nothing; dist-build-test.sh tests it.
#   dist-build.sh cef-self-dir DIR
#       Prints DIR when it is a folder of self-built CEF tarballs that root alone can write,
#       nothing when it is missing, and refuses otherwise, as the build does with
#       /usr/local/oso-dist/cef (ADR 0266). dist-build-test.sh tests it.
#   dist-build.sh root-tree DIR
#       Passes when root owns DIR and all in it, links aside, and no one else can write any of
#       it, as the build asks of the tools and the Command Line Tools (ADR 0272).
#       dist-build-test.sh tests it.
#   dist-build.sh dot-names
#       The names starting with `.` that the dist user's home may hold, one a line: those macOS
#       and a shell make. Any other stops a build; `dist-setup.sh clean-home` moves them away.
#
# /bin/bash, not `env bash`: the build runs before any PATH of its own is trusted.
set -euo pipefail

# The public repository a dist is built from.
repository=https://github.com/wakamenod/oso.git
etc=/usr/local/etc/oso-dist
# rustup's home and its proxies (cargo, rustc), installed by an admin (docs/dev/dist-build.md).
toolchain=/usr/local/oso-dist
# Self-built CEF tarballs, put there by an admin (ADR 0266; docs/dev/dist-build.md).
cef_self=$toolchain/cef
# just, minisign (bin/) and Zig (zig/), installed by an admin from dist-tools.lock (ADR 0272).
tools=$toolchain/tools
# Apple's compilers, linker, git, notarytool and stapler: the Command Line Tools, root's.
developer=/Library/Developer/CommandLineTools

die() {
    echo "error: $*" >&2
    exit 1
}

# git with no settings but these: none from the system's or `dist`'s files, which `dist`
# could change, no hooks, and only an ssh signature checked, by ssh-keygen, never by gpg.
g() {
    local dir=$1
    shift
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 git -C "$dir" \
        -c core.hooksPath=/dev/null -c gpg.program=false -c gpg.x509.program=false \
        -c gpg.ssh.program=ssh-keygen "$@"
}

# The N of a tag named dist-N: 1 to 9 digits, no leading zero.
tag_number() {
    [[ "$1" =~ ^dist-([1-9][0-9]{0,8})$ ]] || die "'$1' is not a dist tag: dist-N, N from 1"
    echo "${BASH_REMATCH[1]}"
}

check_tag() {
    local url=$1 tag=$2 signers=$3 last=$4 dir=$5 n line object="" type="" name="" signed=0
    n=$(tag_number "$tag")
    [[ "$last" =~ ^(0|[1-9][0-9]{0,8})$ ]] || die "the last build's number '$last' is not a number"
    [ "$n" -gt "$last" ] || die "$tag is not above the last build, dist-$last"
    [ -f "$signers" ] || die "no allowed-signers file at $signers"
    [ ! -e "$dir" ] && [ ! -L "$dir" ] || die "$dir is there already"
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git init -q --template= "$dir"
    g "$dir" fetch -q --no-tags --depth 1 "$url" "+refs/tags/$tag:refs/tags/$tag" \
        || die "could not fetch $tag"
    [ "$(g "$dir" cat-file -t "refs/tags/$tag")" = tag ] || die "$tag is not an annotated tag"
    # The header names what the signature covers: the object, its type and the tag's own name.
    while IFS= read -r line; do
        [ -n "$line" ] || break
        case $line in
            "object "*) object=${line#object } ;;
            "type "*) type=${line#type } ;;
            "tag "*) name=${line#tag } ;;
        esac
    done < <(g "$dir" cat-file tag "refs/tags/$tag")
    [ "$name" = "$tag" ] || die "the tag fetched as $tag names itself '$name'"
    [ "$type" = commit ] || die "$tag points at a $type, not a commit"
    [[ "$object" =~ ^[0-9a-f]{40}([0-9a-f]{24})?$ ]] || die "$tag names no object"
    # Read whole first: grep -q ending the pipe early could fail it under pipefail.
    while IFS= read -r line; do
        [ "$line" != "-----BEGIN SSH SIGNATURE-----" ] || signed=1
    done < <(g "$dir" cat-file tag "refs/tags/$tag")
    [ "$signed" = 1 ] || die "$tag has no ssh signature"
    g "$dir" -c gpg.ssh.allowedSignersFile="$signers" verify-tag "$tag" 2>/dev/null \
        || die "$tag is not signed by a key the allowed signers list"
    echo "$object"
}

# The names starting with `.` the home may hold, which no build's tool reads: macOS's, Finder's
# and a shell's history.
dot_names() {
    printf '%s\n' .CFUserTextEncoding .DS_Store .Trash .sh_history .bash_history .zsh_history \
        .zsh_sessions .lesshst
}

# Root owns it and nobody else can write it, so `dist` cannot change it.
root_only() {
    local owner mode
    read -r owner mode < <(stat -f '%u %Lp' "$1") || die "cannot read $1"
    [ "$owner" = 0 ] && [ $((8#$mode & 8#022)) = 0 ] \
        || die "$1 must belong to root and be writable by root alone (docs/dev/dist-build.md)"
}

# Root owns `dir` and all in it (links aside), and nobody else can write any of it.
root_tree() {
    local dir=$1 found
    [ -d "$dir" ] && [ ! -L "$dir" ] || die "$dir is not a folder"
    root_only "$dir"
    found=$(find "$dir" \( ! -user 0 -o -perm -020 -o -perm -002 \) ! -type l -print -quit)
    [ -z "$found" ] \
        || die "$found must belong to root and be writable by root alone (docs/dev/dist-build.md)"
}

# The folder of self-built CEF tarballs (ADR 0266), if there is one: a directory, not a link,
# that root alone can write, holding only such files. Prints it, or nothing when it is missing.
cef_self_dir() {
    local dir=$1 file
    [ -e "$dir" ] || [ -L "$dir" ] || return 0
    [ -d "$dir" ] && [ ! -L "$dir" ] || die "$dir is not a directory"
    root_only "$dir"
    for file in "$dir"/* "$dir"/.[!.]* "$dir"/..?*; do
        [ -e "$file" ] || [ -L "$file" ] || continue
        [[ "${file##*/}" =~ ^cef_binary_[A-Za-z0-9.+_-]+_macosarm64_minimal\.tar\.bz2$ ]] \
            && [ -f "$file" ] && [ ! -L "$file" ] \
            || die "$file is not a CEF tarball; an admin removes it (docs/dev/dist-build.md)"
        root_only "$file"
    done
    echo "$dir"
}

# The keychain locks on sleep, and after `seconds` without use. Changed only while it is
# unlocked, by this build; a failure is said, not fatal: the lock that follows still holds.
keychain_timeout() {
    security set-keychain-settings -l -u -t "$1" "$keychain" < /dev/null \
        || echo "warning: could not set the keychain to lock after $1 seconds without use" >&2
}

build() {
    # Nothing from Homebrew or /usr/local/bin: on the author's Mac the author's user can change
    # them (ADR 0272).
    export PATH=$toolchain/cargo/bin:$tools/bin:$tools/zig:/usr/bin:/bin:/usr/sbin:/sbin
    export RUSTUP_HOME=$toolchain/rustup DEVELOPER_DIR=$developer ZIG=$tools/zig/zig
    umask 077
    # state, work and keychain stay global: the EXIT trap reads them after build returns.
    local tag n self identity="" profile="" key value last commit zips cef_dir
    [ "$(id -u)" != 0 ] || die "never as root"
    [ -t 0 ] || die "needs a terminal for the keychain's password: ssh -t oso-dist dist-N"
    tag=${SSH_ORIGINAL_COMMAND:-}
    n=$(tag_number "$tag")
    self=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
    for key in "$self" "$(dirname "$self")" "$etc" "$etc/settings" "$etc/allowed_signers" \
        "$toolchain" "$toolchain/cargo" "$toolchain/cargo/bin" "$RUSTUP_HOME" \
        "$RUSTUP_HOME/toolchains" "$RUSTUP_HOME/update-hashes" "$developer" \
        "$(dirname "$developer")" /Library /usr/local/libexec /usr/local/etc /usr/local /usr /; do
        root_only "$key"
    done
    for key in "$tools/bin/just" "$tools/bin/minisign" "$tools/zig/zig" "$developer/usr/bin/clang"; do
        [ -x "$key" ] || die "no $key: an admin runs dist-setup.sh (docs/dev/dist-build.md)"
    done
    root_tree "$tools"
    root_tree "$developer"
    while read -r key value; do
        case $key in
            identity) identity=$value ;;
            profile) profile=$value ;;
            "" | "#"*) ;;
            *) die "$etc/settings: unknown setting '$key'" ;;
        esac
    done < "$etc/settings"
    [[ "$identity" =~ ^[0-9A-F]{40}$ ]] || die "$etc/settings: identity is not an upper-case SHA-1"
    [[ "$profile" =~ ^[A-Za-z0-9._-]+$ ]] || die "$etc/settings: profile is not a profile name"
    cef_dir=$(cef_self_dir "$cef_self")

    state=$HOME/oso-dist
    mkdir -p "$state/out"
    [ ! -e "$state/out/$tag" ] || die "$state/out/$tag is there already"
    keychain=$HOME/Library/Keychains/login.keychain-db
    mkdir "$state/lock" 2>/dev/null \
        || die "another build holds $state/lock; remove it if none runs"
    work=""
    held=""
    # Whatever ends the build, the keychain is locked, with its own timeout back if the build
    # changed it, and the work directory goes.
    trap '[ -z "$held" ] || keychain_timeout 600; security lock-keychain "$keychain" || true; [ -z "$work" ] || rm -rf "$work"; rmdir "$state/lock"' EXIT
    trap 'exit 130' INT TERM HUP
    security lock-keychain "$keychain"
    last=0
    [ ! -f "$state/last-build" ] || last=$(cat "$state/last-build")
    work=$(mktemp -d "$state/work.XXXXXX")
    # cargo reads .cargo/config.toml in every folder above the one it runs in, whatever its
    # home, so one a build left there would change the next.
    key=$work
    while :; do
        [ ! -e "$key/.cargo" ] && [ ! -L "$key/.cargo" ] \
            || die "$key/.cargo is there: cargo would read it; an admin removes it"
        [ "$key" != / ] || break
        key=$(dirname "$key")
    done
    # Tools read settings from dot files in the home (git's, curl's, .netrc, ~/.config), which
    # a build could leave for the next: only those macOS and a shell make may be there.
    for key in "$HOME"/.[!.]* "$HOME"/..?*; do
        [ -e "$key" ] || [ -L "$key" ] || continue
        dot_names | grep -qxF -- "${key##*/}" \
            || die "$key is there: a build's tools may read it; an admin moves it away (dist-setup.sh clean-home)"
    done
    export CARGO_HOME=$work/cargo OSO_VENDOR_DIR=$work/vendor TMPDIR=$work/tmp \
        ZIG_GLOBAL_CACHE_DIR=$work/zig-global ZIG_LOCAL_CACHE_DIR=$work/zig-local \
        GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
    mkdir "$CARGO_HOME" "$OSO_VENDOR_DIR" "$TMPDIR"

    commit=$(check_tag "$repository" "$tag" "$etc/allowed_signers" "$last" "$work/oso")
    echo "building $tag, commit $commit"
    g "$work/oso" checkout -q --detach "$commit"
    cd "$work/oso"
    just ghostty-vt
    echo "Type the dist user's keychain password, to sign and notarize:"
    security unlock-keychain "$keychain"
    # The keychain locks itself after 10 minutes without use (dist-keychain-setup), and the
    # compile between the unlock and codesign can take longer on a loaded Mac: 2 hours while the
    # build holds it, still locked on sleep. A build killed before its trap leaves the 2 hours,
    # which the next build's lock at its start and the 10 minutes it puts back again bound.
    held=1
    keychain_timeout 7200
    # Set or empty, never the caller's: just dist takes a self-built CEF from it alone.
    OSO_CEF_SELF_DIR=$cef_dir OSO_SIGN_IDENTITY=$identity OSO_NOTARY_PROFILE=$profile \
        OSO_DIST_NUMBER=$n just dist
    keychain_timeout 600
    held=""
    security lock-keychain "$keychain"

    zips=(target/dist/oso-*-arm64.zip)
    [ ${#zips[@]} = 1 ] && [ -f "${zips[0]}" ] && [ -f "${zips[0]}.sha256" ] \
        || die "just dist left no one zip in target/dist"
    mkdir "$state/out/$tag"
    mv "${zips[0]}" "${zips[0]}.sha256" "$state/out/$tag/"
    printf '%s\n' "$n" > "$state/last-build.new"
    mv "$state/last-build.new" "$state/last-build"
    echo "$tag: commit $commit"
    echo "  $state/out/$tag/$(basename "${zips[0]}")"
    echo "  SHA-256 $(cut -d' ' -f1 "$state/out/$tag/$(basename "${zips[0]}").sha256")"
}

# The zip of a finished build, to standard output.
serve() {
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    local tag=$1 dir zips
    tag_number "$tag" > /dev/null
    [ ! -t 1 ] || die "the zip goes to a file: ssh HOST get $tag > FILE"
    [ ! -e "$HOME/oso-dist/lock" ] || die "a build is running; take $tag after it"
    dir=$HOME/oso-dist/out/$tag
    [ -d "$dir" ] && [ ! -L "$dir" ] || die "no build $tag on this Mac"
    zips=("$dir"/oso-*-arm64.zip)
    [ ${#zips[@]} = 1 ] && [ -f "${zips[0]}" ] && [ ! -L "${zips[0]}" ] \
        || die "$dir holds no one zip"
    cat "${zips[0]}"
}

case "${1:-}:$#" in
    :0)
        case ${SSH_ORIGINAL_COMMAND:-} in
            "get "*) serve "${SSH_ORIGINAL_COMMAND#get }" ;;
            *) build ;;
        esac ;;
    check-tag:6) shift; check_tag "$@" ;;
    cef-self-dir:2) shift; cef_self_dir "$@" ;;
    root-tree:2) shift; root_tree "$@" ;;
    dot-names:1) dot_names ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
