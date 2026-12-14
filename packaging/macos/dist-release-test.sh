#!/usr/bin/env bash
# Tests dist-release.sh (ADR 0267, ADR 0272): its readers on sample text, and whole releases
# against stand-in ssh, sudo, caffeinate, gh and just, a temporary repository as origin and a
# throwaway ssh key. The releases run a copy whose CEF folder is a temporary one. Reaches no
# sshd, no GitHub and no network, and installs nothing as root.
# `just script-tests` runs it, and so `just ci`.
set -euo pipefail

# BSD stat and base64 -D, as the script itself needs.
[ "$(uname -s)" = Darwin ] || { echo "skip dist-release-test.sh: a dist is released from a Mac"; exit 0; }

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
script=$here/dist-release.sh
failed=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
unset OSO_DIST_HOST OSO_DIST_REPOSITORY OSO_DIST_ADMIN OSO_CEF_TARBALLS OSO_DIST_SIGNING_KEY
# A copy whose CEF folder is $tmp/fake/cef, beside dist-env.sh as the script needs,
copy=$tmp/script
mkdir "$copy"
cp "$here/dist-env.sh" "$copy/"
# and whose sudo is the stand-in below, never /usr/bin/sudo.
# Its installed dist-build is $tmp/fake/dist-build.
sed -e "s|^cef_dir=/usr/local/oso-dist/cef\$|cef_dir=$tmp/fake/cef|" \
    -e "s|^installed_build=/usr/local/libexec/oso-dist/dist-build\$|installed_build=$tmp/fake/dist-build|" \
    -e "s|/usr/bin/sudo -k |sudo -k |" "$here/dist-release.sh" > "$copy/dist-release.sh"
if ! grep -qx "cef_dir=$tmp/fake/cef" "$copy/dist-release.sh" || grep -q /usr/bin/sudo "$copy/dist-release.sh" \
    || ! grep -qx "installed_build=$tmp/fake/dist-build" "$copy/dist-release.sh"; then
    echo "FAIL setup: the copy's CEF folder, installed dist-build or sudo"
    exit 1
fi

own=160.0.3+g958fac9+chromium-160.0.8195.7
old=159.0.1+gabcdef0+chromium-159.0.8154.59
gone=160.0.1+g1111111+chromium-160.0.8195.1
zip_sha=$(printf 'c%.0s' {1..64})
name() { echo "cef_binary_$1_macosarm64_minimal.tar.bz2"; }

# self_line VERSION SIZE SHA EXPIRES
self_line() {
    printf 'self %s 13300 15800 %s %s %s 2026-12-11T09:00:00Z %s\n' "$1" "$(name "$1")" "$2" "$3" "$4"
}

runs=0
# expect NAME STATUS STDOUT-PART STDERR-PART COMMAND...
expect() {
    local name=$1 status=$2 out=$3 err=$4 got_out got_status=0
    shift 4
    runs=$((runs + 1))
    got_out=$("$@" 2>"$tmp/err") || got_status=$?
    printf "%s\n" "$got_out" > "$tmp/out"
    local got_err
    got_err=$(cat "$tmp/err")
    if [ "$got_status" != "$status" ] || [[ "$got_out" != *"$out"* ]] || [[ "$got_err" != *"$err"* ]]; then
        echo "FAIL $name: status $got_status, stdout [$got_out], stderr [$got_err]"
        failed=1
    else
        echo "ok   $name"
    fi
}

check() {
    runs=$((runs + 1))
    if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi
}

# --- The readers, on sample text.

sha=$(printf 'a%.0s' {1..64})
printf '# a comment\n\n%s\n%s\n' "$(self_line "$own" 1000 "$sha" 2999-12-31)" \
    "$(self_line "$gone" 1000 "$sha" 2026-12-20)" > "$tmp/selfs"
expect "self-lines: the live line, not the expired one" 0 "$own $(name "$own") 1000 $sha" \
    "the self-built CEF $gone expired on 2026-12-20" bash "$script" self-lines "$tmp/selfs" 2026-12-21
check "self-lines: an expired line is left out" \
    "! bash '$script' self-lines '$tmp/selfs' 2026-12-21 2>/dev/null | grep -q '$gone'"
expect "self-lines: a line on its last day" 0 "$gone" "" bash "$script" self-lines "$tmp/selfs" 2026-12-20
self_line "$own" 1000 "$sha" 2999-12-31 | sed "s/$(name "$own")/$(name "$old")/" > "$tmp/wrong-name"
expect "self-lines: a file name of another version" 1 "" "not its tarball" \
    bash "$script" self-lines "$tmp/wrong-name" 2026-12-21
self_line "$own" 1000 abc 2999-12-31 > "$tmp/bad"
expect "self-lines: a line not in its format" 1 "" "not in its format" \
    bash "$script" self-lines "$tmp/bad" 2026-12-21
{ self_line "$own" 1000 "$sha" 2999-12-31; self_line "$own" 1000 "$sha" 2999-12-31; } > "$tmp/twice"
expect "self-lines: two lines of one version" 1 "" "two lines for CEF $own" \
    bash "$script" self-lines "$tmp/twice" 2026-12-21

dist_line() { echo "dist $1 0.1.0 $own 1000 $sha 1 2026-12-11"; }
printf 'oso-dists 1\n%s\n%s\n' "$(dist_line 1)" "$(dist_line 3)" > "$tmp/index"
expect "last-n: the highest N" 0 3 "" bash "$script" last-n "$tmp/index"
printf 'oso-dists 1\n' > "$tmp/index0"
expect "last-n: an index with no build" 0 0 "" bash "$script" last-n "$tmp/index0"
printf 'oso-dists 2\n' > "$tmp/index-bad"
expect "last-n: another header" 1 "" "does not start with" bash "$script" last-n "$tmp/index-bad"

# pick-n TAGS LAST: tags as `git ls-remote --tags` prints them, an annotated one with its ^{}.
tags() { for n in "$@"; do printf '%s\trefs/tags/%s\n%s\trefs/tags/%s^{}\n' "$commit_a" "$n" "$commit_b" "$n"; done; }
commit_a=$(printf 'a%.0s' {1..40}) commit_b=$(printf 'b%.0s' {1..40})
: > "$tmp/tags-none"
expect "pick-n: no tags and no dists.txt" 0 "1 new" "" bash "$script" pick-n "$tmp/tags-none" 0
tags dist-1 > "$tmp/tags-1"
expect "pick-n: dist-1 tagged, not in dists.txt: resume it" 0 "1 resuming" "" \
    bash "$script" pick-n "$tmp/tags-1" 0
tags dist-1 dist-2 dist-3 > "$tmp/tags-3"
expect "pick-n: dists.txt at 2, dist-3 tagged: resume 3" 0 "3 resuming" "" \
    bash "$script" pick-n "$tmp/tags-3" 2
expect "pick-n: every tag published: the next" 0 "4 new" "" bash "$script" pick-n "$tmp/tags-3" 3
tags dist-2 dist-10 > "$tmp/tags-10"
expect "pick-n: by number, not by text" 0 "11 new" "" bash "$script" pick-n "$tmp/tags-10" 10
tags dist-1 dist-x dist-99a dist-07 dist-1.5 > "$tmp/tags-odd"
expect "pick-n: tags that are not a dist number are ignored" 0 "2 new" "" \
    bash "$script" pick-n "$tmp/tags-odd" 1

commit=$(printf 'e%.0s' {1..40})
# build_out N COMMIT CEF-PART: dist-build.sh's output, from a terminal, with CRs.
build_out() {
    printf '%s\r\n' "building dist-$1, commit $2" "Type the dist user's keychain password, to sign and notarize:" \
        "made /x/target/dist/oso-0.1.0-arm64.zip: oso 0.1.0, build $1 (eeeeeee) with CEF $3, signed with a Developer ID, notarized and stapled" \
        "SHA-256 $zip_sha" "dist-$1: commit $2" "  /x/oso-dist/out/dist-$1/oso-0.1.0-arm64.zip" "  SHA-256 $zip_sha"
}
build_out 2 "$commit" "$own (self-built, ADR 0266, SHA-256 $sha)" > "$tmp/build-self"
expect "build-result: a self-built CEF" 0 "$commit $zip_sha $own $sha" "" \
    bash "$script" build-result "$tmp/build-self" 2
build_out 2 "$commit" "$old" > "$tmp/build-cdn"
expect "build-result: the CDN's CEF" 0 "$commit $zip_sha $old cdn" "" \
    bash "$script" build-result "$tmp/build-cdn" 2
expect "build-result: another N" 1 "" "names no one commit of dist-3" \
    bash "$script" build-result "$tmp/build-self" 3
head -n 3 "$tmp/build-self" > "$tmp/build-cut"
expect "build-result: a build that stopped" 1 "" "names no one commit" \
    bash "$script" build-result "$tmp/build-cut" 2
echo "published dist-2: oso 0.1.0, CEF $own, 1000 bytes, SHA-256 $zip_sha" > "$tmp/published"
expect "publish-result: the SHA-256" 0 "$zip_sha" "" bash "$script" publish-result "$tmp/published" 2
expect "publish-result: another N" 1 "" "gives no one SHA-256 of dist-3" \
    bash "$script" publish-result "$tmp/published" 3
expect "an unknown command" 1 "" "usage" bash "$script" nothing

# --- Whole releases, against stand-ins.

fake=$tmp/fake
bin=$tmp/bin
mkdir "$bin"
# ssh: dist@ is the forced command, which prints $fake/build.out; no other host is reached.
cat > "$bin/ssh" <<'EOF'
#!/bin/bash
# -G: the settings ssh would use, here the login key alone.
if [ "$1" = -G ]; then
    echo "hostname 127.0.0.1"
    [ ! -s "$FAKE/login-key" ] || echo "identityfile $(cat "$FAKE/login-key")"
    exit 0
fi
mode=none
while [ $# -gt 0 ]; do
    case $1 in -t | -tt) mode=t; shift ;; -n) mode=n; shift ;; -q) shift ;; -*) shift 2 ;; *) break ;; esac
done
host=$1
shift
echo "ssh $host $*" >> "$FAKE/calls"
# -t needs the release's own stdin (the terminal; here a file).
if [ "$mode" = t ]; then
    [ "$(stat -f %i /dev/fd/0)" = "$(stat -f %i "$FAKE/stdin")" ] \
        || echo "ssh -t $host: stdin is not the terminal" >> "$FAKE/stdin-errors"
fi
case $host in
    dist@*) cat "$FAKE/build.out"; exit "$(cat "$FAKE/build.rc")" ;;
    *) echo "ssh to $host" >> "$FAKE/stdin-errors"; exit 1 ;;
esac
EOF
# caffeinate: runs its command, its flags noted.
cat > "$bin/caffeinate" <<'EOF'
#!/bin/bash
flags=()
while [ $# -gt 0 ]; do case $1 in -*) flags+=("$1"); shift ;; *) break ;; esac; done
echo "caffeinate ${flags[*]} $1" >> "$FAKE/calls"
exec "$@"
EOF
# sudo: only `sudo -k /bin/bash -c SCRIPT ...`, with the tarball as stdin (the password is read
# from the terminal, not stdin). It keeps the script
# and runs it as the person, without its -o root -g wheel.
cat > "$bin/sudo" <<'EOF'
#!/bin/bash
[ "$1" = -k ] && [ "$2" = /bin/bash ] && [ "$3" = -c ] || { echo "sudo $*" >> "$FAKE/stdin-errors"; exit 1; }
stat -f %i /dev/fd/0 > "$FAKE/sudo-stdin"
printf '%s\n' "$4" > "$FAKE/sudo-script"
shift 4
echo "sudo -k /bin/bash -c SCRIPT $*" >> "$FAKE/calls"
exec /bin/bash -c "$(sed 's/-o root -g wheel //' "$FAKE/sudo-script")" "$@"
EOF
cat > "$bin/gh" <<'EOF'
#!/bin/bash
echo "gh $*" >> "$FAKE/calls"
# As gh answers a 404: the error's JSON body on stdout, unfiltered by --jq, and exit 1.
[ -f "$FAKE/dists.txt" ] || {
    echo '{"message":"Not Found","documentation_url":"https://docs.github.com/rest","status":"404"}'
    echo "gh: Not Found (HTTP 404)" >&2
    exit 1
}
base64 -i "$FAKE/dists.txt"
EOF
cat > "$bin/just" <<'EOF'
#!/bin/bash
echo "just $*" >> "$FAKE/calls"
# The self-built CEF to the private repository (ADR 0271): dist-publish-test.sh tests it.
if [ "$1" = cef-self-publish ]; then
    [ ! -e "$FAKE/cef-publish.fail" ] || exit 1
    echo "cef-self.txt in owner/dists lists every self-built CEF in use at $2"
    exit 0
fi
cat "$FAKE/publish.out"
exit "$(cat "$FAKE/publish.rc")"
EOF
chmod +x "$bin"/*

# ssh-add as an agent that holds the keys in $FAKE/agent (type and blob), none when
# $FAKE/no-agent is there. -t and -d are noted in calls; -t adds the key, -d removes it.
cat > "$bin/ssh-add" <<'EOF'
#!/bin/bash
[ ! -e "$FAKE/no-agent" ] || exit 2
case $1 in
    -l | -L)
        [ -s "$FAKE/agent" ] || { echo "The agent has no identities."; exit 1; }
        cat "$FAKE/agent" ;;
    -t)
        echo "ssh-add -t $2 $3" >> "$FAKE/calls"
        [ ! -e "$FAKE/ssh-add.fail" ] || exit 1
        cut -d ' ' -f 1,2 "$3.pub" >> "$FAKE/agent" ;;
    -d)
        echo "ssh-add -d $2" >> "$FAKE/calls"
        line=$(cut -d ' ' -f 1,2 "$2")
        grep -vxF "$line" "$FAKE/agent" > "$FAKE/agent.new" || true
        mv "$FAKE/agent.new" "$FAKE/agent" ;;
    *) exit 2 ;;
esac
EOF
chmod +x "$bin/ssh-add"

# The signing key is encrypted, as the check asks; the tests sign through a stand-in for
# ssh-keygen that uses a plain copy of it, so no passphrase is asked.
ssh-keygen -q -t ed25519 -N '' -C test -f "$tmp/key"
cp "$tmp/key" "$tmp/key-enc"
cp "$tmp/key.pub" "$tmp/key-enc.pub"
ssh-keygen -q -p -P '' -N 'a passphrase' -f "$tmp/key-enc" >/dev/null
cat > "$tmp/sign" <<EOF
#!/bin/bash
args=()
for a in "\$@"; do
    case \$a in "$tmp/key-enc") a=$tmp/key ;; "$tmp/key-enc.pub") a=$tmp/key.pub ;; esac
    args+=("\$a")
done
exec ssh-keygen "\${args[@]}"
EOF
chmod +x "$tmp/sign"
printf 'test@example.com namespaces="git" %s\n' "$(cat "$tmp/key.pub")" > "$tmp/allowed_signers"
# The login key, apart from the signing key and with no passphrase, as dist-build.md has it;
# and one with a passphrase, which goes into ssh-agent for the run.
ssh-keygen -q -t ed25519 -N '' -C login -f "$tmp/login"
ssh-keygen -q -t ed25519 -N 'a passphrase' -C login -f "$tmp/login-enc"
# Another encrypted key, for commits when dist tags have a key of their own, and an
# unencrypted one, not the signing key, which signs a tag the release must refuse.
ssh-keygen -q -t ed25519 -N 'a passphrase' -C commits -f "$tmp/commit-enc"
ssh-keygen -q -t ed25519 -N '' -C other -f "$tmp/other"
# The person's allowed signers lists no key: the release checks the tag against the signing
# key alone, never against this file.
: > "$tmp/allowed_signers_none"
cat > "$tmp/gitconfig" <<EOF
[user]
    name = Test
    email = test@example.com
    signingkey = $tmp/key-enc
[gpg]
    format = ssh
[gpg "ssh"]
    program = $tmp/sign
    allowedSignersFile = $tmp/allowed_signers_none
[init]
    defaultBranch = main
EOF
export GIT_CONFIG_GLOBAL=$tmp/gitconfig GIT_CONFIG_NOSYSTEM=1 FAKE=$fake
export XDG_CONFIG_HOME=$tmp/config
export OSO_DIST_HOST=dist@host OSO_DIST_REPOSITORY=owner/dists
export OSO_CEF_TARBALLS=$tmp/tarballs
mkdir "$OSO_CEF_TARBALLS"
echo "a minimal distribution" > "$OSO_CEF_TARBALLS/$(name "$own")"
own_size=$(stat -f %z "$OSO_CEF_TARBALLS/$(name "$own")")
own_sha=$(shasum -a 256 "$OSO_CEF_TARBALLS/$(name "$own")" | cut -d ' ' -f 1)

# fresh [LIST-SHA]: a new origin, checkout and CEF folder, with dists.txt at dist-1 and
# a self-built list naming `own` (live) and `gone` (expired). Sets `main`.
fresh() {
    local list_sha=${1:-$own_sha}
    rm -rf "$fake" "$tmp/origin.git" "$tmp/work"
    mkdir -p "$fake/cef"
    echo "$tmp/login" > "$fake/login-key"
    echo 0 > "$fake/build.rc"
    echo 0 > "$fake/publish.rc"
    printf 'oso-dists 1\n%s\n' "$(dist_line 1)" > "$fake/dists.txt"
    echo "an older build" > "$fake/cef/$(name "$old")"
    git init -q --bare "$tmp/origin.git"
    git init -q "$tmp/work"
    mkdir -p "$tmp/work/packaging/cef" "$tmp/work/packaging/macos"
    { echo "# the list"; self_line "$own" "$own_size" "$list_sha" 2999-12-31
      self_line "$gone" 1000 "$sha" 2026-12-01; } > "$tmp/work/packaging/cef/self-builds.txt"
    # The commit's dist-build.sh, and the dist side's installed copy of it.
    echo "# the build" > "$tmp/work/packaging/macos/dist-build.sh"
    cp "$tmp/work/packaging/macos/dist-build.sh" "$fake/dist-build"
    git -C "$tmp/work" add -A
    git -C "$tmp/work" commit -q -m one
    git -C "$tmp/work" remote add origin "$tmp/origin.git"
    git -C "$tmp/work" push -q origin main
    main=$(git -C "$tmp/work" rev-parse HEAD)
    build_out 2 "$main" "$own (self-built, ADR 0266, SHA-256 $own_sha)" > "$fake/build.out"
    echo "published dist-2: oso 0.1.0, CEF $own, 1000 bytes, SHA-256 $zip_sha" > "$fake/publish.out"
}

# release ANSWER ARGS...: the release from the checkout, with ANSWER typed at the presence question.
release() {
    local answer=$1
    shift
    echo "$answer" > "$fake/stdin"
    (cd "$tmp/work" && PATH="$bin:$PATH" bash "$copy/dist-release.sh" release "$@" < "$fake/stdin")
}

fresh
expect "a whole release" 0 "released dist-2: the published zip is the one built" "" release yes 2
check "the tarball is installed in the CEF folder" \
    "cmp -s '$fake/cef/$(name "$own")' '$OSO_CEF_TARBALLS/$(name "$own")'"
check "a tarball the list no longer names is removed" "[ ! -e '$fake/cef/$(name "$old")' ]"
check "one sudo -k, which asks each time and keeps no ticket" \
    "[ \"\$(grep -c '^sudo -k /bin/bash -c SCRIPT oso-cef-install $fake/cef ' '$fake/calls')\" = 1 ]"
check "root installs its own checked copy" \
    "grep -qF 'install -o root -g wheel -m 644 \"\$staging/\$name\" \"\$dir/\$name\"' '$fake/sudo-script'"
check "root reads the tarball from stdin, opened as the user, and no path of the user's" \
    "[ \"\$(cat '$fake/sudo-stdin')\" = \"\$(stat -f %i '$OSO_CEF_TARBALLS/$(name "$own")')\" ] \
        && grep -qF 'head -c \$((size + 1)) > \"\$staging/\$name\"' '$fake/sudo-script' \
        && ! grep -q 'cp \|src' '$fake/sudo-script' \
        && ! grep -qF '$OSO_CEF_TARBALLS' '$fake/calls'"
check "ssh -t has the terminal as stdin, and no other ssh is made" "[ ! -e '$fake/stdin-errors' ]"
check "the build runs under caffeinate" "grep -qx 'caffeinate -i -s ssh' '$fake/calls'"
check "the self-built CEF goes to the private repository after sudo, before the build" \
    "awk '/^sudo -k/ { s = NR } /^just cef-self-publish $main\$/ { c = NR } /^ssh dist@host dist-2\$/ { b = NR }
        END { exit !(s && c && b && s < c && c < b) }' '$fake/calls'"
check "a typed N asks no Go on" "! grep -q 'Go on' '$tmp/out'"
check "a login key with no passphrase: no ssh-add, and it says so" \
    "! grep -q '^ssh-add' '$fake/calls' && grep -q 'the login key $tmp/login needs no passphrase' '$tmp/out'"
check "the tag is signed first, before sudo asks" \
    "awk '/^signing dist-2/ { s = NR } /^Type your password, for sudo/ { p = NR } END { exit !(s && p && s < p) }' '$tmp/out'"
check "the dist side's dist-build was checked against the commit's" \
    "grep -q \"the dist side's dist-build is origin/main's\" '$tmp/out'"
check "the key was checked, not asked about" \
    "grep -q 'with an encrypted key not in ssh-agent' '$tmp/out' && ! grep -q 'Type yes' '$tmp/out'"

fresh
expect "no N: dist-2 picked and released, asking nothing" 0 "released dist-2" "" release ""
check "it said which and why, in one line" \
    "grep -q 'no N typed: dist-2, one above' '$tmp/out' && grep -q 'dist-2 at commit $main (new)' '$tmp/out'"
check "and asked no Go on" "! grep -q 'Go on' '$tmp/out'"

fresh
echo "$tmp/login-enc" > "$fake/login-key"
expect "a login key with a passphrase" 0 "released dist-2" "" release "" 2
check "into the agent once, for an hour, before sudo and the build" \
    "[ \"\$(grep -c '^ssh-add -t' '$fake/calls')\" = 1 ] \
        && [ \"\$(grep -m 1 '^ssh-add\\|^sudo\\|^ssh \\|^caffeinate\\|^just' '$fake/calls')\" = 'ssh-add -t 3600 $tmp/login-enc' ]"
check "and out of it at the end" \
    "[ \"\$(tail -n 1 '$fake/calls')\" = 'ssh-add -d $tmp/login-enc.pub' ] && [ ! -s '$fake/agent' ]"
check "after the tag is signed" \
    "awk '/^signing dist-2/ { s = NR } /^the login key .* into ssh-agent/ { a = NR } END { exit !(s && a && s < a) }' '$tmp/out'"

fresh
echo "$tmp/login-enc" > "$fake/login-key"
cut -d ' ' -f 1,2 "$tmp/login-enc.pub" > "$fake/agent"
expect "the login key in the agent already" 0 "released dist-2" "" release "" 2
check "is neither added nor removed" "! grep -q '^ssh-add' '$fake/calls' && [ -s '$fake/agent' ]"
check "and it says so" "grep -q 'the login key $tmp/login-enc is in ssh-agent already' '$tmp/out'"

fresh
echo "$tmp/login-enc" > "$fake/login-key"
touch "$fake/no-agent"
expect "no ssh-agent" 0 "released dist-2" "" release "" 2
check "goes on, saying ssh asks" "grep -q 'no ssh-agent: ssh asks' '$tmp/out' && ! grep -q '^ssh-add' '$fake/calls'"

fresh
echo "$tmp/login-enc" > "$fake/login-key"
echo 1 > "$fake/build.rc"
expect "a failed build" 1 "" "the build of dist-2 failed" release "" 2
check "still takes the login key out of the agent" \
    "grep -qx 'ssh-add -d $tmp/login-enc.pub' '$fake/calls' && [ ! -s '$fake/agent' ]"

fresh
echo "$tmp/login-enc" > "$fake/login-key"
touch "$fake/ssh-add.fail"
expect "a passphrase not given" 1 "" "could not load the login key" release "" 2
check "stops before sudo, the tag and the build" \
    "! grep -q '^sudo\\|^ssh ' '$fake/calls' && [ -z \"\$(git -C '$tmp/origin.git' tag)\" ]"

fresh
echo "$tmp/key-enc" > "$fake/login-key"
expect "the login key is the signing key" 1 "" "is the signing key, which must never sit in ssh-agent" \
    release "" 2
check "the refusal names the steps" "grep -q 'under \"The login key\"' '$tmp/err'"
check "refused before anything" \
    "! grep -q '^ssh-add -t\\|^sudo\\|^ssh ' '$fake/calls' && [ -z \"\$(git -C '$tmp/origin.git' tag)\" ]"
fresh
git -C "$tmp/work" tag -s -m dist-2 dist-2 "$main" && git -C "$tmp/work" push -q origin dist-2
expect "no N, dist-2 tagged but not published: resumed" 0 "released dist-2" "" release ""
check "it said it resumes, and that a dist built already goes on to the publish" \
    "grep -q 'resuming dist-2, whose tag' '$tmp/out' && grep -q 'it goes on to the publish' '$tmp/out' && grep -q '(resuming)' '$tmp/out'"
expect "publish with no N" 1 "" "publish needs the N" bash "$script" release publish
check "the install went through sudo" "grep -q '^sudo -k /bin/bash -c SCRIPT' '$fake/calls'"
check "the signed tag is on origin, at main" \
    "[ \"\$(git -C '$tmp/origin.git' rev-parse 'refs/tags/dist-2^{commit}')\" = '$main' ]"
check "the tag verifies" \
    "git -C '$tmp/work' -c gpg.ssh.allowedSignersFile='$tmp/allowed_signers' verify-tag dist-2 2>/dev/null"
check "the build and the publish ran" "grep -q '^ssh dist@host dist-2$' '$fake/calls' && grep -q '^just dist-publish 2$' '$fake/calls'"
check "the outputs are kept" "[ -s '$tmp/work/target/dist-release/dist-2.build.log' ] && [ -s '$tmp/work/target/dist-release/dist-2.publish.log' ]"

: > "$fake/calls"
expect "run again: the install and the tag are skipped" 0 "dist-2 is on GitHub already" "" \
    release "" 2
check "run again: no sudo" "! grep -q '^sudo' '$fake/calls'"

: > "$fake/calls"
expect "publish alone" 0 "released dist-2: the published zip is the one built" "" release "" 2 publish
check "publish alone builds nothing" "! grep -q '^ssh \\|^just cef-self-publish' '$fake/calls'"
echo "$tmp/login-enc" > "$fake/login-key"
: > "$fake/calls"
expect "publish alone, a login key with a passphrase" 0 "released dist-2" "" release "" 2 publish
check "publish alone loads the login key too" "grep -qx 'ssh-add -t 3600 $tmp/login-enc' '$fake/calls'"
echo "$tmp/key-enc" > "$fake/login-key"
expect "publish alone, the login key is the signing key" 1 "" "is the signing key" release "" 2 publish
echo "$tmp/login" > "$fake/login-key"

fresh
cut -d ' ' -f 1,2 "$tmp/key.pub" > "$fake/agent"
expect "the signing key in the agent: taken out, and the release goes on" 0 "released dist-2" \
    "the signing key $tmp/key-enc was in ssh-agent, where it signs without you: taken out" release "" 2
check "taken out once, by its public half, before it signs" \
    "[ \"\$(grep -c '^ssh-add -d' '$fake/calls')\" = 1 ] && [ ! -s '$fake/agent' ] \
        && grep -q 'signing dist-2 at $main with an encrypted key not in ssh-agent' '$tmp/out'"
check "and says commits sign with it too, naming the setting" \
    "grep -q 'git signs commits with it too (user.signingkey).*OSO_DIST_SIGNING_KEY' '$tmp/err'"
check "the tag signed after it is on origin" \
    "[ \"\$(git -C '$tmp/origin.git' rev-parse 'refs/tags/dist-2^{commit}')\" = '$main' ]"

fresh
git -C "$tmp/work" config user.signingkey "$tmp/commit-enc.pub"
cut -d ' ' -f 1,2 "$tmp/commit-enc.pub" > "$fake/agent"
export OSO_DIST_SIGNING_KEY=$tmp/key-enc.pub
expect "OSO_DIST_SIGNING_KEY: dist tags have a key of their own" 0 "released dist-2" "" release "" 2
check "the tag is signed with it, not with user.signingkey" \
    "git -C '$tmp/work' -c gpg.ssh.allowedSignersFile='$tmp/allowed_signers' verify-tag dist-2 2>/dev/null"
check "the commit key stays in the agent, and nothing is said of it" \
    "[ -s '$fake/agent' ] && ! grep -q '^ssh-add -d' '$fake/calls' && ! grep -q 'note: the signing key' '$tmp/err'"
cut -d ' ' -f 1,2 "$tmp/key.pub" >> "$fake/agent"
git -C "$tmp/work" push -q origin :refs/tags/dist-2
git -C "$tmp/work" tag -d dist-2 >/dev/null
expect "OSO_DIST_SIGNING_KEY in the agent: taken out, the commit key left" 0 "released dist-2" \
    "taken out" release "" 2
check "only the dist key went, with no note on commits" \
    "[ \"\$(cat '$fake/agent')\" = \"\$(cut -d ' ' -f 1,2 '$tmp/commit-enc.pub')\" ] \
        && ! grep -q 'git signs commits with it too' '$tmp/err'"
unset OSO_DIST_SIGNING_KEY

fresh
cut -d ' ' -f 1,2 "$tmp/key.pub" > "$fake/agent"
OSO_DIST_SIGNING_KEY="key::$(cut -d ' ' -f 1,2 "$tmp/key.pub")"
export OSO_DIST_SIGNING_KEY
expect "a key in the agent with no private file: refused, kept" 1 "" "names no private key file" \
    release "" 2
check "the agent keeps it, and no tag is made" \
    "[ -s '$fake/agent' ] && ! grep -q '^ssh-add -d' '$fake/calls' \
        && ! git -C '$tmp/work' rev-parse -q --verify refs/tags/dist-2 >/dev/null"
export OSO_DIST_SIGNING_KEY=$tmp/other
cut -d ' ' -f 1,2 "$tmp/other.pub" > "$fake/agent"
expect "an unencrypted key in the agent: refused, kept" 1 "" "is not encrypted, so it signs without you" \
    release "" 2
check "a refused key: no tag here or on origin, nothing built, the agent untouched" \
    "! git -C '$tmp/work' rev-parse -q --verify refs/tags/dist-2 >/dev/null \
        && [ -z \"\$(git -C '$tmp/origin.git' tag)\" ] && ! grep -q '^ssh dist@\\|^ssh-add' '$fake/calls' \
        && [ -s '$fake/agent' ]"
unset OSO_DIST_SIGNING_KEY
rm -f "$fake/agent"

# A tag on GitHub signed by another key: checked against the signing key, not the person's
# allowed signers, and refused.
fresh
git -C "$tmp/work" -c user.signingkey="$tmp/other" tag -s -m dist-2 dist-2 "$main"
git -C "$tmp/work" push -q origin dist-2
git -C "$tmp/work" tag -d dist-2 >/dev/null
expect "GitHub's dist-2 signed by another key" 1 "" "the tag dist-2 on GitHub does not verify against the signing key" \
    release ""
check "another key's tag: nothing installed or built" "! grep -q '^sudo\\|^ssh dist@' '$fake/calls'"

# A dist-N here that GitHub does not have: a run's that stopped before the push.
fresh
git -C "$tmp/work" tag -s -m dist-2 dist-2 "$main"
echo two > "$tmp/work/two"
git -C "$tmp/work" add two
git -C "$tmp/work" commit -q -m two
git -C "$tmp/work" push -q origin main
old_main=$main
main=$(git -C "$tmp/work" rev-parse HEAD)
build_out 2 "$main" "$own (self-built, ADR 0266, SHA-256 $own_sha)" > "$fake/build.out"
expect "dist-2 here, never pushed, at an older commit" 0 "released dist-2" "" release ""
check "it is deleted and signed again at main, saying so" \
    "grep -q 'dist-2 here, never pushed, is not an annotated tag of $main named dist-2: deleting it and signing it again' '$tmp/out' \
        && [ \"\$(git -C '$tmp/origin.git' rev-parse 'refs/tags/dist-2^{commit}')\" = '$main' ] \
        && [ '$old_main' != '$main' ]"

fresh
git -C "$tmp/work" -c user.signingkey="$tmp/other" tag -s -m dist-2 dist-2 "$main"
expect "dist-2 here, never pushed, signed by another key" 0 "released dist-2" "" release "" 2
check "it is signed again with the signing key" \
    "grep -q 'does not verify against the signing key $tmp/key-enc: deleting it and signing it again' '$tmp/out' \
        && grep -q '^signing dist-2 at $main' '$tmp/out' \
        && git -C '$tmp/work' -c gpg.ssh.allowedSignersFile='$tmp/allowed_signers' verify-tag dist-2 2>/dev/null"

fresh
git -C "$tmp/work" tag -s -m dist-2 dist-2 "$main"
expect "dist-2 here, never pushed, the tag to push" 0 "released dist-2" "" release "" 2
check "it is taken as it is, signing nothing" \
    "grep -q 'dist-2 here, never pushed, is signed at $main: taking it' '$tmp/out' && ! grep -q '^signing dist-2' '$tmp/out'"

# A dist-N here other than GitHub's: GitHub's wins.
fresh
git -C "$tmp/work" tag -s -m dist-2 dist-2 "$main"
git -C "$tmp/work" push -q origin dist-2
git -C "$tmp/work" tag -d dist-2 >/dev/null
git -C "$tmp/work" -c user.signingkey="$tmp/other" tag -s -m "another dist-2" dist-2 "$main"
expect "dist-2 here other than GitHub's" 0 "released dist-2" "" release "" 2
check "GitHub's replaces it" \
    "[ \"\$(git -C '$tmp/work' rev-parse refs/tags/dist-2)\" = \"\$(git -C '$tmp/origin.git' rev-parse refs/tags/dist-2)\" ]"

# The dist side's dist-build is not the commit's: stopped before anything asks.
fresh
echo "# an older build" > "$fake/dist-build"
expect "the dist side's dist-build is not the commit's" 1 "" \
    "$fake/dist-build is not the packaging/macos/dist-build.sh of origin/main ($main): do steps 1 and 2" release "" 2
check "another dist-build: nothing signed, asked, installed or built" \
    "! grep -q '^signing' '$tmp/out' && ! grep -q '^ssh-add\\|^sudo\\|^ssh \\|^just' '$fake/calls' \
        && [ -z \"\$(git -C '$tmp/origin.git' tag)\" ] && ! git -C '$tmp/work' rev-parse -q --verify refs/tags/dist-2 >/dev/null"
rm "$fake/dist-build"
expect "no installed dist-build" 1 "" "no $fake/dist-build: the dist side is not set up" release "" 2
cp "$tmp/work/packaging/macos/dist-build.sh" "$fake/dist-build"
: > "$fake/calls"
expect "publish alone does not check it" 0 "released dist-2" "" bash -c \
    "rm '$fake/dist-build' && cd '$tmp/work' && PATH='$bin:$PATH' bash '$copy/dist-release.sh' release 2 publish < '$fake/stdin'"

# A tag of an older commit, resumed after main's dist-build.sh changed and the dist side took
# it: checked against main's, so it builds.
fresh
git -C "$tmp/work" tag -s -m dist-2 dist-2 "$main"
git -C "$tmp/work" push -q origin dist-2
tagged=$main
echo "# the build, changed" > "$tmp/work/packaging/macos/dist-build.sh"
git -C "$tmp/work" commit -q -am "dist-build changed"
git -C "$tmp/work" push -q origin main
cp "$tmp/work/packaging/macos/dist-build.sh" "$fake/dist-build"
expect "a resumed tag of an older commit, the dist side at main's" 0 "released dist-2" "" release ""
check "it builds the tag's commit" "grep -q 'dist-2 at commit $tagged (resuming)' '$tmp/out'"

# A run that stopped after the build: the next one goes on to the publish.
fresh
echo 1 > "$fake/publish.rc"
expect "a publish that failed" 1 "" "publishing dist-2 failed" release "" 2
cp "$tmp/work/target/dist-release/dist-2.build.log" "$tmp/kept.log"
printf 'error: /Users/dist/oso-dist/out/dist-2 is there already\r\n' > "$fake/build.out"
echo 1 > "$fake/build.rc"
echo 0 > "$fake/publish.rc"
: > "$fake/calls"
expect "run again with no N: dist-2 built already, published" 0 \
    "released dist-2: the published zip is the one built" "" release ""
check "it says so, and compares with the kept build output" \
    "grep -q 'the dist user built dist-2 already: going on to the publish' '$tmp/out' \
        && cmp -s '$tmp/kept.log' '$tmp/work/target/dist-release/dist-2.build.log' \
        && grep -q '^just dist-publish 2$' '$fake/calls'"
check "the refused attempt is kept apart" \
    "grep -lq 'is there already' '$tmp/work/target/dist-release/'dist-2.attempt.*"

fresh
printf 'error: /Users/dist/oso-dist/out/dist-3 is there already\n' > "$fake/build.out"
echo 1 > "$fake/build.rc"
expect "another N's refusal is a failed build" 1 "" "the build of dist-2 failed; see" release "" 2
check "a failed build: no build log, nothing published" \
    "[ ! -e '$tmp/work/target/dist-release/dist-2.build.log' ] && ! grep -q '^just dist-publish' '$fake/calls'"

# signing-key KEY on its own.
key() { (cd "$tmp" && PATH="$bin:$PATH" bash "$script" signing-key "$@"); }
rm -f "$fake/agent"
expect "signing-key: (a) a security key, by its public half" 0 "a security key (sk-ssh-ed25519@openssh.com)" "" \
    key "key::sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29t test"
printf 'sk-ecdsa-sha2-nistp256@openssh.com AAAAInNrLWVjZHNh test\n' > "$tmp/sk.pub"
cut -d ' ' -f 1,2 "$tmp/sk.pub" > "$fake/agent"
expect "signing-key: (a) a security key, even in the agent" 0 "a security key" "" key "$tmp/sk.pub"
rm -f "$fake/agent"
expect "signing-key: (b) encrypted, not in the agent" 0 "an encrypted key not in ssh-agent" "" \
    key "$tmp/key-enc"
expect "signing-key: (b) named by its .pub" 0 "an encrypted key not in ssh-agent" "" \
    key "$tmp/key-enc.pub"
expect "signing-key: (b) named from ~/" 0 "an encrypted key not in ssh-agent" "" \
    env HOME="$tmp" bash -c "PATH='$bin:$PATH' bash '$script' signing-key '~/key-enc'"
cut -d ' ' -f 1,2 "$tmp/key.pub" > "$fake/agent"
expect "signing-key: encrypted, but in the agent" 1 "" "is loaded in ssh-agent" key "$tmp/key-enc"
rm -f "$fake/agent"
expect "signing-key: not encrypted" 1 "" "is not encrypted, so it signs without you" key "$tmp/key"
expect "signing-key: not encrypted, named by its .pub" 1 "" "is not encrypted" key "$tmp/key.pub"
expect "signing-key: a public key alone, not a security key's" 1 "" "names no private key file" \
    key "key::$(cut -d ' ' -f 1,2 "$tmp/key.pub")"
expect "signing-key: a key that cannot be read" 1 "" "cannot read $tmp/none.pub" key "$tmp/none"
expect "signing-key: not set" 1 "" "neither OSO_DIST_SIGNING_KEY nor git's user.signingkey is set" key ""
printf 'not a key\n' > "$tmp/junk.pub"
expect "signing-key: not a public key" 1 "" "is not an ssh public key" key "$tmp/junk.pub"

fresh "$sha"
expect "a tarball here that is not its line's" 1 "" "does not have the SHA-256 of its line" release yes 2
check "a tarball not its line's: no sudo" "! grep -q '^sudo' '$fake/calls'"

fresh
build_out 2 "$main" "$own (self-built, ADR 0266, SHA-256 $sha)" > "$fake/build.out"
expect "a build that took another tarball" 1 "" "not the commit's line" release yes 2
check "a build that took another tarball: the dist is not published" "! grep -q '^just dist-publish' '$fake/calls'"

fresh
build_out 2 "$commit" "$own (self-built, ADR 0266, SHA-256 $own_sha)" > "$fake/build.out"
expect "a build of another commit" 1 "" "was built from $commit" release yes 2

fresh
echo 1 > "$fake/build.rc"
expect "a build that failed" 1 "" "the build of dist-2 failed" release yes 2

fresh
touch "$fake/cef-publish.fail"
expect "the self-built CEF not published" 1 "" "publishing the self-built CEF failed; nothing is built" \
    release yes 2
check "not published: no tag pushed, nothing built" \
    "! grep -q '^ssh dist@' '$fake/calls' && [ -z \"\$(git -C '$tmp/origin.git' tag)\" ]"

fresh
self_line "$gone" 1000 "$sha" 2026-12-01 > "$tmp/work/packaging/cef/self-builds.txt"
git -C "$tmp/work" commit -q -am "expired only"
git -C "$tmp/work" push -q origin main
main=$(git -C "$tmp/work" rev-parse HEAD)
build_out 2 "$main" "$old" > "$fake/build.out"
expect "no self-built CEF in use" 0 "released dist-2" "" release yes 2
check "no self-built CEF: nothing installed or published for it" \
    "! grep -q '^sudo\\|^just cef-self-publish' '$fake/calls'"

fresh
echo "published dist-2: oso 0.1.0, CEF $own, 1000 bytes, SHA-256 $sha" > "$fake/publish.out"
expect "a published zip that is not the built one" 1 "" "is not the built" release yes 2

fresh
expect "an N not above the last" 1 "" "N must be above it, not 1" release yes 1
expect "an N with a leading zero" 1 "" "not a dist number" release yes 02
check "a wrong N: nothing done" "! grep -q '^ssh\\|^sudo' '$fake/calls'"

fresh
rm "$fake/dists.txt"
build_out 1 "$main" "$own (self-built, ADR 0266, SHA-256 $own_sha)" > "$fake/build.out"
echo "published dist-1: oso 0.1.0, CEF $own, 1000 bytes, SHA-256 $zip_sha" > "$fake/publish.out"
expect "the first dist, with no dists.txt yet" 0 "released dist-1" "" release yes 1
check "no decoding error on a 404" "! grep -q base64 '$tmp/err'"

fresh
rm "$fake/dists.txt"
expect "no dists.txt, N=2 accepted (dist-1 built, never published)" 0 "released dist-2" "" \
    release yes 2
check "and no decoding error" "! grep -q base64 '$tmp/err'"

fresh
build_out 3 "$main" "$own (self-built, ADR 0266, SHA-256 $own_sha)" > "$fake/build.out"
echo "published dist-3: oso 0.1.0, CEF $own, 1000 bytes, SHA-256 $zip_sha" > "$fake/publish.out"
expect "an N that skips one, after a failed build" 0 "released dist-3" "" release yes 3

fresh
cp "$OSO_CEF_TARBALLS/$(name "$own")" "$fake/cef/$(name "$own")"
expect "a tarball installed already" 0 "holds CEF $own with its SHA-256 already" "" release yes 2
check "installed already: no sudo" "! grep -q '^sudo' '$fake/calls'"

fresh
mkdir -p "$tmp/bin-refuses"
printf '#!/bin/bash\necho "Sorry, try again." >&2\nexit 1\n' > "$tmp/bin-refuses/sudo"
chmod +x "$tmp/bin-refuses/sudo"
echo yes > "$fake/stdin"
expect "sudo refused: nothing built" 1 "" "installing CEF $own failed; nothing is built" \
    bash -c "cd '$tmp/work' && PATH='$tmp/bin-refuses:$bin:$PATH' bash '$copy/dist-release.sh' release 2 < '$fake/stdin'"
check "sudo refused: no tag, no build" \
    "! grep -q '^ssh ' '$fake/calls' && [ -z \"\$(git -C '$tmp/origin.git' tag)\" ]"

# --- The settings file (dist-env.sh), parsed by dist_env in a shell of its own: its line,
# then the settings as they end up.
env_file=$tmp/config/oso/dist.env
settings() {
    env -u OSO_DIST_HOST -u OSO_DIST_ADMIN -u OSO_DIST_REPOSITORY -u OSO_CEF_TARBALLS \
        -u OSO_DIST_SIGNING_KEY -u SSH_SK_PROVIDER HOME="$tmp/home" "$@" bash -c '
        set -euo pipefail
        die() { echo "error: $*" >&2; exit 1; }
        . "$1"
        dist_env
        for k in $dist_env_keys; do echo "$k=${!k:-}"; done' settings "$here/dist-env.sh"
}
dist_env_file() { mkdir -p "$(dirname "$env_file")"; printf '%s\n' "$@" > "$env_file"; chmod 600 "$env_file"; }
rm -rf "$tmp/config"
expect "settings: no file" 0 "settings: OSO_DIST_HOST (unset), OSO_DIST_REPOSITORY (unset)" "" settings
expect "settings: no file, the environment's" 0 "OSO_DIST_HOST (environment)" "" \
    settings OSO_DIST_HOST=dist@a
dist_env_file "# the dist settings" "" "OSO_DIST_HOST=dist@b" "  # an indented comment" \
    "OSO_DIST_REPOSITORY=owner/dists" "OSO_CEF_TARBALLS=~/cef-build/dist" \
    "OSO_DIST_SIGNING_KEY=~/.ssh/dist.pub" "SSH_SK_PROVIDER=/usr/lib/ssh-keychain.dylib"
expect "settings: from the file, ~/ expanded" 0 "OSO_CEF_TARBALLS=$tmp/home/cef-build/dist" "" settings
check "settings: each from the file, said so" \
    "grep -qF 'OSO_DIST_HOST ($env_file), OSO_DIST_REPOSITORY ($env_file), OSO_CEF_TARBALLS ($env_file), OSO_DIST_SIGNING_KEY ($env_file), SSH_SK_PROVIDER ($env_file)' '$tmp/out' && grep -qx 'SSH_SK_PROVIDER=/usr/lib/ssh-keychain.dylib' '$tmp/out' && grep -qx 'OSO_DIST_SIGNING_KEY=$tmp/home/.ssh/dist.pub' '$tmp/out'"
expect "settings: the environment wins" 0 "OSO_DIST_HOST (environment)" "" settings OSO_DIST_HOST=dist@a
check "settings: the environment's value" "grep -qx 'OSO_DIST_HOST=dist@a' '$tmp/out'"
expect "settings: an empty variable takes the file's" 0 "OSO_DIST_HOST=dist@b" "" settings OSO_DIST_HOST=
expect "settings: a relative XDG_CONFIG_HOME is not taken" 0 "OSO_DIST_HOST (unset)" "" \
    settings XDG_CONFIG_HOME=config
chmod 644 "$env_file"
expect "settings: mode 644" 0 "OSO_DIST_HOST=dist@b" "" settings
chmod 640 "$env_file"
expect "settings: mode 640" 1 "" "has mode 640, not 600 or 644" settings
chmod 600 "$env_file"
mv "$env_file" "$tmp/real.env"
ln -s "$tmp/real.env" "$env_file"
expect "settings: a symlink" 1 "" "is a symlink or not a regular file" settings
rm "$env_file"
refused_env() {
    local name=$1 err=$2
    shift 2
    dist_env_file "$@"
    expect "settings: $name" 1 "" "$err" settings
}
refused_env "an unknown key" "line 2: OSO_DIST_KEY is not one of" "OSO_DIST_HOST=dist@b" "OSO_DIST_KEY=x"
refused_env "PATH" "PATH is not one of" "PATH=/tmp"
refused_env "OSO_DIST_ADMIN, gone with the Mac mini" \
    "line 2: OSO_DIST_ADMIN is no longer used (ADR 0272): remove the line" \
    "OSO_DIST_HOST=dist@oso-dist" "OSO_DIST_ADMIN=admin@host"
refused_env "a quoted value" "line 1: not KEY=VALUE" 'OSO_DIST_HOST="dist@b"'
refused_env "a space around =" "not KEY=VALUE" "OSO_DIST_HOST = dist@b"
refused_env "an empty value" "not KEY=VALUE" "OSO_DIST_HOST="
refused_env "a line that is not KEY=VALUE" "not KEY=VALUE" "export OSO_DIST_HOST=dist@b"
refused_env "a CR at the end" "not KEY=VALUE" $'OSO_DIST_HOST=dist@b\r'
refused_env "a key twice" "line 2: OSO_DIST_HOST is there twice" "OSO_DIST_HOST=dist@b" "OSO_DIST_HOST=dist@c"
dist_env_file 'OSO_DIST_HOST=$(touch '"$tmp"'/ran)'
expect "settings: a value is never run" 0 'OSO_DIST_HOST=$(touch' "" settings
check "settings: nothing ran" "[ ! -e '$tmp/ran' ]"
rm -rf "$tmp/config"

fresh
mkdir -p "$(dirname "$env_file")"
printf 'OSO_DIST_HOST=dist@host\n' > "$env_file"
chmod 600 "$env_file"
echo > "$fake/stdin"
expect "a release takes OSO_DIST_HOST from the file" 0 "released dist-2" "" \
    env -u OSO_DIST_HOST bash -c "cd '$tmp/work' && PATH='$bin:$PATH' bash '$copy/dist-release.sh' release 2 < '$fake/stdin'"
check "and says so first" "head -n 1 '$tmp/out' | grep -qF 'OSO_DIST_HOST ($env_file)'"
rm -rf "$tmp/config"

echo "$runs checks"
exit "$failed"
