#!/usr/bin/env bash
# Tests the decisions of dist-setup.sh and dist-keychain-setup.sh (`check`), on sample text and
# throwaway keys and files made here. Needs no root, makes no user, reads no keychain and starts
# no sshd; `just script-tests` runs it, and so `just ci`.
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
# macOS's sshd (OpenSSH 10.5p1) prints each key as written in sshd_config's manual.
mac=(
    "Port 22"
    "AddressFamily any"
    "UsePAM yes"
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

exit "$failed"
