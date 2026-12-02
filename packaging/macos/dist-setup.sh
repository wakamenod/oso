#!/bin/bash
# Sets up the Mac mini's dist user and what it runs (ADR 0210; docs/dev/dist-build.md steps 1,
# 2 and 4), as an admin, from a clone of the repository.
#
#   sudo packaging/macos/dist-setup.sh [--dry-run] [--user NAME] [--signer NAME]
#        [--signer-key FILE] [--login-key FILE]
#       Shows the clone it runs from, checks what the build needs, reads the two public keys
#       (from the files, or pasted, one line each), and lists what it will do: each item is
#       done already, made, or replaced as it differs. --dry-run stops there; otherwise it asks
#       once. It then creates the user (sysadminctl asks for the password itself), installs
#       dist-build.sh, dist-keychain-setup.sh and developer-id.sh from this clone as root's,
#       writes the allowed signers, the login key and sshd's settings, installs the Rust
#       toolchain rust-toolchain.toml names into /usr/local/oso-dist, read-only and root's, and
#       checks sshd and the toolchain. Run again, it does only what differs. It ends with what
#       it leaves to the person.
#   sudo packaging/macos/dist-setup.sh settings SHA1 PROFILE
#       Writes /usr/local/etc/oso-dist/settings, as dist-keychain-setup.sh says to at its end.
#   sudo packaging/macos/dist-setup.sh clean-home [--user NAME] [--dry-run]
#       After a login to the dist user's desktop (step 3, or Screen Sharing), whose apps leave
#       files the build refuses (dist-build.sh dot-names): lists the names starting with `.` in
#       its home that the build does not take, with their kind, size and time, and, asked once,
#       moves them, never deleting, into a new folder dist-home-<time> in the admin's home. It
#       refuses while the user is logged in to the desktop or a build runs. macOS's per-user
#       background processes (cfprefsd, distnoted and the like), which stay after a logout and
#       start for an ssh build too, it offers to end first with `launchctl bootout user/UID`.
#   packaging/macos/dist-setup.sh check WHAT ...
#       The decisions above, alone and with no root, for dist-setup-test.sh: `key LINE`,
#       `key-file FILE`, `zig VERSION WANTED`, `sshd FILE`, `file PATH WANTED`, `writable PATH`,
#       `settings SHA1 PROFILE`, `stray DIR` and `desktop USER WHO PS` (the files of `who`'s
#       output and of the user's process names: `yes` when the user is on the desktop).
#
# It installs nothing that the build needs but does not own (just, minisign, Zig): those are the
# admin's, through Homebrew, and a missing one stops it. It never takes a private key.
set -euo pipefail

libexec=/usr/local/libexec/oso-dist
etc=/usr/local/etc/oso-dist
toolchain=/usr/local/oso-dist
sshd_conf=/etc/ssh/sshd_config.d/oso-dist.conf
rustup_dist=https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
checkout=$(cd "$here/../.." && pwd)

die() {
    echo "error: $*" >&2
    exit 1
}

# --- The decisions, which the tests run ---------------------------------------------------

# One public key, as `type base64 [comment]`: never a private key, options or two lines.
key_line() {
    local line=$1 type body rest
    [[ "$line" != *"PRIVATE KEY"* ]] || die "that is a private key; give the .pub file"
    [[ "$line" != *$'\n'* ]] || die "give one line, one key"
    read -r type body rest <<< "$line"
    case ${type:-} in
        ssh-ed25519 | ecdsa-sha2-nistp256 | ecdsa-sha2-nistp384 | ecdsa-sha2-nistp521 \
            | sk-ssh-ed25519@openssh.com | sk-ecdsa-sha2-nistp256@openssh.com | ssh-rsa) ;;
        *) die "not a public key line: it must start with the key's type, as ssh-ed25519" ;;
    esac
    [[ "${body:-}" =~ ^AAAA[A-Za-z0-9+/]+={0,2}$ ]] || die "the key's body is not base64"
    [[ "${rest:-}" =~ ^[[:print:]]*$ ]] && [[ "${rest:-}" != *'"'* ]] \
        || die "the key's comment holds what is not printable, or a quote"
    ssh-keygen -l -f /dev/stdin <<< "$type $body" >/dev/null 2>&1 \
        || die "ssh-keygen does not read it as a key"
    echo "$type $body${rest:+ $rest}"
}

# Zig's version, as `zig version` prints it, is of the series `wanted` names (`0.17`).
zig_fits() {
    local version=$1 wanted=$2
    [[ "$wanted" =~ ^[0-9]+\.[0-9]+$ ]] || die "the wanted Zig series '$wanted' is not one"
    [[ "$version" =~ ^${wanted//./\\.}\.[0-9]+$ ]] \
        || die "Zig is $(printf '%q' "$version"), not $wanted.x (crates/oso-term/ghostty-vt.lock)"
}

# The lines `sshd -T` must print for the user, as the settings below make them.
sshd_wanted() {
    printf '%s\n' \
        "forcecommand $libexec/dist-build" \
        "authorizedkeysfile $etc/authorized_keys" \
        "passwordauthentication no" \
        "kbdinteractiveauthentication no" \
        "allowagentforwarding no" \
        "allowtcpforwarding no" \
        "allowstreamlocalforwarding no" \
        "x11forwarding no" \
        "permittunnel no" \
        "permituserrc no"
}

# `sshd -T`'s output in `file` holds every line sshd_wanted gives: its key, the first word, in
# any case (macOS's sshd prints `ForceCommand`, others `forcecommand`), and its value as it is.
sshd_fits() {
    local file=$1 line key value missing=()
    while IFS= read -r line; do
        key=${line%% *}
        value=${line#* }
        awk -v key="$key" -v value="$value" '
            tolower($1) == key { sub(/^[^ ]+ /, ""); if ($0 == value) found = 1 }
            END { exit !found }
        ' "$file" || missing+=("$line")
    done < <(sshd_wanted)
    [ ${#missing[@]} = 0 ] || die "sshd does not say: $(printf '"%s" ' "${missing[@]}")"
}

# `same`, `differs` or `missing`: the file at `path` against the file `wanted`.
file_state() {
    local path=$1 wanted=$2
    if [ ! -e "$path" ] && [ ! -L "$path" ]; then
        echo missing
    elif [ -f "$path" ] && [ ! -L "$path" ] && cmp -s "$path" "$wanted"; then
        echo same
    else
        echo differs
    fi
}

# No one but its owner can write `path`.
owner_only() {
    local path=$1
    [ -e "$path" ] || die "$path is not there"
    if find "$path" -maxdepth 0 \( -perm -020 -o -perm -002 \) | grep -q .; then
        die "$path can be written by others than its owner"
    fi
}

# The settings dist-build.sh reads: an upper-case SHA-1 and a profile name.
settings_fit() {
    [[ "$1" =~ ^[0-9A-F]{40}$ ]] || die "the identity is not an upper-case SHA-1 of 40 digits"
    [[ "$2" =~ ^[A-Za-z0-9._-]+$ ]] || die "the profile is not a profile name"
}

# The entries of `dir` starting with `.` that dist-build.sh's dot-names does not take, one a
# line, by name.
stray() {
    local dir=$1 entry allowed
    allowed=$(bash "$here/dist-build.sh" dot-names)
    for entry in "$dir"/.[!.]* "$dir"/..?*; do
        [ -e "$entry" ] || [ -L "$entry" ] || continue
        grep -qxF -- "${entry##*/}" <<< "$allowed" || printf '%s\n' "${entry##*/}"
    done
}

# `yes` when `user` is logged in to the desktop: `who` (the file `who`) lists it on the console,
# or the names of its processes (the file `ps`, one a line) hold loginwindow, Dock or Finder,
# which only a desktop session runs. macOS's background processes alone do not count.
desktop() {
    local user=$1 who=$2 ps=$3
    if awk -v user="$user" '$1 == user && $2 == "console" { found = 1 } END { exit !found }' "$who" \
        || grep -qxE 'loginwindow|Dock|Finder' "$ps"; then
        echo yes
    else
        echo no
    fi
}

check() {
    case "${1:-}:$#" in
        key:2) key_line "$2" ;;
        key-file:2) read_key "$2" "" ;;
        zig:3) zig_fits "$2" "$3" ;;
        sshd:2) sshd_fits "$2" ;;
        file:3) file_state "$2" "$3" ;;
        writable:2) owner_only "$2" ;;
        settings:3) settings_fit "$2" "$3" ;;
        stray:2) stray "$2" ;;
        desktop:4) desktop "$2" "$3" "$4" ;;
        *) die "usage: see the comment at the top of $0" ;;
    esac
}

# --- Setting up, as root ------------------------------------------------------------------

# Asks `question`, and gives whether the answer is y.
yes() {
    local answer
    read -r -p "$1 (y/n) " answer < /dev/tty
    [ "$answer" = y ]
}

# Writes `content` to `path`, root's with `mode`, by a new file renamed over the old.
write_root_file() {
    local path=$1 content=$2 mode=$3 fresh
    fresh=$path.new.$$
    printf '%s\n' "$content" > "$fresh"
    chown root:wheel "$fresh"
    chmod "$mode" "$fresh"
    mv -f "$fresh" "$path"
}

# A public key for `what`: the line in `file`, or one pasted.
read_key() {
    local file=$1 what=$2 line
    if [ -n "$file" ]; then
        [ -f "$file" ] || die "no file $file"
        ! grep -q "PRIVATE KEY" "$file" || die "$file is a private key; give the .pub file"
        [ "$(wc -l < "$file" | tr -d ' ')" -le 1 ] || die "$file holds more than one line"
        line=$(head -n 1 "$file")
    else
        read -r -p "Paste the public key of $what (one line, as in its .pub file): " line < /dev/tty
    fi
    key_line "$line"
}

# Where `tool` is, in /opt/homebrew/bin or /usr/local/bin, with links followed.
find_tool() {
    local dir
    for dir in /opt/homebrew/bin /usr/local/bin; do
        if [ -x "$dir/$1" ]; then
            readlink -f "$dir/$1"
            return
        fi
    done
}

# The channel and components rust-toolchain.toml names, as `channel comma,separated`.
toolchain_wanted() {
    local file=$checkout/rust-toolchain.toml channel components
    channel=$(sed -n 's/^channel = "\([0-9A-Za-z.-]*\)"$/\1/p' "$file")
    components=$(sed -n 's/^components = \[\(.*\)\]$/\1/p' "$file" | tr -d ' "')
    [ -n "$channel" ] || die "rust-toolchain.toml names no channel"
    [[ "$components" =~ ^[a-z,-]*$ ]] || die "rust-toolchain.toml's components do not read"
    echo "$channel $components"
}

setup() {
    local dry=0 user=dist signer=author signer_file="" login_file=""
    while [ $# -gt 0 ]; do
        case $1 in
            --dry-run) dry=1 ;;
            --user) user=${2:?}; shift ;;
            --signer) signer=${2:?}; shift ;;
            --signer-key) signer_file=${2:?}; shift ;;
            --login-key) login_file=${2:?}; shift ;;
            *) die "unknown argument $1: see the comment at the top of $0" ;;
        esac
        shift
    done
    [[ "$user" =~ ^[a-z_][a-z0-9_-]{0,30}$ ]] || die "the user name is not one"
    [[ "$signer" =~ ^[A-Za-z0-9._@-]+$ ]] || die "the signer's name is not one"
    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "this sets up an Apple silicon Mac"
    [ "$(id -u)" = 0 ] || die "run it with sudo"
    [ -n "${SUDO_USER:-}" ] && [ "$SUDO_USER" != root ] || die "run it with sudo from your own account"
    [ "$SUDO_USER" != "$user" ] || die "run it from an admin account, not as $user"
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    umask 022
    local work
    work=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$work'" EXIT

    # The keys, before the clone: the signer's checks the clone's tag.
    local signer_line login_line
    signer_line=$(read_key "$signer_file" "the key that signs your dist-N tags")
    login_line=$(read_key "$login_file" "the key you log in to $user with")
    printf '%s namespaces="git" %s\n' "$signer" "$signer_line" > "$work/allowed_signers"
    chmod 644 "$work/allowed_signers"

    # The clone what is installed comes from.
    local head dirty main tags tag signed="" warn=""
    g() { sudo -u "$SUDO_USER" git -C "$checkout" "$@"; }
    head=$(g rev-parse HEAD)
    dirty=$(g status --porcelain | wc -l | tr -d ' ')
    main=$(g rev-parse --verify -q origin/main || true)
    tags=$(g tag --points-at HEAD --list 'dist-*')
    for tag in $tags; do
        if g -c gpg.format=ssh -c gpg.ssh.allowedSignersFile="$work/allowed_signers" \
            verify-tag "$tag" >/dev/null 2>&1; then
            signed=$tag
            break
        fi
    done
    echo "Clone: $checkout, at $head"
    if [ "$dirty" != 0 ]; then
        echo "  it has $dirty changed or new files"
        warn=1
    fi
    if [ -n "$signed" ]; then
        echo "  HEAD is $signed, signed by the key above"
    elif [ -n "$main" ] && [ "$head" = "$main" ]; then
        echo "  HEAD is origin/main, as last fetched"
    else
        echo "  HEAD is neither origin/main nor a dist-N tag the key above signed"
        warn=1
    fi
    if [ -n "$warn" ]; then
        echo "warning: what is installed as root's comes from this clone as it is"
        [ "$dry" = 1 ] || yes "Go on with it?" || die "nothing was done"
    fi

    # What the build needs.
    local missing=() tool path zig wanted_zig
    for tool in just minisign zig; do
        path=$(find_tool "$tool")
        if [ -z "$path" ]; then
            missing+=("$tool in /opt/homebrew/bin or /usr/local/bin")
        elif ! (owner_only "$path") 2>/dev/null || [ "$(stat -f '%Su' "$path")" = "$user" ]; then
            missing+=("$tool at $path, which another than its owner, or $user, can change")
        fi
        [ "$tool" != zig ] || zig=$path
    done
    wanted_zig=$(awk '$1 == "zig" { print $2 }' "$checkout/crates/oso-term/ghostty-vt.lock")
    if [ -n "${zig:-}" ] && ! (zig_fits "$("$zig" version 2>/dev/null)" "$wanted_zig") 2>/dev/null; then
        missing+=("Zig $wanted_zig.x (zig version says $("$zig" version 2>/dev/null || echo nothing))")
    fi
    systemsetup -getremotelogin 2>/dev/null | grep -q 'On$' \
        || missing+=("Remote Login on (System Settings > General > Sharing)")
    grep -Eq '^[[:space:]]*Include[[:space:]]+/etc/ssh/sshd_config\.d/\*' /etc/ssh/sshd_config \
        || missing+=("an Include of /etc/ssh/sshd_config.d/* in /etc/ssh/sshd_config")
    if [ ${#missing[@]} -gt 0 ]; then
        echo "The build needs, first:"
        printf '  - %s\n' "${missing[@]}"
        exit 1
    fi

    # The plan.
    local channel components
    read -r channel components < <(toolchain_wanted)
    local authorized sshd_text
    authorized="restrict,pty $login_line"
    sshd_text="Match User $user
    AuthorizedKeysFile $etc/authorized_keys
    ForceCommand $libexec/dist-build
    PasswordAuthentication no
    KbdInteractiveAuthentication no
    AllowAgentForwarding no
    AllowTcpForwarding no
    AllowStreamLocalForwarding no
    X11Forwarding no
    PermitTunnel no
    PermitUserRC no"
    printf '%s\n' "$authorized" > "$work/authorized_keys"
    printf '%s\n' "$sshd_text" > "$work/sshd"
    local user_state="make" home=""
    if id "$user" >/dev/null 2>&1; then
        user_state="there"
        home=$(dscl . -read "/Users/$user" NFSHomeDirectory | awk '{ print $2 }')
        ! dseditgroup -o checkmember -m "$user" admin >/dev/null 2>&1 \
            || die "$user is an admin; the dist user must be a standard user"
    fi
    local plan=() s
    plan+=("user $user: $user_state; its home 700 and its shell /bin/sh")
    plan+=("folders $libexec and $etc, root's")
    for s in dist-build dist-keychain-setup developer-id; do
        plan+=("$libexec/$s: $(file_state "$libexec/$s" "$here/$s.sh")")
    done
    plan+=("$etc/allowed_signers: $(file_state "$etc/allowed_signers" "$work/allowed_signers")")
    plan+=("$etc/authorized_keys: $(file_state "$etc/authorized_keys" "$work/authorized_keys")")
    plan+=("$sshd_conf: $(file_state "$sshd_conf" "$work/sshd")")
    if [ -x "$toolchain/cargo/bin/rustup" ]; then
        plan+=("rustup in $toolchain: there")
    else
        plan+=("rustup in $toolchain: install, rustup-init checked against its SHA-256")
    fi
    plan+=("toolchain $channel with ${components:-no components}: installed unless there")
    plan+=("$toolchain: root's and writable by root alone")
    plan+=("check: sshd -T for $user, and rustc as $user")
    echo "This will set up:"
    printf '  - %s\n' "${plan[@]}"
    if [ "$dry" = 1 ]; then
        echo "(--dry-run: nothing was done)"
        return
    fi
    yes "Do it?" || die "nothing was done"

    # The user.
    if [ "$user_state" = make ]; then
        echo "sysadminctl asks for $user's password:"
        sysadminctl -addUser "$user" -fullName "oso dist" -password -
        home=$(dscl . -read "/Users/$user" NFSHomeDirectory | awk '{ print $2 }')
    fi
    [ -d "$home" ] || die "$user has no home at $home"
    chmod 700 "$home"
    [ "$(dscl . -read "/Users/$user" UserShell | awk '{ print $2 }')" = /bin/sh ] \
        || dscl . -create "/Users/$user" UserShell /bin/sh

    # The command and its files.
    install -d -o root -g wheel -m 755 "$libexec" "$etc"
    for s in dist-build dist-keychain-setup developer-id; do
        [ "$(file_state "$libexec/$s" "$here/$s.sh")" = same ] \
            || install -o root -g wheel -m 755 "$here/$s.sh" "$libexec/$s"
    done
    write_root_file "$etc/allowed_signers" "$(cat "$work/allowed_signers")" 644
    write_root_file "$etc/authorized_keys" "$authorized" 644
    write_root_file "$sshd_conf" "$sshd_text" 644
    sshd -t || die "sshd does not take its settings; see above"

    # The toolchain.
    if [ ! -x "$toolchain/cargo/bin/rustup" ]; then
        local sum
        curl -q --proto '=https' --tlsv1.2 -sSf -o "$work/rustup-init" "$rustup_dist/rustup-init"
        sum=$(curl -q --proto '=https' --tlsv1.2 -sSf "$rustup_dist/rustup-init.sha256" | awk '{ print $1 }')
        [ "$(shasum -a 256 "$work/rustup-init" | awk '{ print $1 }')" = "$sum" ] \
            || die "rustup-init is not the one its SHA-256 names"
        chmod 755 "$work/rustup-init"
        env RUSTUP_HOME="$toolchain/rustup" CARGO_HOME="$toolchain/cargo" \
            "$work/rustup-init" -y --no-modify-path --default-toolchain none --profile minimal
    fi
    local rustup=(env RUSTUP_HOME="$toolchain/rustup" CARGO_HOME="$toolchain/cargo" "$toolchain/cargo/bin/rustup")
    local want=() installed c
    [ -z "$components" ] || IFS=, read -r -a want <<< "$components"
    installed=""
    # Asked of a channel it lacks, rustup may install it: look for it first.
    if [ -d "$toolchain/rustup/toolchains/$channel-aarch64-apple-darwin" ]; then
        installed=$("${rustup[@]}" +"$channel" component list --installed 2>/dev/null || true)
    fi
    local wanting=0
    [ -n "$installed" ] || wanting=1
    for c in "${want[@]}"; do
        grep -q "^$c" <<< "$installed" || wanting=1
    done
    if [ "$wanting" = 1 ]; then
        "${rustup[@]}" toolchain install "$channel" --profile minimal ${components:+--component "$components"}
    fi
    chown -R root:wheel "$toolchain"
    chmod -R go-w "$toolchain"

    # Checks.
    sshd -T -C "user=$user,host=localhost,addr=127.0.0.1" > "$work/sshd-T"
    sshd_fits "$work/sshd-T"
    sudo -u "$user" /bin/sh -c "cd / && RUSTUP_HOME=$toolchain/rustup $toolchain/cargo/bin/rustc +$channel --version" \
        || die "$user cannot run the toolchain"
    echo "Set up. What this script leaves to you:"
    printf '  - %s\n' \
        "System Settings > General > Sharing > Remote Login: add $user to \"Allow access for\"." \
        "Pause both runners and log ci out (docs/dev/ci-runner.md, \"Pausing them\")." \
        "Log in as $user at the console, and run $libexec/dist-keychain-setup there." \
        "Then, as an admin: sudo $0 settings SHA1 PROFILE, as that script says at its end." \
        "Log $user out, log ci back in at the console, and start both runners again." \
        "When rust-toolchain.toml or dist-build.sh changes, run this again from the new commit."
}

# Moves what the build does not take out of the dist user's home, into the admin's.
clean_home() {
    local dry=0 user=dist
    while [ $# -gt 0 ]; do
        case $1 in
            --dry-run) dry=1 ;;
            --user) user=${2:?}; shift ;;
            *) die "unknown argument $1: see the comment at the top of $0" ;;
        esac
        shift
    done
    [[ "$user" =~ ^[a-z_][a-z0-9_-]{0,30}$ ]] || die "the user name is not one"
    [ "$(id -u)" = 0 ] || die "run it with sudo"
    [ -n "${SUDO_USER:-}" ] && [ "$SUDO_USER" != root ] && [ "$SUDO_USER" != "$user" ] \
        || die "run it with sudo from your own admin account"
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    id "$user" >/dev/null 2>&1 || die "there is no user $user"
    local home admin_home uid seen
    home=$(dscl . -read "/Users/$user" NFSHomeDirectory | awk '{ print $2 }')
    admin_home=$(dscl . -read "/Users/$SUDO_USER" NFSHomeDirectory | awk '{ print $2 }')
    uid=$(id -u "$user")
    [ -d "$home" ] && [ -d "$admin_home" ] || die "a home is missing"
    [ ! -e "$home/oso-dist/lock" ] || die "a build holds $home/oso-dist/lock; wait for it to end"
    seen=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$seen'" EXIT
    who > "$seen/who"
    ps -U "$user" -o comm= | sed 's|.*/||' | sort -u > "$seen/ps"
    [ "$(desktop "$user" "$seen/who" "$seen/ps")" = no ] \
        || die "$user is logged in to the desktop: log it out (Apple menu > Log Out) first"
    # macOS's per-user background processes stay after a logout, and start for an ssh build too;
    # with no build running, they may be ended, so that nothing of the user's holds its files.
    if [ -s "$seen/ps" ]; then
        echo "$user has background processes left, with no desktop and no build:"
        printf '  %s\n' "$(tr '\n' ' ' < "$seen/ps")"
        if [ "$dry" = 1 ]; then
            echo "  (--dry-run: they would be ended first, with launchctl bootout user/$uid)"
        else
            yes "End them, with launchctl bootout user/$uid?" || die "nothing was moved"
            launchctl bootout "user/$uid" || true
            local waited=0
            while pgrep -u "$user" >/dev/null && [ "$waited" -lt 10 ]; do
                sleep 1
                waited=$((waited + 1))
            done
            ! pgrep -u "$user" >/dev/null \
                || echo "note: some of $user's processes are still there; going on, as none is on the desktop"
            [ ! -e "$home/oso-dist/lock" ] || die "a build started meanwhile; nothing was moved"
        fi
    fi
    local names=() name path kind
    while IFS= read -r name; do
        names+=("$name")
    done < <(stray "$home")
    if [ ${#names[@]} = 0 ]; then
        echo "$home holds nothing the build refuses"
        return
    fi
    echo "In $home, the build refuses:"
    for name in "${names[@]}"; do
        path=$home/$name
        if [ -L "$path" ]; then kind="link"; elif [ -d "$path" ]; then kind="folder"; else kind="file"; fi
        printf '  %-40s %-6s %8s KiB  %s\n' "$(printf '%q' "$name")" "$kind" \
            "$(du -sk "$path" 2>/dev/null | awk '{ print $1 }')" \
            "$(stat -f '%Sm' -t '%Y-%m-%d %H:%M' "$path")"
    done
    if [ "$dry" = 1 ]; then
        echo "(--dry-run: nothing was moved)"
        return
    fi
    local into
    into=$admin_home/dist-home-$(date +%Y%m%d-%H%M%S)
    yes "Move them into $into?" || die "nothing was moved"
    mkdir -m 700 "$into"
    for name in "${names[@]}"; do
        mv -- "$home/$name" "$into/$name"
    done
    chown -R "$SUDO_USER" "$into"
    echo "moved ${#names[@]} into $into; look at them there, and remove it when done"
}

# Writes the settings dist-build.sh reads.
settings() {
    [ "$(id -u)" = 0 ] || die "run it with sudo"
    settings_fit "$1" "$2"
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    [ -d "$etc" ] || die "no $etc: run this script without arguments first"
    write_root_file "$etc/settings" "identity $1
profile $2" 644
    echo "wrote $etc/settings"
}

case "${1:-}" in
    check) shift; check "$@" ;;
    settings) [ $# = 3 ] || die "usage: settings SHA1 PROFILE"; settings "$2" "$3" ;;
    clean-home) shift; clean_home "$@" ;;
    *) setup "$@" ;;
esac
