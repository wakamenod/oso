#!/bin/bash
# Sets up the dist user and what it runs on the author's Mac (ADR 0210, ADR 0272;
# docs/dev/dist-build.md), as an admin, from a clone that root alone can write.
#
#   sudo CLONE/packaging/macos/dist-setup.sh [--dry-run] [--user NAME] [--signer NAME]
#        [--signer-key FILE] [--login-key FILE] [--port PORT] [--last N]
#       Refuses to run from a clone anyone but root can write, as everything it installs as
#       root's comes from it. Shows the clone's commit, checks what the build needs (the
#       Command Line Tools, every home 700), reads the two public keys (from the files, or
#       pasted, one line each) and shows their fingerprints, and lists what it will do: each
#       item is done already, made, or replaced as it differs. --dry-run stops there; otherwise
#       it asks once. It then creates the user (sysadminctl asks for the password itself),
#       installs dist-build.sh, dist-keychain-setup.sh and developer-id.sh from this clone as
#       root's, writes the allowed signers and the login key, installs the build's own sshd
#       (dist-sshd_config, a host key of its own and dist-sshd.plist, a LaunchDaemon that
#       listens on 127.0.0.1:PORT alone, 2222 unless given), keeps the system's sshd from
#       letting the user in, installs the tools dist-tools.lock pins and the Rust toolchain
#       rust-toolchain.toml names into /usr/local/oso-dist, read-only and root's, and writes the
#       user's last build from --last (dists.txt's last N; needed the first time). It checks
#       sshd, the daemon, the tools and the toolchain, and ends with the lines for the admin's
#       ~/.ssh/config, ~/.ssh/known_hosts.oso-dist and dist.env, and what it leaves to them.
#       Run again, it does only what differs.
#   sudo CLONE/packaging/macos/dist-setup.sh settings SHA1 PROFILE
#       Writes /usr/local/etc/oso-dist/settings, as dist-keychain-setup.sh says to at its end.
#   sudo CLONE/packaging/macos/dist-setup.sh clean-home [--user NAME] [--dry-run]
#       After a login to the dist user's desktop (the keychain step), whose apps leave files the
#       build refuses (dist-build.sh dot-names): lists the names starting with `.` in its home
#       that the build does not take, with their kind, size and time, and, asked once, moves
#       them, never deleting, through a folder of root's into a new folder dist-home-<time> in
#       the admin's home. It
#       refuses while the user is logged in to the desktop or a build runs. macOS's per-user
#       background processes (cfprefsd, distnoted and the like), which stay after a logout and
#       start for an ssh build too, it offers to end first with `launchctl bootout user/UID`.
#   packaging/macos/dist-setup.sh check WHAT ...
#       The decisions above, alone and with no root, for dist-setup-test.sh: `key LINE`,
#       `key-file FILE`, `zig VERSION WANTED`, `sshd FILE [USER]`, `file PATH WANTED`,
#       `writable PATH`, `settings SHA1 PROFILE`, `stray DIR`, `desktop USER WHO PS` (the
#       files of `who`'s output and of the user's process names: `yes` when the user is on the
#       desktop), `tools LOCK SERIES` (the lock's lines, checked), `root-tree DIR` (root alone
#       can write DIR, all in it and every folder above it), `homes DIR` (the homes in DIR, but
#       Shared, that are not 700), `port PORT`, `last N`, `git-config FILE` (a clone's
#       .git/config holds no key that runs a command) and `movable PATH UID` (all of PATH is
#       UID's, with no hard link: what clean-home may hand over).
#
# It installs nothing from Homebrew, never takes a private key, and runs every tool from
# /usr/bin, /bin, /usr/sbin and /sbin, not from the PATH `sudo` keeps, and Apple's developer
# tools (git) from the Command Line Tools, root's, never through xcode-select, which may name
# an Xcode in /Applications that an admin can replace without sudo.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
developer=/Library/Developer/CommandLineTools
export DEVELOPER_DIR=$developer
# As root: temporary folders in /private/tmp, never in one of the caller's that sudo kept, and
# root's own home, as macOS's sudo keeps the caller's HOME, whose files (.gitconfig, .curlrc and
# the like) the caller's user can write.
if [ "$(id -u)" = 0 ]; then
    export TMPDIR=/private/tmp HOME=/var/root
fi

libexec=/usr/local/libexec/oso-dist
etc=/usr/local/etc/oso-dist
toolchain=/usr/local/oso-dist
tools=$toolchain/tools
# The system sshd's (Remote Login's) settings: they deny the user, so that if Remote Login is
# ever on, it cannot let the user in with keys of its own home and no forced command.
system_sshd_conf=/etc/ssh/sshd_config.d/oso-dist.conf
label=io.github.wakamenod.oso.dist-sshd
plist=/Library/LaunchDaemons/$label.plist
rustup_dist=https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin
here=$(cd -P "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
checkout=$(cd -P "$here/../.." && pwd -P)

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

# The lines `sshd -T` must print for the user, as dist-sshd_config makes them.
sshd_wanted() {
    local user=$1
    printf '%s\n' \
        "allowusers $user@127.0.0.1" \
        "authenticationmethods publickey" \
        "forcecommand $libexec/dist-build" \
        "authorizedkeysfile $etc/authorized_keys" \
        "passwordauthentication no" \
        "kbdinteractiveauthentication no" \
        "disableforwarding yes" \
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
    local file=$1 user=${2:-dist} line key value missing=()
    while IFS= read -r line; do
        key=${line%% *}
        value=${line#* }
        awk -v key="$key" -v value="$value" '
            tolower($1) == key { sub(/^[^ ]+ /, ""); if ($0 == value) found = 1 }
            END { exit !found }
        ' "$file" || missing+=("$line")
    done < <(sshd_wanted "$user")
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

# Root alone can write `dir`, everything in it (links aside) and every folder above it; a
# folder above may be writable by all only with the sticky bit, as /tmp is, where no one else
# can rename what root put there.
root_tree() {
    local dir=$1 found
    [ -d "$dir" ] && [ ! -L "$dir" ] || die "$dir is not a folder"
    dir=$(cd -P "$dir" && pwd -P)
    found=$(find "$dir" \( ! -user 0 -o -perm -020 -o -perm -002 \) ! -type l -print -quit)
    [ -z "$found" ] || die "$found is not root's alone: run this from a clone root owns (docs/dev/dist-build.md)"
    root_above "$dir"
}

# Every folder above `dir`, up to /, is root's, and writable by others only with the sticky bit.
root_above() {
    local dir=$1 up
    up=$(dirname "$dir")
    while :; do
        find "$up" -maxdepth 0 -user 0 | grep -q . || die "$up, above $dir, is not root's"
        if find "$up" -maxdepth 0 \( -perm -020 -o -perm -002 \) | grep -q .; then
            find "$up" -maxdepth 0 -perm -1000 | grep -q . \
                || die "$up, above $dir, can be written by others than root"
        fi
        [ "$up" != / ] || break
        up=$(dirname "$up")
    done
}

# The folders in `dir` (the homes in /Users), but Shared, that are not mode 700, one a line.
homes() {
    local dir=$1 home
    for home in "$dir"/*; do
        [ -d "$home" ] && [ ! -L "$home" ] || continue
        [ "${home##*/}" != Shared ] || continue
        if find "$home" -maxdepth 0 \( -perm -001 -o -perm -002 -o -perm -004 -o -perm -010 \
            -o -perm -020 -o -perm -040 \) | grep -q .; then
            printf '%s\n' "$home"
        fi
    done
}

# The lines of dist-tools.lock, checked: just, minisign and zig, each once, Zig of the series
# `series`. Prints them as `name version url sha256 entry`.
tools_lines() {
    local file=$1 series=$2 name version url sha entry rest seen=" " lines=""
    [ -f "$file" ] || die "no tools lock at $file"
    while read -r name version url sha entry rest; do
        case ${name:-} in "" | "#"*) continue ;; esac
        [ -z "${rest:-}" ] || die "$file: the line of $name has more than five fields"
        case $name in just | minisign | zig) ;; *) die "$file: unknown tool '$name'" ;; esac
        case "$seen" in *" $name "*) die "$file: $name is there twice" ;; esac
        seen="$seen$name "
        [[ "${version:-}" =~ ^[0-9]{1,4}\.[0-9]{1,4}(\.[0-9]{1,5})?$ ]] \
            || die "$file: $name's version '${version:-}' is not one"
        [[ "${url:-}" =~ ^https://[A-Za-z0-9.-]+/[A-Za-z0-9./_+-]+\.(tar\.gz|tar\.xz|zip)$ ]] \
            || die "$file: $name's address is not an https address of a .tar.gz, .tar.xz or .zip"
        [[ "${sha:-}" =~ ^[0-9a-f]{64}$ ]] || die "$file: $name's SHA-256 is not 64 hex digits"
        [[ "${entry:-}" =~ ^[A-Za-z0-9_][A-Za-z0-9._-]*$ ]] || die "$file: $name's entry is not a name"
        [ "$name" != zig ] || zig_fits "$version" "$series"
        lines+=$(printf '%s %s %s %s %s' "$name" "$version" "$url" "$sha" "$entry")$'\n'
    done < "$file"
    for name in just minisign zig; do
        case "$seen" in *" $name "*) ;; *) die "$file: no line for $name" ;; esac
    done
    printf '%s' "$lines"
}

port_fits() {
    [[ "$1" =~ ^[1-9][0-9]{3,4}$ ]] && [ "$1" -ge 1024 ] && [ "$1" -le 65535 ] \
        || die "the port '$1' is not one from 1024 to 65535"
}

last_fits() {
    [[ "$1" =~ ^(0|[1-9][0-9]{0,8})$ ]] || die "the last N '$1' is not a number of 1 to 9 digits"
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
        case ${entry##*/} in
            *$'\n'*) die "a name in $dir holds a line break; look at it, and move it as an admin" ;;
        esac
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

# Before root writes or runs anything there: each folder it installs into, if it is there, is a
# folder of root's alone with all in it, and each folder above is root's; the folders it makes
# (/usr/local/libexec, /usr/local/etc) are made by root, under a /usr/local that is root's.
install_places() {
    local d
    for d in /usr/local /Library/LaunchDaemons /etc/ssh /etc/ssh/sshd_config.d; do
        [ -e "$d" ] || continue
        [ -d "$d" ] && [ ! -L "$d" ] || die "$d is not a folder"
        [ "$(stat -f '%u' "$d")" = 0 ] && [ $((8#$(stat -f '%Lp' "$d") & 8#022)) = 0 ] \
            || die "$d is not root's alone, so what is installed in it would not be"
        root_above "$d"
    done
    for d in /usr/local/libexec /usr/local/etc "$libexec" "$etc" "$toolchain"; do
        [ -e "$d" ] || [ -L "$d" ] || continue
        (root_tree "$d") || die "$d is there and not root's alone: look at it, and remove it as an admin"
    done
}

# What clean-home may move, and give the admin: only what the user owns, and no file with
# another name elsewhere (a hard link to a file of root's would hand that file over).
movable() {
    local path=$1 uid=$2 found
    found=$(find "$path" \( ! -user "$uid" -o \( ! -type d -links +1 \) \) -print -quit)
    [ -z "$found" ] || die "$found is not the user's own, or is a hard link: look at it, as an admin"
}

# Refuses a clone's .git/config that holds a key with which git, run as root on the clone,
# would run a command or read another file: hooks, fsmonitor, filters, includes, ssh, pagers.
git_config_fits() {
    local file=$1 bad
    [ -f "$file" ] && [ ! -L "$file" ] || die "no $file"
    bad=$(GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 "$developer/usr/bin/git" config \
        --file "$file" --name-only --list \
        | grep -iE '^(core\.(hookspath|fsmonitor|sshcommand|pager|editor|askpass|gitproxy)|include\.|includeif\.|filter\.|diff\..*\.(textconv|command)|merge\..*\.driver|credential\.|uploadpack\.|gpg\.|alias\.|protocol\.)' \
        || true)
    [ -z "$bad" ] || die "$file holds what git would run or read as root: $(tr '\n' ' ' <<< "$bad")"
}

check() {
    case "${1:-}:$#" in
        key:2) key_line "$2" ;;
        key-file:2) read_key "$2" "" ;;
        zig:3) zig_fits "$2" "$3" ;;
        sshd:2) sshd_fits "$2" ;;
        sshd:3) sshd_fits "$2" "$3" ;;
        file:3) file_state "$2" "$3" ;;
        writable:2) owner_only "$2" ;;
        settings:3) settings_fit "$2" "$3" ;;
        stray:2) stray "$2" ;;
        desktop:4) desktop "$2" "$3" "$4" ;;
        tools:3) tools_lines "$2" "$3" ;;
        root-tree:2) root_tree "$2" ;;
        homes:2) homes "$2" ;;
        port:2) port_fits "$2" ;;
        last:2) last_fits "$2" ;;
        git-config:2) git_config_fits "$2" ;;
        movable:3) movable "$2" "$3" ;;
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

# The channel and components rust-toolchain.toml names, as `channel comma,separated`.
toolchain_wanted() {
    local file=$checkout/rust-toolchain.toml channel components
    channel=$(sed -n 's/^channel = "\([0-9A-Za-z.-]*\)"$/\1/p' "$file")
    components=$(sed -n 's/^components = \[\(.*\)\]$/\1/p' "$file" | tr -d ' "')
    [ -n "$channel" ] || die "rust-toolchain.toml names no channel"
    [[ "$components" =~ ^[a-z,-]*$ ]] || die "rust-toolchain.toml's components do not read"
    echo "$channel $components"
}

# `there` when the tool `name` is installed from the archive of SHA-256 `sha`, else `install`.
tool_state() {
    local name=$1 sha=$2 path
    if [ "$name" = zig ]; then path=$tools/zig/zig; else path=$tools/bin/$name; fi
    if [ -x "$path" ] && [ "$(cat "$tools/$name.sha256" 2>/dev/null || true)" = "$sha" ]; then
        echo there
    else
        echo install
    fi
}

# Fetches the archive of tool `name`, checks its SHA-256, and installs its entry as root's.
install_tool() {
    local name=$1 url=$2 sha=$3 entry=$4 work=$5 archive x
    archive=$work/tool-$name.${url##*.}
    x=$work/tool-$name
    curl -q --proto '=https' --tlsv1.2 -fsSL --max-time 600 --max-filesize 209715200 \
        -o "$archive" "$url" || die "could not fetch $url"
    [ "$(shasum -a 256 "$archive" | cut -d ' ' -f 1)" = "$sha" ] \
        || die "$url is not the archive whose SHA-256 dist-tools.lock holds"
    mkdir "$x"
    # Not the archive's owners or modes: root's alone, before it is moved into place.
    case $url in
        *.zip) unzip -q "$archive" "$entry" -d "$x" ;;
        *) tar -x --no-same-owner --no-same-permissions -f "$archive" -C "$x" "$entry" ;;
    esac
    [ -e "$x/$entry" ] && [ ! -L "$x/$entry" ] || die "$url holds no $entry"
    chown -R root:wheel "$x/$entry"
    chmod -R go-w "$x/$entry"
    install -d -o root -g wheel -m 755 "$tools" "$tools/bin"
    if [ "$name" = zig ]; then
        [ -d "$x/$entry" ] && [ -x "$x/$entry/zig" ] || die "$entry in $url is not Zig's folder"
        rm -rf "$tools/zig"
        mv "$x/$entry" "$tools/zig"
    else
        [ -f "$x/$entry" ] || die "$entry in $url is not a file"
        install -o root -g wheel -m 755 "$x/$entry" "$tools/bin/$name"
    fi
    printf '%s\n' "$sha" > "$tools/$name.sha256"
}

setup() {
    local dry=0 user=dist signer=author signer_file="" login_file="" port=2222 last=""
    while [ $# -gt 0 ]; do
        case $1 in
            --dry-run) dry=1 ;;
            --user) user=${2:?}; shift ;;
            --signer) signer=${2:?}; shift ;;
            --signer-key) signer_file=${2:?}; shift ;;
            --login-key) login_file=${2:?}; shift ;;
            --port) port=${2:?}; shift ;;
            --last) last=${2:?}; shift ;;
            *) die "unknown argument $1: see the comment at the top of $0" ;;
        esac
        shift
    done
    [[ "$user" =~ ^[a-z_][a-z0-9_-]{0,30}$ ]] || die "the user name is not one"
    [[ "$signer" =~ ^[A-Za-z0-9._@-]+$ ]] || die "the signer's name is not one"
    port_fits "$port"
    [ -z "$last" ] || last_fits "$last"
    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "this sets up an Apple silicon Mac"
    [ "$(id -u)" = 0 ] || die "run it with sudo"
    [ -n "${SUDO_USER:-}" ] && [ "$SUDO_USER" != root ] || die "run it with sudo from your own account"
    [ "$SUDO_USER" != "$user" ] || die "run it from an admin account, not as $user"
    umask 022
    local work
    work=$(mktemp -d)
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$work'" EXIT

    # The clone: what is installed as root's comes from it, so no one but root may change it.
    # Its git runs as root, from the Command Line Tools, which must be root's alone first.
    root_tree "$checkout"
    local t
    for t in clang ld git notarytool stapler; do
        [ -x "$developer/usr/bin/$t" ] || die "no $developer/usr/bin/$t: run xcode-select --install"
    done
    root_tree "$developer"
    git_config_fits "$checkout/.git/config"
    install_places

    # The keys, before the clone's tag: the signer's checks it.
    local signer_line login_line
    signer_line=$(read_key "$signer_file" "the key that signs your dist-N tags")
    login_line=$(read_key "$login_file" "the key you log in to $user with")
    [ "$(cut -d ' ' -f 1,2 <<< "$login_line")" != "$(cut -d ' ' -f 1,2 <<< "$signer_line")" ] \
        || die "the login key is the signing key: make a login key of its own, with no passphrase" \
            "(docs/dev/dist-build.md, \"The login key\")"
    printf '%s namespaces="git" %s\n' "$signer" "$signer_line" > "$work/allowed_signers"
    chmod 644 "$work/allowed_signers"

    local head dirty main tags tag signed="" warn=""
    g() {
        GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 "$developer/usr/bin/git" \
            -c core.hooksPath=/dev/null -c core.fsmonitor=false -C "$checkout" "$@"
    }
    head=$(g rev-parse HEAD)
    dirty=$(g status --porcelain | wc -l | tr -d ' ')
    main=$(g rev-parse --verify -q origin/main || true)
    tags=$(g tag --points-at HEAD --list 'dist-*')
    for tag in $tags; do
        if g -c gpg.format=ssh -c gpg.ssh.program=ssh-keygen \
            -c gpg.ssh.allowedSignersFile="$work/allowed_signers" \
            verify-tag "$tag" >/dev/null 2>&1; then
            signed=$tag
            break
        fi
    done
    echo "Clone: $checkout, at $head (root's alone)"
    if [ "$dirty" != 0 ]; then
        echo "  it has $dirty changed or new files"
        warn=1
    fi
    if [ -n "$signed" ]; then
        echo "  HEAD is $signed, signed by the key below"
    elif [ -n "$main" ] && [ "$head" = "$main" ]; then
        echo "  HEAD is origin/main, as last fetched"
    else
        echo "  HEAD is neither origin/main nor a dist-N tag the key below signed"
        warn=1
    fi
    echo "Keys, read from files your own user can change: compare the signing key's fingerprint"
    echo "with GitHub > Settings > SSH and GPG keys > Signing keys before you go on."
    echo "  signs dist-N tags: $(ssh-keygen -l -f /dev/stdin <<< "$signer_line")"
    echo "  logs in as $user:  $(ssh-keygen -l -f /dev/stdin <<< "$login_line")"
    if [ -n "$warn" ]; then
        echo "warning: what is installed as root's comes from this clone as it is"
        [ "$dry" = 1 ] || yes "Go on with it?" || die "nothing was done"
    fi

    # What the build needs, and what it refuses.
    local missing=() home="" wanted_zig tool_lines h bad
    if id "$user" >/dev/null 2>&1; then
        home=$(dscl . -read "/Users/$user" NFSHomeDirectory | awk '{ print $2 }')
        ! dseditgroup -o checkmember -m "$user" admin >/dev/null 2>&1 \
            || die "$user is an admin; the dist user must be a standard user"
    fi
    bad=$(homes /Users)
    while IFS= read -r h; do
        [ -n "$h" ] && [ "$h" != "$home" ] || continue
        missing+=("$h at mode 700, so the build cannot read it: chmod 700 $h, as its owner")
    done <<< "$bad"
    wanted_zig=$(awk '$1 == "zig" { print $2 }' "$checkout/crates/oso-term/ghostty-vt.lock")
    tool_lines=$(tools_lines "$here/dist-tools.lock" "$wanted_zig")
    local have_last=""
    if [ -n "$home" ] && [ -f "$home/oso-dist/last-build" ] && [ ! -L "$home/oso-dist/last-build" ]; then
        have_last=$(head -n 1 "$home/oso-dist/last-build")
        last_fits "$have_last"
    fi
    [ -n "$last" ] || [ -n "$have_last" ] \
        || missing+=("--last N, the last N in dists.txt (0 if none), so no tag built elsewhere is built again")
    if [ ${#missing[@]} -gt 0 ]; then
        echo "The build needs, first:"
        printf '  - %s\n' "${missing[@]}"
        exit 1
    fi
    if systemsetup -getremotelogin 2>/dev/null | grep -q 'On$'; then
        echo "note: Remote Login is on. The build does not use it; $system_sshd_conf keeps $user out of it."
    fi

    # The plan.
    local channel components
    read -r channel components < <(toolchain_wanted)
    # Keys alone, a terminal, from this Mac alone; sshd_config forces the command.
    local authorized="restrict,pty,from=\"127.0.0.1\" $login_line"
    printf '%s\n' "$authorized" > "$work/authorized_keys"
    sed "s|@USER@|$user|g" "$here/dist-sshd_config" > "$work/sshd_config"
    sed "s|@PORT@|$port|g" "$here/dist-sshd.plist" > "$work/plist"
    plutil -lint -s "$work/plist" || die "dist-sshd.plist does not read as a property list"
    printf 'DenyUsers %s\n' "$user" > "$work/system_sshd"
    local user_state=make
    [ -z "$home" ] || user_state=there
    local plan=() s name version url sha entry
    plan+=("user $user: $user_state; its home 700, its shell /bin/sh, and out of Time Machine's backups")
    plan+=("folders $libexec and $etc, root's")
    for s in dist-build dist-keychain-setup developer-id; do
        plan+=("$libexec/$s: $(file_state "$libexec/$s" "$here/$s.sh")")
    done
    plan+=("$etc/allowed_signers: $(file_state "$etc/allowed_signers" "$work/allowed_signers")")
    plan+=("$etc/authorized_keys: $(file_state "$etc/authorized_keys" "$work/authorized_keys")")
    plan+=("$etc/sshd_config: $(file_state "$etc/sshd_config" "$work/sshd_config")")
    if [ -f "$etc/ssh_host_ed25519_key" ]; then
        plan+=("$etc/ssh_host_ed25519_key: there")
    else
        plan+=("$etc/ssh_host_ed25519_key: make, the build's own host key")
    fi
    plan+=("$plist, listening on 127.0.0.1:$port: $(file_state "$plist" "$work/plist")")
    plan+=("$system_sshd_conf, DenyUsers $user for Remote Login: $(file_state "$system_sshd_conf" "$work/system_sshd")")
    if dseditgroup -o read com.apple.access_ssh >/dev/null 2>&1; then
        plan+=("$user in com.apple.access_ssh, which Apple's sshd checks")
    fi
    while read -r name version url sha entry; do
        plan+=("$name $version in $tools: $(tool_state "$name" "$sha")")
    done <<< "$tool_lines"
    if [ -x "$toolchain/cargo/bin/rustup" ]; then
        plan+=("rustup in $toolchain: there")
    else
        plan+=("rustup in $toolchain: install, rustup-init checked against its SHA-256")
    fi
    plan+=("toolchain $channel with ${components:-no components}: installed unless there")
    plan+=("$toolchain: root's and writable by root alone")
    if [ -n "$last" ] && [ -n "$have_last" ] && [ "$have_last" -ge "$last" ]; then
        plan+=("$user's last build: $have_last, kept (above or at --last $last)")
    elif [ -n "$last" ]; then
        plan+=("$user's last build: ${have_last:-none}, set to $last")
    else
        plan+=("$user's last build: $have_last, kept")
    fi
    plan+=("check: sshd -T for $user, the daemon, the tools and rustc as $user")
    echo "This will set up:"
    printf '  - %s\n' "${plan[@]}"
    if [ "$dry" = 1 ]; then
        echo "(--dry-run: nothing was done)"
        return
    fi
    yes "Do it?" || die "nothing was done"

    # The user.
    if [ "$user_state" = make ]; then
        echo "sysadminctl asks for $user's login password (long and random; you type it only at"
        echo "the console, and it is not the keychain's password):"
        sysadminctl -addUser "$user" -fullName "oso dist" -password -
        home=$(dscl . -read "/Users/$user" NFSHomeDirectory | awk '{ print $2 }')
    fi
    [ -d "$home" ] || die "$user has no home at $home"
    chmod 700 "$home"
    # Before the key is made there, so that no backup holds it or the keychain. A fixed-path
    # exclusion (-p) needs Full Disk Access for the terminal; without it, the sticky one, kept
    # in the folder's own attributes, does as well for a home that is never moved.
    if ! tmutil isexcluded "$home" 2>/dev/null | grep -q '^\[Excluded\]'; then
        tmutil addexclusion -p "$home" 2>/dev/null || tmutil addexclusion "$home" \
            || echo "warning: $home is not kept out of Time Machine; before the keychain step, run: sudo tmutil addexclusion $home" >&2
    fi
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

    # The build's own sshd: its host key, its settings, and the system's kept from the user.
    if [ ! -f "$etc/ssh_host_ed25519_key" ]; then
        ssh-keygen -q -t ed25519 -N '' -C oso-dist -f "$etc/ssh_host_ed25519_key"
    fi
    chown root:wheel "$etc/ssh_host_ed25519_key" "$etc/ssh_host_ed25519_key.pub"
    chmod 600 "$etc/ssh_host_ed25519_key"
    chmod 644 "$etc/ssh_host_ed25519_key.pub"
    write_root_file "$etc/sshd_config" "$(cat "$work/sshd_config")" 644
    sshd -t -f "$etc/sshd_config" || die "sshd does not take $etc/sshd_config; see above"
    install -d -o root -g wheel -m 755 "$(dirname "$system_sshd_conf")"
    write_root_file "$system_sshd_conf" "$(cat "$work/system_sshd")" 644
    sshd -t -h "$etc/ssh_host_ed25519_key" || die "the system's sshd does not take $system_sshd_conf"
    if dseditgroup -o read com.apple.access_ssh >/dev/null 2>&1 \
        && ! dseditgroup -o checkmember -m "$user" com.apple.access_ssh >/dev/null 2>&1; then
        dseditgroup -o edit -a "$user" -t user com.apple.access_ssh
    fi

    # The tools.
    while read -r name version url sha entry; do
        [ "$(tool_state "$name" "$sha")" = there ] || install_tool "$name" "$url" "$sha" "$entry" "$work"
    done <<< "$tool_lines"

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
    for c in ${want[@]+"${want[@]}"}; do
        grep -q "^$c" <<< "$installed" || wanting=1
    done
    if [ "$wanting" = 1 ]; then
        "${rustup[@]}" toolchain install "$channel" --profile minimal ${components:+--component "$components"}
    fi
    chown -R root:wheel "$toolchain"
    chmod -R go-w "$toolchain"

    # The last build, written as the user, so no link in its home leads root elsewhere.
    if [ -n "$last" ] && { [ -z "$have_last" ] || [ "$have_last" -lt "$last" ]; }; then
        (cd / && sudo -u "$user" /bin/sh -c 'umask 077 && mkdir -p "$1/oso-dist" \
            && printf "%s\n" "$2" > "$1/oso-dist/last-build.new" \
            && mv "$1/oso-dist/last-build.new" "$1/oso-dist/last-build"' sh "$home" "$last")
    fi

    # The daemon last, once what it runs is in place; loaded again when its file changed.
    local fresh_plist
    fresh_plist=$(file_state "$plist" "$work/plist")
    if [ "$fresh_plist" != same ]; then
        install -o root -g wheel -m 644 "$work/plist" "$plist"
        launchctl bootout "system/$label" 2>/dev/null || true
    fi
    launchctl print "system/$label" >/dev/null 2>&1 || launchctl bootstrap system "$plist"

    # Checks.
    for t in "$libexec" "$etc" "$toolchain" /Library/LaunchDaemons /etc/ssh; do
        (root_tree "$t") || die "$t, all in it or a folder above it, is not root's alone"
    done
    sshd -T -f "$etc/sshd_config" -C "user=$user,host=localhost,addr=127.0.0.1" > "$work/sshd-T"
    sshd_fits "$work/sshd-T" "$user"
    sshd -T -h "$etc/ssh_host_ed25519_key" -C "user=$user,host=localhost,addr=127.0.0.1" \
        | grep -qix "denyusers $user" || die "the system's sshd does not deny $user"
    launchctl print "system/$label" >/dev/null 2>&1 || die "launchd did not load $label"
    (cd / && sudo -u "$user" "$tools/bin/just" --version >/dev/null) || die "$user cannot run just"
    (cd / && sudo -u "$user" "$tools/bin/minisign" -v >/dev/null) || die "$user cannot run minisign"
    zig_fits "$(cd / && sudo -u "$user" "$tools/zig/zig" version)" "$wanted_zig"
    (cd / && sudo -u "$user" /bin/sh -c "RUSTUP_HOME=$toolchain/rustup $toolchain/cargo/bin/rustc +$channel --version") \
        || die "$user cannot run the toolchain"

    # shellcheck disable=SC2088 # printed for the admin's ~/.ssh/config, where ssh expands it
    local host_key identity="~/.ssh/LOGIN_KEY   # the private half of the login key"
    host_key=$(cut -d ' ' -f 1,2 "$etc/ssh_host_ed25519_key.pub")
    [[ "$login_file" != *.pub ]] || identity=${login_file%.pub}
    echo "Set up. Now, as yourself (not root):"
    echo "  1. In ~/.ssh/config:"
    printf '       %s\n' "Host oso-dist" "    HostName 127.0.0.1" "    Port $port" "    User $user" \
        "    IdentityFile $identity" \
        "    IdentitiesOnly yes" "    HostKeyAlias oso-dist" \
        "    UserKnownHostsFile ~/.ssh/known_hosts.oso-dist" "    StrictHostKeyChecking yes"
    echo "  2. The one line of ~/.ssh/known_hosts.oso-dist:"
    echo "       oso-dist $host_key"
    echo "  3. In ~/.config/oso/dist.env: OSO_DIST_HOST=$user@oso-dist, and no OSO_DIST_ADMIN line."
    echo "  4. Check that it answers here, and nowhere else:"
    echo "       ssh oso-dist get dist-1 > /dev/null   # error: no build dist-1 on this Mac"
    echo "  5. The key and the profile, at the console as $user: docs/dev/dist-build.md."
    echo "When rust-toolchain.toml, dist-tools.lock or dist-build.sh changes, run this again from"
    echo "a new root-owned clone of the new commit."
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
    root_tree "$checkout"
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
    local into stage
    into=$admin_home/dist-home-$(date +%Y%m%d-%H%M%S)
    yes "Move them into $into?" || die "nothing was moved"
    # Through a folder of root's that no one else can rename; the last move, into the admin's
    # own home, is made as the admin, so that no link put there leads root elsewhere.
    for name in "${names[@]}"; do
        movable "$home/$name" "$uid"
    done
    stage=$(mktemp -d /private/tmp/oso-dist-home.XXXXXX)
    for name in "${names[@]}"; do
        mv -- "$home/$name" "$stage/$name"
    done
    # Only what the user owns changes hands, never through a link.
    find "$stage" -mindepth 1 -user "$uid" -exec chown -h "$SUDO_USER" {} +
    chown "$SUDO_USER" "$stage"
    (cd / && sudo -u "$SUDO_USER" /bin/mv -n -- "$stage" "$into") \
        || die "could not move $stage to $into: they are in $stage"
    [ ! -e "$stage" ] || die "$into was there already: they are in $stage"
    echo "moved ${#names[@]} into $into; look at them there, and remove it when done"
}

# Writes the settings dist-build.sh reads.
settings() {
    [ "$(id -u)" = 0 ] || die "run it with sudo"
    root_tree "$checkout"
    settings_fit "$1" "$2"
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
