#!/bin/bash
# Puts the Developer ID key and the notary profile into the dist user's login keychain (ADR 0210,
# ADR 0272; docs/dev/dist-build.md), as that user, at the Mac's console.
#
#   dist-keychain-setup csr
#       Makes a new RSA 2048 key in ~/oso-dist-key (mode 700) and a certificate request for it
#       (/usr/bin/openssl), and copies the request, which is public, to
#       /Users/Shared/oso-dist.csr, for a Developer ID Application certificate made in the Apple
#       Developer site. The key never leaves this home.
#   dist-keychain-setup finish [--cer FILE] [--p8 FILE] [--key-id ID] [--issuer UUID]
#        [--profile NAME]
#       Once the certificate is made: sets the keychain's password apart from the login
#       password, if asked (security asks for both); checks that the certificate (by default
#       /Users/Shared/developerID_application.cer) is a Developer ID Application one for the
#       key `csr` made; imports the pair, the key for /usr/bin/codesign alone, and lets codesign
#       use it without a dialog; then, as the form below, Apple's G2 intermediate if needed,
#       the notary profile, the lock after 10 minutes and on sleep, and the identity's SHA-1.
#       It removes ~/oso-dist-key, and ends with the line an admin types.
##   dist-keychain-setup [--p12 FILE] [--p8 FILE] [--key-id ID] [--issuer UUID] [--profile NAME]
#       An identity brought as a .p12 instead, as on a Mac set up before ADR 0272, or to import
#       one again. dist-setup.sh installs it as /usr/local/libexec/oso-dist/dist-keychain-setup. What is not
#       given is asked: the .p12 (the Developer ID Application certificate with its key), the .p8
#       (an App Store Connect API key with the Developer role), its key ID and issuer, and the
#       profile's name (oso-notary unless given). It lists what it will do and asks once, then
#       imports the key for codesign alone, lets codesign use it without a dialog, stores the
#       notary profile, locks the keychain after 10 minutes and on sleep, and reads the
#       identity's SHA-1. An identity that the keychain holds but does not take as valid, as a
#       new user with no Xcode lacks Apple's "Developer ID Certification Authority" (G2)
#       intermediate, gets that certificate, fetched from apple.com over HTTPS and checked
#       against the SHA-256 written below before it is imported. It ends with the one line an admin types to write the settings, and
#       asks whether to delete the .p12 and the .p8.
#   dist-keychain-setup check WHAT ...
#       The forms it takes, for dist-setup-test.sh: `key-id ID`, `issuer UUID`, `profile NAME`;
#       `intermediate VALID ALL`, which says `yes` when the files of `find-identity -v` and
#       of `find-identity` show no valid Developer ID Application identity but one there; and
#       `cert KEY CER`, which passes when the DER certificate CER is a Developer ID Application
#       one for the PEM key KEY.
#
# It reads no password itself: `security` and `notarytool` ask for them, hidden.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# Where `csr` keeps the new key until `finish` imports it, and where the request goes.
key_dir_name=oso-dist-key
shared_csr=/Users/Shared/oso-dist.csr
# Apple's tools from the Command Line Tools, root's, never through xcode-select, which may name
# an Xcode in /Applications that an admin can replace without sudo (ADR 0272).
developer=/Library/Developer/CommandLineTools
shared_cer=/Users/Shared/developerID_application.cer

# Apple's Developer ID Certification Authority (G2), the intermediate a Developer ID Application
# certificate is issued by, valid until 2031-09-17. Its SHA-256, read on 2026-12-02 from the file
# at this address, which `openssl verify` showed is signed by Apple Root CA (SHA-256
# b0b1730ecbc7ff4505142c49f1295e6eda6bcaed7e2c68c5be91b5a11001f024).
g2_address=https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer
g2_sha256=f16cd3c54c7f83cea4bf1a3e6a0819c8aaa8e4a1528fd144715f350643d2df3a

die() {
    echo "error: $*" >&2
    exit 1
}

key_id_fits() { [[ "$1" =~ ^[A-Z0-9]{10}$ ]] || die "the key ID is not 10 letters and digits"; }
issuer_fits() {
    [[ "$1" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]] \
        || die "the issuer is not a UUID"
}
profile_fits() { [[ "$1" =~ ^[A-Za-z0-9._-]+$ ]] || die "the profile is not a profile name"; }

# How many Developer ID Application identities `find-identity` lists in the text on stdin, valid
# or not: its lines `N) SHA-1 "Developer ID Application: …"`, a reason after some.
developer_ids() {
    grep -Ec '^[[:space:]]*[0-9]+\)[[:space:]]+[0-9A-Fa-f]{40}[[:space:]]+"Developer ID Application: ' || true
}

# `yes` when `find-identity -v`'s text (the file `valid`) shows no Developer ID Application
# identity and `find-identity`'s (the file `all`) shows one: the keychain holds the key and its
# certificate, but cannot trust it, for want of the intermediate.
needs_intermediate() {
    if [ "$(developer_ids < "$1")" = 0 ] && [ "$(developer_ids < "$2")" -ge 1 ]; then
        echo yes
    else
        echo no
    fi
}

# Fetches Apple's G2 intermediate into `work`, checks its SHA-256, and imports it into
# `keychain`.
import_intermediate() {
    local keychain=$1 work=$2 file
    file=$work/DeveloperIDG2CA.cer
    curl -q --proto '=https' --tlsv1.2 -fsS --max-time 60 --max-filesize 65536 -o "$file" "$g2_address" \
        || die "could not fetch $g2_address"
    [ "$(shasum -a 256 "$file" | cut -d' ' -f1)" = "$g2_sha256" ] \
        || die "the certificate at $g2_address is not the one whose SHA-256 this script holds"
    security import "$file" -k "$keychain"
}

# The DER certificate `cer` is a Developer ID Application certificate, and its public key is the
# PEM key `key`'s. Prints nothing: the certificate's name holds a person's name and Team ID.
cert_fits() {
    local key=$1 cer=$2 subject a b
    [ -f "$key" ] || die "no key at $key: run dist-keychain-setup csr first"
    [ -f "$cer" ] || die "no certificate at $cer"
    subject=$(openssl x509 -inform DER -in "$cer" -noout -subject 2>/dev/null) \
        || die "$cer is not a certificate in DER form, as the Apple Developer site gives it"
    [[ "$subject" == *"Developer ID Application: "* ]] \
        || die "$cer is not a Developer ID Application certificate"
    a=$(openssl x509 -inform DER -in "$cer" -noout -pubkey 2>/dev/null) || die "$cer holds no key"
    b=$(openssl pkey -in "$key" -pubout 2>/dev/null) || die "$key is not a private key"
    [ "$a" = "$b" ] || die "$cer is not for the key csr made: make it from $shared_csr"
}

check() {
    case "${1:-}:$#" in
        cert:3) cert_fits "$2" "$3" ;;
        key-id:2) key_id_fits "$2" ;;
        intermediate:3) needs_intermediate "$2" "$3" ;;
        issuer:2) issuer_fits "$2" ;;
        profile:2) profile_fits "$2" ;;
        *) die "usage: see the comment at the top of $0" ;;
    esac
}

# Asks `question`, and gives the answer.
ask() {
    local answer
    read -r -p "$1 " answer < /dev/tty
    echo "$answer"
}

# developer-id.sh, beside this script as installed or in the repository.
pick() {
    local picker
    for picker in "$here/developer-id" "$here/developer-id.sh"; do
        if [ -f "$picker" ]; then
            bash "$picker" pick
            return
        fi
    done
    die "developer-id.sh is not beside this script"
}

setup() {
    local p12="" p8="" key_id="" issuer="" profile=oso-notary
    while [ $# -gt 0 ]; do
        case $1 in
            --p12) p12=${2:?}; shift ;;
            --p8) p8=${2:?}; shift ;;
            --key-id) key_id=${2:?}; shift ;;
            --issuer) issuer=${2:?}; shift ;;
            --profile) profile=${2:?}; shift ;;
            *) die "unknown argument $1: see the comment at the top of $0" ;;
        esac
        shift
    done
    [ "$(uname -s)" = Darwin ] || die "this sets up a Mac's keychain"
    [ "$(id -u)" != 0 ] || die "run it as the dist user, not as root"
    [ -z "${SSH_CONNECTION:-}" ] \
        || die "run it at the Mac's console, logged in as this user: the keychain asks there"
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    developer_tools
    local keychain=$HOME/Library/Keychains/login.keychain-db
    [ -f "$keychain" ] || die "no login keychain at $keychain: log in at the console once"

    # What there is already: a valid identity, or one held but not trusted.
    local identities have="" untrusted=no work
    work=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$work'" EXIT
    identities=$(security find-identity -v -p codesigning "$keychain" 2>/dev/null || true)
    have=$(pick <<< "$identities" 2>/dev/null || true)
    if [ -z "$have" ]; then
        printf '%s\n' "$identities" > "$work/valid"
        security find-identity -p codesigning "$keychain" > "$work/all" 2>/dev/null || true
        untrusted=$(needs_intermediate "$work/valid" "$work/all")
    fi
    if [ -z "$have" ] && [ "$untrusted" = no ]; then
        [ -n "$p12" ] || p12=$(ask "The .p12 of the Developer ID Application certificate and its key:")
        [ -f "$p12" ] || die "no file $p12"
    fi
    [ -n "$p8" ] || p8=$(ask "The .p8 of the App Store Connect API key (Developer role):")
    [ -f "$p8" ] || die "no file $p8"
    if [ -z "$key_id" ] && [[ "$(basename "$p8")" =~ ^AuthKey_([A-Z0-9]{10})\.p8$ ]]; then
        key_id=${BASH_REMATCH[1]}
    fi
    [ -n "$key_id" ] || key_id=$(ask "Its key ID:")
    [ -n "$issuer" ] || issuer=$(ask "Its issuer ID (a UUID, on the Integrations page):")
    key_id_fits "$key_id"
    issuer_fits "$issuer"
    profile_fits "$profile"

    echo "This will, in $keychain:"
    if [ -n "$have" ]; then
        echo "  - keep the Developer ID Application identity there, $have"
    elif [ "$untrusted" = yes ]; then
        echo "  - keep the Developer ID Application identity there, not valid yet"
    else
        echo "  - import $p12, its key for /usr/bin/codesign alone (security asks the .p12's password)"
        echo "  - let codesign use the key without a dialog (security asks the keychain's password)"
    fi
    if [ -z "$have" ]; then
        echo "  - if the identity is not valid for want of Apple's Developer ID G2 intermediate,"
        echo "    fetch it from $g2_address, check its SHA-256, and import it"
    fi
    echo "  - store the notary profile $profile, with key $key_id"
    echo "  - lock the keychain after 10 minutes and on sleep"
    [ "$(ask "Do it? (y/n)")" = y ] || die "nothing was done"

    if [ -z "$have" ] && [ "$untrusted" = no ]; then
        security import "$p12" -k "$keychain" -T /usr/bin/codesign
        security set-key-partition-list -S apple-tool:,apple:,codesign: -s "$keychain"
    fi
    if [ -z "$have" ]; then
        security find-identity -v -p codesigning "$keychain" > "$work/valid" 2>/dev/null || true
        security find-identity -p codesigning "$keychain" > "$work/all" 2>/dev/null || true
        if [ "$(needs_intermediate "$work/valid" "$work/all")" = yes ]; then
            echo "The identity is not valid yet: importing Apple's Developer ID G2 intermediate"
            import_intermediate "$keychain" "$work"
        fi
    fi
    "$developer/usr/bin/notarytool" store-credentials "$profile" --key "$p8" --key-id "$key_id" \
        --issuer "$issuer"
    security set-keychain-settings -l -u -t 600 "$keychain"
    local sha1
    sha1=$(security find-identity -v -p codesigning "$keychain" | pick) \
        || die "the keychain holds no one Developer ID Application identity; see above"

    echo "Done. Now, as an admin, from the root-owned clone dist-setup.sh ran from:"
    echo "  sudo CLONE/packaging/macos/dist-setup.sh settings $sha1 $profile"
    if [ -n "$p12" ] && [ -f "$p12" ] && [ "$(ask "Delete $p12? (y/n)")" = y ]; then
        rm -f "$p12"
    fi
    if [ "$(ask "Delete $p8? (y/n)")" = y ]; then
        rm -f "$p8"
    fi
    echo "Then log out (Apple menu > Log Out)."
    echo "Apps that ran while you were logged in may have left files in this home that a build"
    echo "refuses; once logged out, an admin moves them away:"
    echo "  sudo CLONE/packaging/macos/dist-setup.sh clean-home --dry-run   # then without --dry-run"
}

# The Command Line Tools, and every folder above them, root's alone; DEVELOPER_DIR names them.
developer_tools() {
    local found up
    [ -x "$developer/usr/bin/notarytool" ] || die "no $developer/usr/bin/notarytool: xcode-select --install"
    found=$(find "$developer" \( ! -user 0 -o -perm -020 -o -perm -002 \) ! -type l -print -quit)
    [ -z "$found" ] || die "$found is not root's alone"
    up=$(dirname "$developer")
    while :; do
        [ "$(stat -f '%u' "$up")" = 0 ] && [ $((8#$(stat -f '%Lp' "$up") & 8#022)) = 0 ] \
            || die "$up, above $developer, is not root's alone"
        [ "$up" != / ] || break
        up=$(dirname "$up")
    done
    export DEVELOPER_DIR=$developer
}

# At the console, as the dist user, never as root or over ssh.
at_console() {
    [ "$(uname -s)" = Darwin ] || die "this sets up a Mac's keychain"
    [ "$(id -u)" != 0 ] || die "run it as the dist user, not as root"
    [ -z "${SSH_CONNECTION:-}" ] \
        || die "run it at the Mac's console, logged in as this user: the keychain asks there"
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    developer_tools
}

# A new key and its certificate request.
csr() {
    at_console
    local dir=$HOME/$key_dir_name
    [ ! -e "$dir" ] && [ ! -L "$dir" ] \
        || die "$dir is there already: run finish, or remove it to start again"
    (umask 077 && mkdir "$dir")
    (umask 077 && openssl req -new -newkey rsa:2048 -nodes -subj "/CN=oso dist" \
        -keyout "$dir/key.pem" -out "$dir/request.csr" 2>/dev/null) \
        || { rm -rf "$dir"; die "openssl could not make the key and its request"; }
    # A new file, never through a link another user put in the shared folder.
    rm -f "$shared_csr"
    (set -C && cat "$dir/request.csr" > "$shared_csr") || die "could not make $shared_csr anew"
    chmod 644 "$shared_csr"
    echo "Made a key in $dir and its request, $shared_csr."
    echo "Now, as yourself: in the Apple Developer site, Certificates > + > Developer ID >"
    echo "Developer ID Application (G2 Sub-CA), upload $shared_csr, download the certificate"
    echo "and put it in $shared_cer (chmod 644). Then, as this user again:"
    echo "  /usr/local/libexec/oso-dist/dist-keychain-setup finish"
}

finish() {
    local cer=$shared_cer p8="" key_id="" issuer="" profile=oso-notary
    while [ $# -gt 0 ]; do
        case $1 in
            --cer) cer=${2:?}; shift ;;
            --p8) p8=${2:?}; shift ;;
            --key-id) key_id=${2:?}; shift ;;
            --issuer) issuer=${2:?}; shift ;;
            --profile) profile=${2:?}; shift ;;
            *) die "unknown argument $1: see the comment at the top of $0" ;;
        esac
        shift
    done
    at_console
    local keychain=$HOME/Library/Keychains/login.keychain-db dir=$HOME/$key_dir_name work
    [ -f "$keychain" ] || die "no login keychain at $keychain: log in at the console once"
    cert_fits "$dir/key.pem" "$cer"
    if [ -z "$p8" ]; then
        local found=(/Users/Shared/AuthKey_*.p8)
        if [ ${#found[@]} = 1 ] && [ -f "${found[0]}" ]; then
            p8=${found[0]}
        else
            p8=$(ask "The .p8 of the App Store Connect API key (Developer role):")
        fi
    fi
    [ -f "$p8" ] || die "no file $p8"
    if [ -z "$key_id" ] && [[ "$(basename "$p8")" =~ ^AuthKey_([A-Z0-9]{10})\.p8$ ]]; then
        key_id=${BASH_REMATCH[1]}
    fi
    [ -n "$key_id" ] || key_id=$(ask "Its key ID:")
    [ -n "$issuer" ] || issuer=$(ask "Its issuer ID (a UUID, on the Integrations page):")
    key_id_fits "$key_id"
    issuer_fits "$issuer"
    profile_fits "$profile"
    echo "This will, in $keychain:"
    echo "  - if you say so, set its password apart from your login password: it is the one you"
    echo "    type at every build, and must not log anyone in as this user (ADR 0272)"
    echo "  - import the key csr made and its certificate, the key for /usr/bin/codesign alone"
    echo "  - let codesign use the key without a dialog (security asks the keychain's password)"
    echo "  - fetch Apple's Developer ID G2 intermediate if the identity needs it"
    echo "  - store the notary profile $profile, with key $key_id"
    echo "  - lock the keychain after 10 minutes and on sleep, and remove $dir"
    [ "$(ask "Do it? (y/n)")" = y ] || die "nothing was done"
    if [ "$(ask "Set the keychain's password apart now? (y/n; n if you did already)")" = y ]; then
        echo "security asks for the current password (your login password), then the new one."
        echo "At your next login at the console, macOS offers to update it: decline."
        security set-keychain-password "$keychain"
    fi

    work=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$work'" EXIT
    # The .p12 joins the key and the certificate for `security import`. Its password guards
    # nothing (the file lives a moment in a 700 folder), so it may show in a process list.
    local pass
    pass=$(openssl rand -hex 24)
    openssl x509 -inform DER -in "$cer" -out "$work/cert.pem"
    (umask 077 && P12PASS=$pass openssl pkcs12 -export -inkey "$dir/key.pem" -in "$work/cert.pem" \
        -out "$dir/identity.p12" -passout env:P12PASS) || die "openssl could not join the key and its certificate"
    security import "$dir/identity.p12" -k "$keychain" -P "$pass" -T /usr/bin/codesign
    # The key is in the keychain now: no copy stays on disk while other tools run.
    rm -rf "$dir"
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s "$keychain"
    security find-identity -v -p codesigning "$keychain" > "$work/valid" 2>/dev/null || true
    security find-identity -p codesigning "$keychain" > "$work/all" 2>/dev/null || true
    if [ "$(needs_intermediate "$work/valid" "$work/all")" = yes ]; then
        echo "The identity is not valid yet: importing Apple's Developer ID G2 intermediate"
        import_intermediate "$keychain" "$work"
    fi
    "$developer/usr/bin/notarytool" store-credentials "$profile" --key "$p8" --key-id "$key_id" \
        --issuer "$issuer"
    security set-keychain-settings -l -u -t 600 "$keychain"
    local sha1
    sha1=$(security find-identity -v -p codesigning "$keychain" | pick) \
        || die "the keychain holds no one Developer ID Application identity; see above"
    echo "Done. Log out (Apple menu > Log Out). Then, as yourself, from the root-owned clone"
    echo "dist-setup.sh ran from:"
    echo "  sudo CLONE/packaging/macos/dist-setup.sh settings $sha1 $profile"
    echo "and remove $shared_csr, $cer and $p8 (only their owner can)."
}

case "${1:-}" in
    check) shift; check "$@" ;;
    csr) [ $# = 1 ] || die "usage: csr"; csr ;;
    finish) shift; finish "$@" ;;
    *) setup "$@" ;;
esac
