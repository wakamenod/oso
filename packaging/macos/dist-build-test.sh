#!/usr/bin/env bash
# Tests dist-build.sh's `check-tag` on a temporary repository, with throwaway ssh keys made
# here (ADR 0210), its `cef-self-dir` (ADR 0266) and `root-tree` (ADR 0272), and that the
# build's PATH names nothing the admin's own user can change. Reads no keychain and fetches
# nothing from the network; `just script-tests` runs it, and so `just ci`. The build itself
# runs only as the dist user, through its own sshd.
set -euo pipefail

case "$(uname -s)" in
    Darwin | Linux) ;;
    *) echo "skip dist-build-test.sh: the dist build runs on macOS"; exit 0 ;;
esac

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
failed=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The tests' own git settings, never the person's.
export GIT_CONFIG_GLOBAL=$tmp/gitconfig GIT_CONFIG_NOSYSTEM=1
unset SSH_AUTH_SOCK
git config --global user.name "Sample Author"
git config --global user.email author@example.com
git config --global init.defaultBranch main
git config --global gpg.format ssh

ssh-keygen -q -t ed25519 -N '' -C author -f "$tmp/author"
ssh-keygen -q -t ed25519 -N '' -C other -f "$tmp/other"
printf 'author@example.com namespaces="git" %s\n' "$(cat "$tmp/author.pub")" > "$tmp/signers"

repo=$tmp/repo
git init -q "$repo"
git -C "$repo" commit -q --allow-empty -m first
git -C "$repo" commit -q --allow-empty -m second
head=$(git -C "$repo" rev-parse HEAD)
url=file://$repo

signed() { git -C "$repo" -c user.signingkey="$tmp/$1" tag -s -m "$2" "$2" "${3:-HEAD}"; }

signed author dist-5
signed author dist-12
signed other dist-6
git -C "$repo" tag -a -m dist-7 dist-7
git -C "$repo" tag dist-8
signed author dist-9
git -C "$repo" update-ref refs/tags/dist-10 "$(git -C "$repo" rev-parse dist-9)"
signed author dist-11 'HEAD^{tree}'
# A tag with a gpg signature, which nothing here can make, written as an object.
pgp=$(printf 'object %s\ntype commit\ntag dist-15\ntagger Sample Author <author@example.com> 0 +0000\n\ndist-15\n-----BEGIN PGP SIGNATURE-----\nAAAA\n-----END PGP SIGNATURE-----\n' "$head" \
    | git -C "$repo" hash-object -t tag -w --stdin)
git -C "$repo" update-ref refs/tags/dist-15 "$pgp"
# Settings that let any signature pass, if check-tag read the person's: a stand-in
# ssh-keygen that says every signature is good. Like the real one, it reads the signed
# payload git sends to `-Y verify` before it answers: git fails the check when its write
# meets a pipe the program has already closed, whatever the program printed.
cat > "$tmp/any-signature" <<'FAKE'
#!/bin/sh
case "$*" in
    *find-principals*) echo author@example.com ;;
    *) cat > /dev/null
       echo 'Good "git" signature for author@example.com with ED25519 key SHA256:x' ;;
esac
FAKE
chmod +x "$tmp/any-signature"
printf '[gpg "ssh"]\n\tprogram = %s\n' "$tmp/any-signature" > "$tmp/hostile"
GIT_CONFIG_GLOBAL=$tmp/hostile git -C "$repo" -c gpg.ssh.allowedSignersFile=/dev/null \
    verify-tag dist-6 >/dev/null 2>"$tmp/err" \
    || { echo "FAIL setup: the stand-in ssh-keygen does not pass dist-6: $(cat "$tmp/err")"; failed=1; }

runs=0
# expect NAME STATUS STDOUT STDERR-PART TAG [LAST] [SIGNERS]
expect() {
    local name=$1 status=$2 out=$3 err=$4 tag=$5 last=${6:-0} signers=${7:-$tmp/signers}
    local got_out got_err got_status=0
    runs=$((runs + 1))
    got_out=$(bash "$here/dist-build.sh" check-tag "$url" "$tag" "$signers" "$last" \
        "$tmp/work-$runs" 2>"$tmp/err") || got_status=$?
    got_err=$(cat "$tmp/err")
    if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
        || [[ "$got_err" != *"$err"* ]]; then
        echo "FAIL $name: status $got_status, stdout [$got_out], stderr [$got_err]"
        failed=1
    else
        echo "ok   $name"
    fi
}

expect "signed by the author" 0 "$head" "" dist-5 4
expect "signed by the author, first build" 0 "$head" "" dist-12
expect "the same N again" 1 "" "dist-5 is not above the last build, dist-5" dist-5 5
expect "a lower N" 1 "" "dist-5 is not above the last build, dist-12" dist-5 12
expect "signed by another key" 1 "" "not signed by a key the allowed signers list" dist-6
: > "$tmp/no-signers"
expect "no allowed signer" 1 "" "not signed by a key the allowed signers list" dist-5 0 "$tmp/no-signers"
expect "no allowed-signers file" 1 "" "no allowed-signers file at $tmp/none" dist-5 0 "$tmp/none"
expect "a gpg signature" 1 "" "dist-15 has no ssh signature" dist-15
GIT_CONFIG_GLOBAL=$tmp/hostile expect "another key, with settings that pass anything" 1 "" \
    "not signed by a key the allowed signers list" dist-6
expect "unsigned" 1 "" "dist-7 has no ssh signature" dist-7
expect "lightweight" 1 "" "dist-8 is not an annotated tag" dist-8
expect "a signed tag under another name" 1 "" "names itself 'dist-9'" dist-10
expect "a tree, not a commit" 1 "" "dist-11 points at a tree, not a commit" dist-11
expect "not in the repository" 1 "" "could not fetch dist-99" dist-99
expect "N is 0" 1 "" "'dist-0' is not a dist tag" dist-0
expect "a leading zero" 1 "" "'dist-05' is not a dist tag" dist-05
expect "ten digits" 1 "" "'dist-1234567890' is not a dist tag" dist-1234567890
expect "another name" 1 "" "'v1.0' is not a dist tag" v1.0
expect "two words" 1 "" "'dist-5 x' is not a dist tag" "dist-5 x"
expect "an option" 1 "" "'--upload-pack=x' is not a dist tag" --upload-pack=x
expect "a last that is no number" 1 "" "'4x' is not a number" dist-5 4x
mkdir "$tmp/work-$((runs + 1))"
expect "the directory is there already" 1 "" "work-$((runs + 1)) is there already" dist-5

# dot-names is a word of the script's arguments, never of the forced command: from ssh, it is
# taken as a tag and refused, and prints nothing.
names=$(bash "$here/dist-build.sh" dot-names)
if grep -qxF .CFUserTextEncoding <<< "$names" && grep -qxF .Trash <<< "$names"; then
    echo "ok   dot-names lists what the home may hold"
else
    echo "FAIL dot-names lists what the home may hold: [$names]"
    failed=1
fi
got_status=0
got_out=$(SSH_ORIGINAL_COMMAND=dot-names bash "$here/dist-build.sh" < /dev/null 2>"$tmp/err") \
    || got_status=$?
if [ "$got_status" = 1 ] && [ -z "$got_out" ] && grep -q '^error:' "$tmp/err"; then
    echo "ok   dot-names from ssh is refused"
else
    echo "FAIL dot-names from ssh: status $got_status, stdout [$got_out], stderr [$(cat "$tmp/err")]"
    failed=1
fi

# cef-self-dir (ADR 0266): root-owned folders only, so on macOS, where stat is BSD's and
# /var/empty is root's and empty. A tarball in a root-owned folder needs root to make here.
if [ "$(uname -s)" = Darwin ]; then
    # self_dir NAME STATUS STDOUT STDERR-PART DIR
    self_dir() {
        local name=$1 status=$2 out=$3 err=$4 dir=$5 got_out got_status=0
        got_out=$(bash "$here/dist-build.sh" cef-self-dir "$dir" 2>"$tmp/err") || got_status=$?
        if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
            || [[ "$(cat "$tmp/err")" != *"$err"* ]]; then
            echo "FAIL cef-self-dir $name: status $got_status, stdout [$got_out], stderr [$(cat "$tmp/err")]"
            failed=1
        else
            echo "ok   cef-self-dir $name"
        fi
    }
    self_dir "missing" 0 "" "" "$tmp/no-cef"
    self_dir "root's and empty" 0 /var/empty "" /var/empty
    mkdir "$tmp/cef"
    self_dir "the person's" 1 "" "must belong to root" "$tmp/cef"
    ln -s /var/empty "$tmp/cef-link"
    self_dir "a link" 1 "" "is not a directory" "$tmp/cef-link"
    : > "$tmp/cef-file"
    self_dir "a file" 1 "" "is not a directory" "$tmp/cef-file"

    # root_tree NAME STATUS STDERR-PART DIR
    root_tree() {
        local name=$1 status=$2 err=$3 dir=$4 got_status=0
        bash "$here/dist-build.sh" root-tree "$dir" 2>"$tmp/err" || got_status=$?
        if [ "$got_status" != "$status" ] || [[ "$(cat "$tmp/err")" != *"$err"* ]]; then
            echo "FAIL root-tree $name: status $got_status, stderr [$(cat "$tmp/err")]"
            failed=1
        else
            echo "ok   root-tree $name"
        fi
    }
    root_tree "root's and empty" 0 "" /var/empty
    root_tree "root's, with root's files" 0 "" /usr/share/misc
    root_tree "a link to root's" 1 "is not a folder" /usr/share/zoneinfo
    mkdir -p "$tmp/tools/bin"
    root_tree "the person's" 1 "must belong to root" "$tmp/tools"
fi

# The build's PATH: the toolchain's, the tools' and the system's, nothing from Homebrew or
# /usr/local/bin, which the admin's own user can change on the author's Mac (ADR 0272).
build_path=$(sed -n 's/^    export PATH=//p' "$here/dist-build.sh" | head -n 1)
# shellcheck disable=SC2016 # the script's text, not this shell's
want_path='$toolchain/cargo/bin:$tools/bin:$tools/zig:/usr/bin:/bin:/usr/sbin:/sbin'
if [ "$build_path" = "$want_path" ]; then
    echo "ok   the build's PATH"
else
    echo "FAIL the build's PATH: [$build_path], not [$want_path]"
    failed=1
fi
# shellcheck disable=SC2016 # the script's text, not this shell's
if grep -q '^    export RUSTUP_HOME=$toolchain/rustup DEVELOPER_DIR=$developer ' "$here/dist-build.sh" \
    && grep -qx 'developer=/Library/Developer/CommandLineTools' "$here/dist-build.sh"; then
    echo "ok   the build takes Apple's tools from the Command Line Tools"
else
    echo "FAIL the build does not set DEVELOPER_DIR to the Command Line Tools"
    failed=1
fi
# The keychain held for 2 hours between the unlock and the lock, as a compile on a loaded Mac
# outlasts its 10 minutes, and its 10 minutes back before each lock, the trap's too. Read from
# the script's text: the build runs only as the dist user.
# shellcheck disable=SC2016 # the script's text, not this shell's
if awk '/^    security unlock-keychain "\$keychain"$/ { u = NR }
        /^    keychain_timeout 7200$/ && u && !h { h = NR }
        /OSO_DIST_NUMBER=\$n just dist$/ && h && !d { d = NR }
        /^    keychain_timeout 600$/ && d && !r { r = NR }
        /^    security lock-keychain "\$keychain"$/ && r && !l { l = NR }
        END { exit !(u && h && d && r && l) }' "$here/dist-build.sh" \
    && grep -qF "trap '[ -z \"\$held\" ] || keychain_timeout 600; security lock-keychain \"\$keychain\" || true;" \
        "$here/dist-build.sh"; then
    echo "ok   the build holds the keychain for 2 hours, and puts its 10 minutes back before each lock"
else
    echo "FAIL the build's keychain timeout around just dist, or in its trap"
    failed=1
fi

exit "$failed"
