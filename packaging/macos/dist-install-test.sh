#!/usr/bin/env bash
# Tests dist-install.sh (ADR 0270), and its `token` (ADR 0271), against stand-ins for curl,
# security, codesign, spctl, xcode-select, xcrun and pgrep, with a home folder of its own and a
# made-up dist: no network, no keychain. The token is typed into a pseudo-terminal, as a person would. The stand-ins
# record where the token went: they know it from a file, not from their environment. `just script-tests` runs it, and so `just ci`.
set -euo pipefail

if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    echo "skip dist-install-test.sh: dist-install runs on an Apple silicon Mac"
    exit 0
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
script=$here/dist-install.sh
failed=0
runs=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
bin=$tmp/bin fake=$tmp/fake
mkdir -p "$bin"
token=github_pat_11AAAAAAA0abcdefghijklmnopqrstuvwxyz0123456789
cef=160.0.3+g958fac9+chromium-160.0.8195.7

# --- The stand-ins. Each records its arguments; any that holds the token, or whose
# environment does, marks a leak.
cat > "$bin/curl" <<'EOF'
#!/bin/bash
TOKEN=$(cat "$FAKE/token")
for a in "$@"; do [[ "$a" != *"$TOKEN"* ]] || echo "curl argument" >> "$FAKE/leaks"; done
env | grep -qF "$TOKEN" && echo "curl environment" >> "$FAKE/leaks"
echo "curl $*" >> "$FAKE/calls"
out="" fmt="" url="" auth=""
while [ $# -gt 0 ]; do
    case $1 in
        --config) [ "$2" = - ] && auth=$(sed -n 's/^header = "Authorization: Bearer \(.*\)"$/\1/p'); shift 2 ;;
        -o) out=$2; shift 2 ;;
        -w) fmt=$2; shift 2 ;;
        -H | --proto | --max-redirs | --max-filesize | -m) shift 2 ;;
        -*) shift ;;
        *) url=$1; shift ;;
    esac
done
code=200 location=""
case $url in
    https://api.github.com/repos/owner/dists/contents/dists.txt)
        if [ "$auth" != "$TOKEN" ]; then code=401; else cp "$FAKE/dists.txt" "$out"; fi ;;
    https://api.github.com/repos/owner/dists/releases/assets/555)
        if [ "$auth" != "$TOKEN" ]; then code=401; else code=302; location=$(cat "$FAKE/location"); fi ;;
    https://release-assets.githubusercontent.com/*)
        [ -z "$auth" ] || echo "the token sent to the assets host" >> "$FAKE/leaks"
        cp "$FAKE/zip" "$out" ;;
    *) code=404 ;;
esac
fmt=${fmt//%\{http_code\}/$code}
printf '%s' "${fmt//%\{redirect_url\}/$location}"
EOF
cat > "$bin/security" <<'EOF'
#!/bin/bash
TOKEN=$(cat "$FAKE/token")
for a in "$@"; do [[ "$a" != *"$TOKEN"* ]] || echo "security argument" >> "$FAKE/leaks"; done
echo "security $*" >> "$FAKE/calls"
case $1 in
    -i) cat >> "$FAKE/security-in"; touch "$FAKE/keychain" ;;
    find-generic-password) [ -e "$FAKE/keychain" ] ;;
    *) exit 1 ;;
esac
EOF
cat > "$bin/codesign" <<'EOF'
#!/bin/bash
echo "codesign $*" >> "$FAKE/calls"
case $1 in
    --verify) exit "$(cat "$FAKE/codesign.rc")" ;;
    -dv) if [ -e "$FAKE/no-team" ]; then echo "TeamIdentifier=not set" >&2; else echo "TeamIdentifier=ABCDE12345" >&2; fi ;;
esac
EOF
cat > "$bin/spctl" <<'EOF'
#!/bin/bash
echo "spctl $*" >> "$FAKE/calls"
cat "$FAKE/spctl.out" >&2
EOF
cat > "$bin/xcode-select" <<'EOF'
#!/bin/bash
[ -e "$FAKE/tools" ]
EOF
cat > "$bin/xcrun" <<'EOF'
#!/bin/bash
echo "xcrun $*" >> "$FAKE/calls"
exit "$(cat "$FAKE/stapler.rc")"
EOF
# pgrep: what `$FAKE/running` names runs, a program of the bundle a line: `oso`, or
# `oso-session-host`, matched against the pattern asked for.
cat > "$bin/pgrep" <<'EOF'
#!/bin/bash
[ -e "$FAKE/running" ] || exit 1
while IFS= read -r name; do
    if [[ "$*" == *"/MacOS/$name("* ]]; then
        echo 4242
        exit 0
    fi
done < "$FAKE/running"
exit 1
EOF
chmod +x "$bin"/*

# A made-up dist-N app in `dir`.
app() {
    local dir=$1 n=$2
    mkdir -p "$dir/oso.app/Contents/MacOS" "$dir/oso.app/Contents/Resources"
    echo program > "$dir/oso.app/Contents/MacOS/oso"
    plutil -create xml1 "$dir/oso.app/Contents/Info.plist"
    plutil -insert CFBundleVersion -string "$n" "$dir/oso.app/Contents/Info.plist"
    plutil -insert CFBundleShortVersionString -string 0.1.0 "$dir/oso.app/Contents/Info.plist"
    echo 1 > "$dir/oso.app/Contents/Resources/distribution"
    echo "$cef" > "$dir/oso.app/Contents/Resources/cef-version"
}

# fresh [N]: a new home, and dists.txt whose newest is dist-N (3) with a good zip.
fresh() {
    local n=${1:-3} size sha
    rm -rf "$fake" "${tmp:?}/home" "$tmp/src"
    mkdir -p "$fake" "$tmp/home" "$tmp/src"
    app "$tmp/src" "$n"
    ditto -c -k --norsrc --noextattr --keepParent "$tmp/src/oso.app" "$fake/zip"
    size=$(stat -f %z "$fake/zip")
    sha=$(shasum -a 256 "$fake/zip" | cut -d ' ' -f 1)
    printf 'oso-dists 1\ndist 1 0.1.0 %s 100 %s 554 2026-12-01\ndist %s 0.1.0 %s %s %s 555 2026-12-11\n' \
        "$cef" "$sha" "$n" "$cef" "$size" "$sha" > "$fake/dists.txt"
    echo "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=x" \
        > "$fake/location"
    echo "$token" > "$fake/token"
    echo 0 > "$fake/codesign.rc"
    echo 0 > "$fake/stapler.rc"
    echo "source=Notarized Developer ID" > "$fake/spctl.out"
}

# install TYPED [ARGUMENT...]: runs the script, by default with owner/dists, with a
# pseudo-terminal as stdin, typing TYPED at the prompt: once the script turned the terminal's echo
# off. Typed before, it would be echoed, and as nothing here reads the terminal, bash would wait
# for good to turn echo off.
install() {
    local typed=$1
    shift
    [ $# -gt 0 ] || set -- owner/dists
    rm -f "$tmp/out" "$tmp/err"
    env -i HOME="$tmp/home" PATH="$bin:/usr/bin:/bin:/usr/sbin:/sbin" FAKE="$fake" \
        TMPDIR="$tmp/" /usr/bin/python3 -I - "$typed" "$tmp/out" "$tmp/err" "$script" "$@" <<'EOF' || true
import os, subprocess, sys, termios, time
typed, out, err, script = sys.argv[1:5]
master, slave = os.openpty()
env = dict(os.environ)
with open(out, "wb") as o, open(err, "wb") as e:
    child = subprocess.Popen(["bash", script] + sys.argv[5:], stdin=slave, stdout=o, stderr=e, env=env)
    for _ in range(3000):
        if child.poll() is not None or not termios.tcgetattr(slave)[3] & termios.ECHO:
            break
        time.sleep(0.02)
    if child.poll() is None:
        os.write(master, typed.encode() + b"\n")
    child.wait(timeout=60)
    sys.exit(child.returncode)
EOF
}

# expect NAME OUT-PART ERR-PART [TYPED [ARGUMENT...]]: an install, its output holding OUT-PART
# and its errors ERR-PART (an empty ERR-PART: success).
expect() {
    local name=$1 out=$2 err=$3 typed=${4:-$token} got_out got_err
    shift 3
    [ $# -eq 0 ] || shift
    runs=$((runs + 1))
    install "$typed" "$@"
    got_out=$(cat "$tmp/out" 2>/dev/null || true) got_err=$(cat "$tmp/err" 2>/dev/null || true)
    if [[ "$got_out" == *"$out"* ]] && { [ -z "$err" ] && [ -z "$got_err" ] || [ -n "$err" ] && [[ "$got_err" == *"$err"* ]]; }; then
        echo "ok   $name"
    else
        echo "FAIL $name: stdout [$got_out], stderr [$got_err]"
        failed=1
    fi
}

check() {
    runs=$((runs + 1))
    if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi
}

target=$tmp/home/Applications/oso.app
nothing_installed() {
    check "$1: nothing installed" "[ ! -e '$target' ] && [ ! -e '$fake/keychain' ] && [ -z \"\$(ls -A '$tmp/home/Applications' 2>/dev/null)\" ]"
}

fresh
expect "a first install" "installed dist-3 in $target" ""
check "the app is in ~/Applications" "[ \"\$(plutil -extract CFBundleVersion raw '$target/Contents/Info.plist')\" = 3 ]"
check "the token went nowhere else" "[ ! -e '$fake/leaks' ]"
check "nor into its output" "! grep -qF '$token' '$tmp/out' '$tmp/err'"
check "the token is stored for oso alone, on security's stdin" \
    "grep -qx 'add-generic-password -U -s io.github.wakamenod.oso.dists -a owner/dists -T $target -w $token' '$fake/security-in'"
check "the zip came from the newest line's asset" "grep -q 'releases/assets/555' '$fake/calls'"
check "the signature is checked as oso's and notarized" \
    "grep -qF 'identifier \"io.github.wakamenod.oso\" and notarized' '$fake/calls'"
check "no stapler without the developer tools" "! grep -q '^xcrun' '$fake/calls'"
check "it names the partition-list command with the app's team" \
    "grep -qF 'partition-list -S apple-tool:,teamid:ABCDE12345 -s io.github.wakamenod.oso.dists' '$tmp/out'"
check "no staging folder is left" "[ \"\$(ls -A '$tmp/home/Applications')\" = oso.app ]"

fresh
touch "$fake/tools"
expect "with the developer tools, the stapled ticket" "installed dist-3" ""
check "stapler validated it" "grep -q '^xcrun stapler validate' '$fake/calls'"
fresh
touch "$fake/tools"
echo 1 > "$fake/stapler.rc"
expect "no valid ticket" "" "holds no valid ticket"
nothing_installed "no ticket"

fresh
expect "a token GitHub refuses" "" "GitHub refused the token" github_pat_wrong0000000000000000
nothing_installed "a refused token"
fresh
expect "not a token" "" "that is not a GitHub token" "not a token"
check "not a token: nothing fetched" "! grep -q '^curl' '$fake/calls' 2>/dev/null"

fresh
sed -i '' '1s/.*/oso-dists 2/' "$fake/dists.txt"
expect "an index of another format" "" "does not start with 'oso-dists 1'"
fresh
echo "dist 9 junk" >> "$fake/dists.txt"
expect "an index with a bad line" "" "a line of dists.txt does not fit"
fresh
sed -i '' '3s/ [0-9a-f]\{64\} / '"$(printf 'b%.0s' {1..64})"' /' "$fake/dists.txt"
expect "a zip that is not the index's" "" "the zip's SHA-256 is not the index's"
nothing_installed "a wrong SHA-256"
fresh
echo "https://example.com/zip" > "$fake/location"
expect "a redirect elsewhere" "" "somewhere other than release-assets.githubusercontent.com"
fresh
echo "https://release-assets.githubusercontent.com@example.com/zip" > "$fake/location"
expect "a redirect with a user part" "" "somewhere other than"

fresh
xattr -w com.example.provenance x "$tmp/src/oso.app/Contents/MacOS/oso"
ditto -c -k --keepParent "$tmp/src/oso.app" "$fake/zip"
size=$(stat -f %z "$fake/zip") sum=$(shasum -a 256 "$fake/zip" | cut -d ' ' -f 1)
sed -i '' "3s/.*/dist 3 0.1.0 $cef $size $sum 555 2026-12-11/" "$fake/dists.txt"
expect "a zip with AppleDouble entries" "" "AppleDouble or __MACOSX"
nothing_installed "AppleDouble"

fresh
echo 1 > "$fake/codesign.rc"
expect "a signature that does not verify" "" "is not a notarized one of oso's"
nothing_installed "a bad signature"
fresh
echo "source=Developer ID" > "$fake/spctl.out"
expect "Gatekeeper's source not notarized" "" "notarized Developer ID one"
fresh
rm "$tmp/src/oso.app/Contents/Resources/distribution"
ditto -c -k --norsrc --noextattr --keepParent "$tmp/src/oso.app" "$fake/zip"
size=$(stat -f %z "$fake/zip") sum=$(shasum -a 256 "$fake/zip" | cut -d ' ' -f 1)
sed -i '' "3s/.*/dist 3 0.1.0 $cef $size $sum 555 2026-12-11/" "$fake/dists.txt"
expect "an app with no dist mark" "" "is not marked as dist-3"

fresh
mkdir -p "$tmp/home/Applications/oso.app"
expect "an oso.app that is not a dist" "" "is there and is not a dist"
check "not a dist: nothing fetched, no token asked" "! grep -q '^curl' '$fake/calls' 2>/dev/null && ! grep -q 'Token' '$tmp/out'"
fresh
app "$tmp/src2" 2
mkdir -p "$tmp/home/Applications"
ln -s "$tmp/src2/oso.app" "$target"
expect "an oso.app that is a link" "" "is a link: move it away first"
rm -rf "$tmp/src2"
fresh
app "$tmp/home/Applications" 3
expect "the same dist there already" "" "is dist-3 already, not older than the newest, dist-3"
fresh
app "$tmp/home/Applications" 2
echo oso > "$fake/running"
expect "an older dist, running" "" "oso dist-2 is running: quit it"
check "running: said before the token is asked" "! grep -q 'Token' '$tmp/out' && ! grep -q '^curl' '$fake/calls' 2>/dev/null"
check "running: the old app stays" "[ \"\$(plutil -extract CFBundleVersion raw '$target/Contents/Info.plist')\" = 2 ]"
fresh
app "$tmp/home/Applications" 2
echo oso-session-host > "$fake/running"
expect "an older dist, a session's host from it running" "" "a session's host of oso dist-2 still runs"
check "host running: said before the token is asked" "! grep -q 'Token' '$tmp/out' && ! grep -q '^curl' '$fake/calls' 2>/dev/null"
check "host running: the old app stays" "[ \"\$(plutil -extract CFBundleVersion raw '$target/Contents/Info.plist')\" = 2 ]"
fresh
app "$tmp/home/Applications" 2
expect "an older dist, not running: replaced" "installed dist-3" ""
check "replaced: dist-3 is there, and nothing else" \
    "[ \"\$(plutil -extract CFBundleVersion raw '$target/Contents/Info.plist')\" = 3 ] && [ \"\$(ls -A '$tmp/home/Applications')\" = oso.app ]"

# --- token (ADR 0271): the item alone, for oso built from source -------------------------
# dev_app DIR: an oso.app as `just install` makes it, with no dist mark.
dev_app() {
    mkdir -p "$1/oso.app/Contents/MacOS"
    echo program > "$1/oso.app/Contents/MacOS/oso"
}
# no_token_but_keychain NAME: the token is in no file under the test's folder but the stand-in
# keychain's input and the test's own copy, and in no output.
no_token_but_keychain() {
    check "$1: the token went nowhere else" "[ ! -e '$fake/leaks' ]"
    check "$1: in no file but the stand-in keychain" \
        "[ -z \"\$(grep -rlF '$token' '$tmp' | grep -vxF -e '$fake/security-in' -e '$fake/token')\" ]"
}
fresh
dev_app "$tmp/home/Applications"
expect "token: for oso built from source" "stored the token in your login keychain" "" "$token" \
    token owner/dists
check "token: stored for that app alone, on security's stdin" \
    "grep -qx 'add-generic-password -U -s io.github.wakamenod.oso.dists -a owner/dists -T $target -w $token' '$fake/security-in'"
check "token: nothing fetched or installed" \
    "! grep -q '^curl' '$fake/calls' && [ \"\$(ls -A '$tmp/home/Applications')\" = oso.app ] && [ ! -e '$target/Contents/Resources/distribution' ]"
check "token: a Developer ID's team is named" "grep -q 'teamid:ABCDE12345' '$tmp/out'"
no_token_but_keychain "token"
fresh
dev_app "$tmp/home/dev"
touch "$fake/no-team"
expect "token: another app, with no team" "M-x browser-update-check" "" "$token" \
    token owner/dists "$tmp/home/dev/oso.app"
check "token: -T names that app" "grep -q -- '-T $tmp/home/dev/oso.app -w' '$fake/security-in'"
no_token_but_keychain "token, another app"
fresh
expect "token: no app there" "" "is not an oso.app" "$token" token owner/dists
check "token: no app, no token asked" "! grep -q 'Token' '$tmp/out' && [ ! -e '$fake/keychain' ]"
fresh
dev_app "$tmp/home/Applications"
expect "token: a relative app" "" "an absolute path ending in .app" "$token" \
    token owner/dists oso.app
mkdir -p "$tmp/home/my apps"
dev_app "$tmp/home/my apps"
expect "token: an app path with a space" "" "an absolute path ending in .app" "$token" \
    token owner/dists "$tmp/home/my apps/oso.app"
expect "token: not a repository" "" "the dists repository is OWNER/NAME" "$token" token owner
expect "token: not a token typed" "" "that is not a GitHub token" "not a token" token owner/dists
check "token: not a token, nothing stored" "[ ! -e '$fake/keychain' ]"
expect "token: too many words" "" "usage: dist-install.sh" "$token" token owner/dists "$target" x

echo "$runs checks"
exit "$failed"
