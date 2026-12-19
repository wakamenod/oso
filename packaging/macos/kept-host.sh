#!/usr/bin/env bash
# What `just install` does with the session host it replaces (ADR 0320, as amended). A native
# session's host runs on from the file it started from, and oso proves it only while that file
# is on disk (ADR 0312): writing the new host over it would leave the session unattachable. So
# the old file is first moved into oso's state directory, where the updater keeps the bundles it
# replaces, and removed from there once no process runs from it. It becomes
# browser/kept/oso-<16 hex digits>/oso.app/Contents/MacOS/oso-session-host, by a rename, so a
# running process keeps its file.
#
#   kept-host.sh check APP
#       Fails if APP's session host is in use and could not be kept. Changes nothing.
#   kept-host.sh keep APP
#       Moves APP's session host aside, and prints how many processes run from it, or nothing
#       when none does. It is moved either way, as a session may start from it meanwhile; `sweep`
#       removes one not in use. If it cannot be moved, it stays where it was: fails if it is in
#       use, else leaves it to be written over.
#   kept-host.sh sweep
#       Removes each host kept here that no process runs from any more. Only what `keep` made:
#       a whole bundle there is the updater's to remove.
#
# In use is what lsof says of the file itself, not of its path: a host kept by an earlier
# install still shows the app's path as its command. An error counts as in use. lsof sees this
# user's processes, whose hosts these are.
#
# The state directory is oso's (ADR 0146): $OSO_STATE_DIR when it is an absolute path, else
# ~/Library/Application Support/oso.
set -euo pipefail

session_host=Contents/MacOS/oso-session-host

die() {
    echo "error: $*" >&2
    exit 1
}

browser_dir() {
    case "${OSO_STATE_DIR:-}" in
        /*) echo "$OSO_STATE_DIR/browser" ;;
        *) echo "$HOME/Library/Application Support/oso/browser" ;;
    esac
}

# The processes that run from `file`, one a line, or `unknown` if lsof could not tell. lsof's
# status is 1 both when none does and when it failed, which it then says.
users_of() {
    local file=$1 said status=0
    said=$(lsof -w -t -- "$file" 2>&1) || status=$?
    if [ "$status" = 1 ] && [ -z "$said" ]; then
        return
    elif [ "$status" = 0 ] && ! grep -qv '^[0-9][0-9]*$' <<< "$said"; then
        echo "$said"
    else
        echo unknown
    fi
}

# Stops the install, which changed nothing yet, as the host in use at `file` cannot be kept.
cannot_keep() {
    local file=$1 users=$2 why=$3
    die "a running session uses $file, and it cannot be kept: $why.
  Installing over it would leave that session running where the new oso cannot attach it, so
  nothing was installed. Processes: $(tr '\n' ' ' <<< "$users")
  End the native sessions in oso (a quit ends them all), then install again."
}

# The nearest directory that is there, on the way to `path`.
nearest() {
    local path=$1
    until [ -d "$path" ]; do path=$(dirname "$path"); done
    echo "$path"
}

# Why `file` cannot be kept, or nothing.
obstacle() {
    local file=$1 browser dir
    browser=$(browser_dir)
    for dir in "$browser" "$browser/kept"; do
        if [ -L "$dir" ] || { [ -e "$dir" ] && [ ! -d "$dir" ]; }; then
            echo "$dir is not a directory"
            return
        fi
    done
    # Across volumes a move is a copy, and the process would lose its file all the same.
    if [ "$(stat -f %d "$(nearest "$browser/kept")")" != "$(stat -f %d "$file")" ]; then
        echo "oso's state directory is on another volume than the app"
    fi
}

# Puts the host of `staged` back at `file`, if it had left there, and removes the directories
# made for it, only while they are empty: a file in use is never removed.
put_back() {
    local staged=$1 file=$2
    [ -e "$file" ] || mv -n "$staged/oso.app/$session_host" "$file" || true
    rmdir "$staged/oso.app/Contents/MacOS" "$staged/oso.app/Contents" "$staged/oso.app" \
        "$staged" 2>/dev/null || true
}

check() {
    local file=$1/$session_host users why
    [ -f "$file" ] || return 0
    users=$(users_of "$file")
    [ -n "$users" ] || return 0
    why=$(obstacle "$file")
    [ -z "$why" ] || cannot_keep "$file" "$users" "$why"
}

keep() {
    local file=$1/$session_host browser name staged why="" users
    [ -f "$file" ] || return 0
    check "$1"
    # Not in use, as `check` passed: it is written over.
    [ -z "$(obstacle "$file")" ] || return 0
    browser=$(browser_dir)
    name=oso-$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')
    # Put together beside kept/, then renamed in whole: oso removes a half-made entry of kept/
    # when it starts or checks for an update.
    staged=$browser/.$name
    if ! (umask 077 && mkdir -p "$browser/kept" "$staged/oso.app/Contents/MacOS") 2>/dev/null \
        || ! chmod 700 "$browser/kept" "$staged"; then
        why="$browser/kept could not be made"
    elif ! mv -n "$file" "$staged/oso.app/$session_host" || [ -e "$file" ]; then
        why="it could not be moved into $browser"
    elif ! mv -n "$staged" "$browser/kept/$name"; then
        why="it could not be moved into $browser/kept"
    fi
    if [ -n "$why" ]; then
        put_back "$staged" "$file"
        users=$(users_of "$file")
        [ -z "$users" ] || cannot_keep "$file" "$users" "$why"
        return 0
    fi
    users=$(users_of "$browser/kept/$name/oso.app/$session_host")
    case "$users" in
        "" | unknown) echo "$users" ;;
        *) wc -l <<< "$users" | tr -d ' ' ;;
    esac
}

sweep() {
    local browser entry file
    browser=$(browser_dir)
    [ ! -L "$browser" ] && [ ! -L "$browser/kept" ] || return 0
    # The second pattern is an install cut short between its two renames.
    for entry in "$browser"/kept/oso-* "$browser"/.oso-*; do
        [[ "${entry##*/}" =~ ^\.?oso-[0-9a-f]{16}$ ]] || continue
        [ -d "$entry" ] && [ ! -L "$entry" ] || continue
        # A whole bundle: the updater's.
        [ ! -e "$entry/oso.app/Contents/Info.plist" ] || continue
        file=$entry/oso.app/$session_host
        [ -f "$file" ] && [ ! -L "$file" ] || continue
        [ -z "$(users_of "$file")" ] || continue
        rm -rf "$entry" || echo "note: $entry could not be removed whole" >&2
    done
}

case "${1:-}:$#" in
    check:2) check "$2" ;;
    keep:2) keep "$2" ;;
    sweep:1) sweep ;;
    *) die "usage: kept-host.sh check|keep APP, or kept-host.sh sweep" ;;
esac
