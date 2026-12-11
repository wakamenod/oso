#!/usr/bin/env bash
# shellcheck disable=SC2016 # many checks hold the scripts' own text, `$` and all
# Tests the decisions of dist-setup.sh and dist-keychain-setup.sh (`check`), on sample text and
# throwaway keys, certificates and files made here, and the build's own sshd settings and
# LaunchDaemon (ADR 0272) as sshd -T and plutil read them. Needs no root, makes no user, reads
# no keychain and starts no sshd; `just script-tests` runs it, and so `just ci`.
set -euo pipefail

case "$(uname -s)" in
    Darwin | Linux) ;;
    *) echo "skip dist-setup-test.sh: the dist user is set up on macOS"; exit 0 ;;
esac

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
failed=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# expect NAME STATUS STDOUT STDERR-PART SCRIPT ARGS...
expect() {
    local name=$1 status=$2 out=$3 err=$4 script=$5 got_out got_err got_status=0
    shift 5
    got_out=$(bash "$here/$script" "$@" 2>"$tmp/err") || got_status=$?
    got_err=$(cat "$tmp/err")
    if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
        || [[ "$got_err" != *"$err"* ]]; then
        echo "FAIL $name: status $got_status, stdout [$got_out], stderr [$got_err]"
        failed=1
    else
        echo "ok   $name"
    fi
}

# Public keys, made here.
for kind in ed25519 ecdsa rsa; do
    ssh-keygen -q -t "$kind" -N '' -C "sample $kind" -f "$tmp/$kind"
done
ed=$(cat "$tmp/ed25519.pub")
ec=$(cat "$tmp/ecdsa.pub")
rsa=$(cat "$tmp/rsa.pub")
ed_bare=$(cut -d' ' -f1,2 <<< "$ed")

s=dist-setup.sh
expect "an ed25519 key, with its comment" 0 "$ed" "" $s check key "$ed"
expect "an ecdsa key" 0 "$ec" "" $s check key "$ec"
expect "an rsa key" 0 "$rsa" "" $s check key "$rsa"
expect "a key with no comment" 0 "$ed_bare" "" $s check key "$ed_bare"
expect "a key with spaces around it" 0 "$ed" "" $s check key "  $ed  "
expect "a private key" 1 "" "that is a private key" $s check key "$(cat "$tmp/ed25519")"
expect "a private key's first line" 1 "" "that is a private key" $s check key \
    "-----BEGIN OPENSSH PRIVATE KEY-----"
expect "two keys" 1 "" "give one line, one key" $s check key "$ed
$ec"
expect "a key with options" 1 "" "not a public key line" $s check key "restrict,pty $ed"
expect "another type" 1 "" "not a public key line" $s check key "ssh-dss AAAAB3NzaC1kc3M= x"
expect "nothing" 1 "" "not a public key line" $s check key ""
expect "a body that is not base64" 1 "" "the key's body is not base64" $s check key \
    "ssh-ed25519 not-base64 x"
expect "a body that is not a key" 1 "" "ssh-keygen does not read it as a key" $s check key \
    "ssh-ed25519 AAAAAAAA x"
expect "a comment with a quote" 1 "" "or a quote" $s check key "$ed_bare a\"b"
expect "a .pub file" 0 "$ed" "" $s check key-file "$tmp/ed25519.pub"
expect "a private key's file" 1 "" "is a private key; give the .pub file" $s check key-file \
    "$tmp/ed25519"
cat "$tmp/ed25519.pub" "$tmp/ecdsa.pub" > "$tmp/two.pub"
expect "a file of two keys" 1 "" "holds more than one line" $s check key-file "$tmp/two.pub"
expect "no key file" 1 "" "no file" $s check key-file "$tmp/none.pub"

expect "Zig 0.17.0" 0 "" "" $s check zig 0.17.0 0.17
expect "Zig 0.17.1" 0 "" "" $s check zig 0.17.1 0.17
expect "Zig 0.16.0" 1 "" "not 0.17.x" $s check zig 0.16.0 0.17
expect "Zig 0.18.0" 1 "" "not 0.17.x" $s check zig 0.18.0 0.17
expect "Zig 0.170.1" 1 "" "not 0.17.x" $s check zig 0.170.1 0.17
expect "Zig 0.17.1-dev" 1 "" "not 0.17.x" $s check zig 0.17.1-dev.42 0.17
expect "no Zig" 1 "" "not 0.17.x" $s check zig "" 0.17
expect "no series" 1 "" "is not one" $s check zig 0.17.1 ""

# What `sshd -T` prints for the user, among its other settings.
good=(
    "port 22"
    "allowusers dist@127.0.0.1"
    "authenticationmethods publickey"
    "disableforwarding yes"
    "forcecommand /usr/local/libexec/oso-dist/dist-build"
    "authorizedkeysfile /usr/local/etc/oso-dist/authorized_keys"
    "passwordauthentication no"
    "kbdinteractiveauthentication no"
    "allowagentforwarding no"
    "allowtcpforwarding no"
    "allowstreamlocalforwarding no"
    "x11forwarding no"
    "permittunnel no"
    "permituserrc no"
)
printf '%s\n' "${good[@]}" > "$tmp/sshd-good"
expect "sshd as set" 0 "" "" $s check sshd "$tmp/sshd-good"
expect "sshd as set, for another user" 1 "" '"allowusers build@127.0.0.1"' $s check sshd \
    "$tmp/sshd-good" build
sed 's|^allowusers .*|allowusers dist|' "$tmp/sshd-good" > "$tmp/sshd-any-address"
expect "sshd taking the user from any address" 1 "" '"allowusers dist@127.0.0.1"' $s check sshd \
    "$tmp/sshd-any-address"
# macOS's sshd (OpenSSH 10.5p1) prints each key as written in sshd_config's manual.
mac=(
    "Port 22"
    "AddressFamily any"
    "UsePAM yes"
    "AllowUsers dist@127.0.0.1"
    "AuthenticationMethods publickey"
    "DisableForwarding yes"
    "ForceCommand /usr/local/libexec/oso-dist/dist-build"
    "AuthorizedKeysFile /usr/local/etc/oso-dist/authorized_keys"
    "PasswordAuthentication no"
    "KbdInteractiveAuthentication no"
    "AllowAgentForwarding no"
    "AllowTcpForwarding no"
    "AllowStreamLocalForwarding no"
    "X11Forwarding no"
    "PermitTunnel no"
    "PermitUserRC no"
)
printf '%s\n' "${mac[@]}" > "$tmp/sshd-mac"
expect "sshd as set, as macOS prints it" 0 "" "" $s check sshd "$tmp/sshd-mac"
sed 's|^ForceCommand .*|ForceCommand /usr/local/libexec/oso-dist/DIST-BUILD|' "$tmp/sshd-mac" \
    > "$tmp/sshd-mac-value"
expect "a value in another case, as macOS prints it" 1 "" '"forcecommand /usr/local/libexec/oso-dist/dist-build"' \
    $s check sshd "$tmp/sshd-mac-value"
sed 's|^AllowTcpForwarding no|AllowTcpForwarding yes|' "$tmp/sshd-mac" > "$tmp/sshd-mac-forwarding"
expect "sshd forwarding, as macOS prints it" 1 "" '"allowtcpforwarding no"' $s check sshd \
    "$tmp/sshd-mac-forwarding"
sed 's|^ForceCommand |ForceCommandX |' "$tmp/sshd-mac" > "$tmp/sshd-mac-key"
expect "a longer key that starts the same" 1 "" '"forcecommand' $s check sshd "$tmp/sshd-mac-key"
grep -v forcecommand "$tmp/sshd-good" > "$tmp/sshd-no-force"
expect "sshd with no forced command" 1 "" '"forcecommand /usr/local/libexec/oso-dist/dist-build"' \
    $s check sshd "$tmp/sshd-no-force"
sed 's|^authorizedkeysfile .*|authorizedkeysfile .ssh/authorized_keys|' "$tmp/sshd-good" \
    > "$tmp/sshd-own-keys"
expect "sshd reading the user's own keys" 1 "" "authorizedkeysfile" $s check sshd \
    "$tmp/sshd-own-keys"
sed 's|^allowtcpforwarding no|allowtcpforwarding yes|; s|^permituserrc no|permituserrc yes|' \
    "$tmp/sshd-good" > "$tmp/sshd-forwarding"
expect "sshd forwarding" 1 "" '"allowtcpforwarding no" "permituserrc no"' $s check sshd \
    "$tmp/sshd-forwarding"

# The settings file itself, as this Mac's sshd reads it, with a host key made here; on macOS
# alone, whose sshd the file is for.
if [ "$(uname -s)" = Darwin ] && [ -x /usr/sbin/sshd ]; then
    ssh-keygen -q -t ed25519 -N '' -f "$tmp/host"
    sed -e "s|/usr/local/etc/oso-dist/ssh_host_ed25519_key|$tmp/host|" -e 's|@USER@|dist|g' \
        "$here/dist-sshd_config" > "$tmp/sshd_config"
    if /usr/sbin/sshd -T -f "$tmp/sshd_config" -C user=dist,host=localhost,addr=127.0.0.1 \
        > "$tmp/sshd-T" 2>"$tmp/err"; then
        expect "dist-sshd_config, as sshd reads it" 0 "" "" $s check sshd "$tmp/sshd-T"
    else
        echo "FAIL sshd -T does not take dist-sshd_config: $(cat "$tmp/err")"
        failed=1
    fi
else
    echo "skip dist-sshd_config: not macOS's sshd"
fi
if [ "$(uname -s)" = Darwin ]; then
    sed 's|@PORT@|2222|g' "$here/dist-sshd.plist" > "$tmp/plist"
    if plutil -lint -s "$tmp/plist" \
        && [ "$(plutil -extract Sockets.Listeners.SockNodeName raw "$tmp/plist")" = 127.0.0.1 ] \
        && [ "$(plutil -extract Sockets.Listeners.SockServiceName raw "$tmp/plist")" = 2222 ] \
        && ! plutil -extract Sockets.Listeners.Bonjour raw "$tmp/plist" >/dev/null 2>&1 \
        && [ "$(plutil -extract ProgramArguments raw "$tmp/plist")" = 4 ]; then
        echo "ok   dist-sshd.plist: 127.0.0.1:2222 alone, no Bonjour"
    else
        echo "FAIL dist-sshd.plist does not listen on 127.0.0.1:2222 alone"
        failed=1
    fi
fi

# The tools lock: the one in the repository, then broken ones.
series=$(awk '$1 == "zig" { print $2 }' "$here/../../crates/oso-term/ghostty-vt.lock")
got=$(bash "$here/dist-setup.sh" check tools "$here/dist-tools.lock" "$series" | cut -d ' ' -f 1 | tr '\n' ' ')
if [ "$got" = "just minisign zig " ]; then
    echo "ok   dist-tools.lock, with Zig of ghostty-vt.lock's series"
else
    echo "FAIL dist-tools.lock: [$got]"
    failed=1
fi
sum=$(printf 'a%.0s' {1..64})
lock() { printf '%s\n' "$@" > "$tmp/lock"; }
just_line="just 1.52.0 https://example.com/just.tar.gz $sum just"
mini_line="minisign 0.12 https://example.com/minisign.zip $sum minisign"
zig_line="zig 0.17.1 https://example.com/zig.tar.xz $sum zig-0.17.1"
lock "# a comment" "" "$just_line" "$mini_line" "$zig_line"
expect "a lock of three" 0 "$just_line
$mini_line
$zig_line" "" $s check tools "$tmp/lock" 0.17
expect "Zig of another series" 1 "" "not 0.18.x" $s check tools "$tmp/lock" 0.18
lock "$just_line" "$mini_line"
expect "no Zig" 1 "" "no line for zig" $s check tools "$tmp/lock" 0.17
lock "$just_line" "$just_line" "$mini_line" "$zig_line"
expect "a tool twice" 1 "" "just is there twice" $s check tools "$tmp/lock" 0.17
lock "$just_line" "$mini_line" "$zig_line" "make 4.4 https://example.com/make.tar.gz $sum make"
expect "an unknown tool" 1 "" "unknown tool 'make'" $s check tools "$tmp/lock" 0.17
lock "${just_line/https:/http:}" "$mini_line" "$zig_line"
expect "an http address" 1 "" "not an https address" $s check tools "$tmp/lock" 0.17
lock "${just_line/$sum/abc}" "$mini_line" "$zig_line"
expect "a short SHA-256" 1 "" "not 64 hex digits" $s check tools "$tmp/lock" 0.17
lock "${just_line% just} ../just" "$mini_line" "$zig_line"
expect "an entry with a slash" 1 "" "entry is not a name" $s check tools "$tmp/lock" 0.17
lock "$just_line x" "$mini_line" "$zig_line"
expect "a sixth field" 1 "" "more than five fields" $s check tools "$tmp/lock" 0.17
expect "no lock" 1 "" "no tools lock" $s check tools "$tmp/none" 0.17

# Folders root alone can write, and homes.
mkdir -p "$tmp/clone/packaging"
expect "a clone the person owns" 1 "" "is not root's alone" $s check root-tree "$tmp/clone"
if [ "$(uname -s)" = Darwin ]; then
    expect "a folder root owns, under root's" 0 "" "" $s check root-tree /usr/share/misc
fi
mkdir -p "$tmp/Users/closed" "$tmp/Users/open" "$tmp/Users/Shared" "$tmp/Users/world"
chmod 700 "$tmp/Users/closed"
chmod 750 "$tmp/Users/open"
chmod 1777 "$tmp/Users/Shared"
chmod 705 "$tmp/Users/world"
touch "$tmp/Users/.localized"
expect "homes that are not 700, but Shared" 0 "$tmp/Users/open
$tmp/Users/world" "" $s check homes "$tmp/Users"
expect "the port, 2222" 0 "" "" $s check port 2222
expect "a port under 1024" 1 "" "not one from 1024" $s check port 22
expect "a port past 65535" 1 "" "not one from 1024" $s check port 70000
expect "a port that is no number" 1 "" "not one from 1024" $s check port 22a
expect "a last N of 0" 0 "" "" $s check last 0
expect "a last N" 0 "" "" $s check last 12
expect "a last N with a leading zero" 1 "" "is not a number" $s check last 012
expect "a negative last N" 1 "" "is not a number" $s check last -1

printf 'a\n' > "$tmp/wanted"
printf 'a\n' > "$tmp/same"
printf 'b\n' > "$tmp/other"
ln -s "$tmp/same" "$tmp/link"
mkdir "$tmp/dir"
expect "a file as wanted" 0 same "" $s check file "$tmp/same" "$tmp/wanted"
expect "a file that differs" 0 differs "" $s check file "$tmp/other" "$tmp/wanted"
expect "no file" 0 missing "" $s check file "$tmp/none" "$tmp/wanted"
expect "a link to a file as wanted" 0 differs "" $s check file "$tmp/link" "$tmp/wanted"
expect "a folder" 0 differs "" $s check file "$tmp/dir" "$tmp/wanted"

for mode in 755 644 700; do
    chmod "$mode" "$tmp/same"
    expect "mode $mode, its owner's alone" 0 "" "" $s check writable "$tmp/same"
done
for mode in 775 757 666; do
    chmod "$mode" "$tmp/same"
    expect "mode $mode, others' too" 1 "" "can be written by others" $s check writable "$tmp/same"
done
expect "nothing to look at" 1 "" "is not there" $s check writable "$tmp/none"

sha=0123456789ABCDEF0123456789ABCDEF01234567
expect "settings" 0 "" "" $s check settings "$sha" oso-notary
expect "a lower-case SHA-1" 1 "" "not an upper-case SHA-1" $s check settings \
    "$(tr '[:upper:]' '[:lower:]' <<< "$sha")" oso-notary
expect "a short SHA-1" 1 "" "not an upper-case SHA-1" $s check settings ABC oso-notary
expect "a profile with a space" 1 "" "not a profile name" $s check settings "$sha" "oso notary"
expect "a profile with a newline" 1 "" "not a profile name" $s check settings "$sha" "oso
x"

expect "settings needs root" 1 "" "run it with sudo" $s settings "$sha" oso-notary
expect "clean-home needs root" 1 "" "run it with sudo" $s clean-home --dry-run

# A home after a login to the desktop: what the build takes, and what it does not.
home=$tmp/home
mkdir -p "$home/.Trash" "$home/.zsh_sessions" "$home/.claude" "$home/.config/iterm2" "$home/Library"
touch "$home/.CFUserTextEncoding" "$home/.DS_Store" "$home/.lesshst" "$home/.claude.json" \
    "$home/..odd" "$home/visible"
ln -s /etc/hosts "$home/.linked"
stray_got=$(bash "$here/dist-setup.sh" check stray "$home" | LC_ALL=C sort | tr '\n' ' ')
stray_want=$(printf '%s\n' ..odd .claude .claude.json .config .linked | LC_ALL=C sort | tr '\n' ' ')
if [ "$stray_got" = "$stray_want" ]; then
    echo "ok   what a home holds that the build refuses"
else
    echo "FAIL what a home holds that the build refuses: [$stray_got], not [$stray_want]"
    failed=1
fi
mkdir "$tmp/taken"
while IFS= read -r name; do touch "$tmp/taken/$name"; done < <(bash "$here/dist-build.sh" dot-names)
expect "a home of what dist-build takes, alone" 0 "" "" $s check stray "$tmp/taken"
mkdir "$tmp/empty-home"
expect "an empty home" 0 "" "" $s check stray "$tmp/empty-home"

# Whether the user is on the desktop, from `who` and its process names.
printf 'jun      console  Dec  2 09:00\njun      ttys001  Dec  2 09:05\n' > "$tmp/who-admin"
printf 'dist     console  Dec  2 10:00\n' > "$tmp/who-dist"
printf 'dist     ttys002  Dec  2 10:05\n' > "$tmp/who-dist-ssh"
printf '%s\n' cfprefsd distnoted lsd secinitd trustd ctkd > "$tmp/ps-daemons"
printf '%s\n' cfprefsd Dock Finder loginwindow Terminal > "$tmp/ps-desktop"
printf '%s\n' cfprefsd loginwindow > "$tmp/ps-loginwindow"
: > "$tmp/ps-none"
expect "background processes alone" 0 no "" $s check desktop dist "$tmp/who-admin" "$tmp/ps-daemons"
expect "on the console" 0 yes "" $s check desktop dist "$tmp/who-dist" "$tmp/ps-daemons"
expect "a desktop's processes" 0 yes "" $s check desktop dist "$tmp/who-admin" "$tmp/ps-desktop"
expect "loginwindow alone" 0 yes "" $s check desktop dist "$tmp/who-admin" "$tmp/ps-loginwindow"
expect "over ssh, not the desktop" 0 no "" $s check desktop dist "$tmp/who-dist-ssh" "$tmp/ps-daemons"
expect "another user on the console" 0 no "" $s check desktop dist "$tmp/who-admin" "$tmp/ps-none"
expect "nothing at all" 0 no "" $s check desktop dist "$tmp/ps-none" "$tmp/ps-none"
expect "unknown check" 1 "" "usage" $s check nothing
expect "set up without root or on another system" 1 "" "error:" $s --dry-run \
    --signer-key "$tmp/ed25519.pub" --login-key "$tmp/ed25519.pub"
expect "an unknown argument" 1 "" "unknown argument --yes" $s --yes

k=dist-keychain-setup.sh
expect "a key ID" 0 "" "" $k check key-id ABCDE12345
expect "a short key ID" 1 "" "not 10 letters" $k check key-id ABC
expect "a lower-case key ID" 1 "" "not 10 letters" $k check key-id abcde12345
expect "an issuer" 0 "" "" $k check issuer 69a6de7e-1234-47e3-e053-5b8c7c11a4d1
expect "an issuer that is no UUID" 1 "" "not a UUID" $k check issuer 69a6de7e
expect "a profile" 0 "" "" $k check profile oso-notary
expect "a profile with a slash" 1 "" "not a profile name" $k check profile oso/notary
expect "an unknown keychain check" 1 "" "usage" $k check nothing

# A certificate request's answer: a Developer ID Application certificate for the key csr made.
cert() {
    openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=$2" -keyout "$tmp/$1.pem" \
        -outform DER -out "$tmp/$1.cer" 2>/dev/null
}
cert devid "Developer ID Application: Sample Person (BBBBBBBBBB)"
cert other "Developer ID Application: Sample Person (BBBBBBBBBB)"
cert development "Apple Development: Sample Person (AAAAAAAAAA)"
openssl x509 -inform DER -in "$tmp/devid.cer" -out "$tmp/devid-pem.cer"
expect "a Developer ID certificate for the key" 0 "" "" $k check cert "$tmp/devid.pem" "$tmp/devid.cer"
expect "a certificate for another key" 1 "" "is not for the key csr made" $k check cert \
    "$tmp/devid.pem" "$tmp/other.cer"
expect "another kind of certificate" 1 "" "not a Developer ID Application certificate" $k check \
    cert "$tmp/development.pem" "$tmp/development.cer"
expect "a certificate not in DER form" 1 "" "not a certificate in DER form" $k check cert \
    "$tmp/devid.pem" "$tmp/devid-pem.cer"
expect "no key yet" 1 "" "run dist-keychain-setup csr first" $k check cert "$tmp/none.pem" \
    "$tmp/devid.cer"
if [ "$(uname -s)" = Darwin ]; then
    SSH_CONNECTION="1 2 3 4" expect "csr over ssh" 1 "" "run it at the Mac's console" $k csr
fi

# What `security find-identity -p codesigning` prints, with -v (valid only) and without.
dev=0123456789ABCDEF0123456789ABCDEF01234567
cat > "$tmp/valid-none" <<'TEXT'
  1) 1111111111111111111111111111111111111111 "Apple Development: Sample Person (AAAAAAAAAA)"
     1 valid identities found
TEXT
cat > "$tmp/valid-one" <<TEXT
  1) $dev "Developer ID Application: Sample Person (BBBBBBBBBB)"
     1 valid identities found
TEXT
cat > "$tmp/all-untrusted" <<TEXT
Policy: Code Signing
  Matching identities
  1) 1111111111111111111111111111111111111111 "Apple Development: Sample Person (AAAAAAAAAA)"
  2) $dev "Developer ID Application: Sample Person (BBBBBBBBBB)" (CSSMERR_TP_NOT_TRUSTED)
     2 identities found

  Valid identities only
  1) 1111111111111111111111111111111111111111 "Apple Development: Sample Person (AAAAAAAAAA)"
     1 valid identities found
TEXT
cat > "$tmp/all-none" <<'TEXT'
Policy: Code Signing
  Matching identities
  1) 1111111111111111111111111111111111111111 "Apple Development: Sample Person (AAAAAAAAAA)"
     1 identities found

  Valid identities only
     0 valid identities found
TEXT
: > "$tmp/empty"
expect "held but not valid: the intermediate" 0 yes "" $k check intermediate \
    "$tmp/valid-none" "$tmp/all-untrusted"
expect "nothing valid and nothing there" 0 no "" $k check intermediate \
    "$tmp/valid-none" "$tmp/all-none"
expect "valid already" 0 no "" $k check intermediate "$tmp/valid-one" "$tmp/all-untrusted"
expect "no output at all" 0 no "" $k check intermediate "$tmp/empty" "$tmp/empty"

# A clone's .git/config, which git reads as root: nothing in it may run a command or read
# another file.
if [ -x /Library/Developer/CommandLineTools/usr/bin/git ]; then
    printf '[core]\n\trepositoryformatversion = 0\n\tbare = false\n[remote "origin"]\n\turl = https://github.com/o/r.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[branch "main"]\n\tremote = origin\n' > "$tmp/git-config"
    expect "a clone's own git config" 0 "" "" $s check git-config "$tmp/git-config"
    for bad in '[core]\n\tfsmonitor = /tmp/x' '[core]\n\thooksPath = /tmp/h' \
        '[filter "lfs"]\n\tclean = /tmp/x' '[include]\n\tpath = /tmp/c' \
        '[includeIf "gitdir:/"]\n\tpath = /tmp/c' '[core]\n\tsshCommand = /tmp/x' \
        '[diff "x"]\n\ttextconv = /tmp/x' '[alias]\n\tst = !/tmp/x'; do
        { cat "$tmp/git-config"; printf '%b\n' "$bad"; } > "$tmp/git-config-bad"
        expect "a git config with $(printf '%b' "$bad" | tr '\n\t' '  ')" 1 "" "what git would run or read as root" \
            $s check git-config "$tmp/git-config-bad"
    done
fi

# What the review asked for, kept: Apple's tools by their Command Line Tools path, never through
# xcrun or xcode-select; archives unpacked as root's; the key gone before other tools run; the
# home out of Time Machine before the key is made; the request made anew in /Users/Shared.
guard() {
    local name=$1
    shift
    if "$@"; then echo "ok   $name"; else echo "FAIL $name"; failed=1; fi
}
# shellcheck disable=SC2329 # called by guard
no_bare() {
    ! grep -nE '(^[[:space:]]*|\$\(|[|&;][[:space:]]*|[A-Z_]+=[^[:space:]]+[[:space:]]+)(xcrun|git|notarytool|stapler)[[:space:]]' \
        "$1"
}
guard "dist-setup.sh runs no bare git or xcrun" no_bare "$here/dist-setup.sh"
guard "dist-keychain-setup.sh runs no bare notarytool or xcrun" no_bare "$here/dist-keychain-setup.sh"
guard "dist-setup.sh's DEVELOPER_DIR is the Command Line Tools" \
    grep -qx 'export DEVELOPER_DIR=$developer' "$here/dist-setup.sh"
guard "dist-setup.sh runs as root with root's HOME" grep -q 'export TMPDIR=/private/tmp HOME=/var/root' "$here/dist-setup.sh"
guard "git as root runs no hook and no fsmonitor" \
    grep -q -- '-c core.hooksPath=/dev/null -c core.fsmonitor=false -C "$checkout"' "$here/dist-setup.sh"
guard "tools unpacked with no owner or mode of the archive's" \
    grep -q 'tar -x --no-same-owner --no-same-permissions' "$here/dist-setup.sh"
guard "and made root's before they are moved into place" \
    awk '/chown -R root:wheel "\$x\/\$entry"/ { c = NR } /mv "\$x\/\$entry" "\$tools\/zig"/ { m = NR }
        END { exit !(c && m && c < m) }' "$here/dist-setup.sh"
guard "the home out of Time Machine before anything is installed" \
    awk '/tmutil addexclusion -p "\$home"/ { t = NR } /install -d -o root -g wheel -m 755 "\$libexec"/ { i = NR }
        END { exit !(t && i && t < i) }' "$here/dist-setup.sh"
guard "with no Full Disk Access, the sticky exclusion, and a warning if that fails too" \
    grep -q 'tmutil addexclusion -p "$home" 2>/dev/null || tmutil addexclusion "$home"' "$here/dist-setup.sh"
guard "the login key from this Mac alone" \
    grep -qF 'local authorized="restrict,pty,from=\"127.0.0.1\" $login_line"' "$here/dist-setup.sh"
guard "and never the signing key" grep -q 'the login key is the signing key' "$here/dist-setup.sh"
guard "the installed folders checked root's, up to /" \
    grep -q 'for t in "$libexec" "$etc" "$toolchain" /Library/LaunchDaemons /etc/ssh; do' "$here/dist-setup.sh"
guard "clean-home moves through a folder of root's" grep -q 'stage=$(mktemp -d /private/tmp/oso-dist-home' "$here/dist-setup.sh"
guard "finish removes the key right after the import" \
    awk '/security import "\$dir\/identity.p12"/ { i = NR } /rm -rf "\$dir"/ && i && !r { r = NR }
        /store-credentials/ { n = NR } END { exit !(i && r == i + 2 && n > r) }' "$here/dist-keychain-setup.sh"
guard "csr writes the request anew, never through a link" \
    grep -qF '(set -C && cat "$dir/request.csr" > "$shared_csr")' "$here/dist-keychain-setup.sh"
guard "no printed line runs the author's own checkout as root" \
    bash -c '! grep -n "sudo packaging/" "$1"/dist-setup.sh "$1"/dist-keychain-setup.sh' _ "$here"

# What clean-home hands the admin: only the user's own files, never a hard link, which may be a
# second name of a file of root's.
me=$(id -u)
mkdir -p "$tmp/mv/dir/sub"
echo x > "$tmp/mv/dir/sub/file"
echo y > "$tmp/mv/plain"
expect "the user's own folder" 0 "" "" $s check movable "$tmp/mv/dir" "$me"
expect "the user's own file" 0 "" "" $s check movable "$tmp/mv/plain" "$me"
expect "another user's" 1 "" "is not the user's own, or is a hard link" \
    $s check movable "$tmp/mv/plain" 4294967294
ln "$tmp/mv/plain" "$tmp/mv/dir/sub/hard"
expect "a hard link in a folder" 1 "" "$tmp/mv/dir/sub/hard is not the user's own, or is a hard link" \
    $s check movable "$tmp/mv/dir" "$me"
expect "a hard link itself" 1 "" "is not the user's own, or is a hard link" \
    $s check movable "$tmp/mv/plain" "$me"
if [ "$(uname -s)" = Darwin ]; then
    mkdir -p "$tmp/mv/root" && ln /etc/ssh/sshd_config "$tmp/mv/root/x" 2>/dev/null \
        && expect "a hard link to a file of root's" 1 "" "is not the user's own, or is a hard link" \
            $s check movable "$tmp/mv/root" "$me"
fi
guard "clean-home checks each name before it moves any" \
    awk '/movable "\$home\/\$name" "\$uid"/ { c = NR } /mv -- "\$home\/\$name" "\$stage\/\$name"/ { m = NR }
        END { exit !(c && m && c < m) }' "$here/dist-setup.sh"
guard "and hands over only the user's own" \
    grep -qF 'find "$stage" -mindepth 1 -user "$uid" -exec chown -h "$SUDO_USER" {} +' "$here/dist-setup.sh"
guard "the setup checks where it installs before it writes or runs anything there" \
    awk '/^    install_places$/ { p = NR } /^    yes "Do it\?"/ { d = NR } END { exit !(p && d && p < d) }' \
    "$here/dist-setup.sh"

exit "$failed"
