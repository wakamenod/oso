#!/usr/bin/env bash
# Installs and removes the nightly CEF job (ADR 0267, decision 2) for the account that runs
# it, on the CEF build Mac. `just cef-nightly-install` and `just cef-nightly-uninstall` call it:
#
#   install.sh install ROOT
#       ROOT is the CEF build folder (such as ~/cef-build), kept between builds. Writes
#       ROOT/nightly/config (the path of gh), clones oso into ROOT/oso from this checkout's
#       origin when it is not there, with this checkout's git name and e-mail as its own,
#       copies launch.sh to ~/Library/Application Support/oso-cef-nightly/, writes the user
#       agent ~/Library/LaunchAgents/<bundle id>.cef-nightly.plist, and loads it with launchctl.
#   install.sh uninstall
#       Unloads the agent and removes the plist and the launcher. ROOT stays.
#   install.sh plist LABEL LAUNCHER ROOT
#       Prints the agent's plist, for nightly-test.sh.
#
# The agent runs at 02:00 local time, as a standard process at nice 10: a background one would
# hold the compile to the efficiency cores. Its output goes to ROOT/nightly/launchd.log.
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../../.." && pwd)
launcher_dir="$HOME/Library/Application Support/oso-cef-nightly"

xml() {
    local s=$1
    s=${s//&/&amp;}
    s=${s//</&lt;}
    s=${s//>/&gt;}
    printf '%s' "$s"
}

plist() {
    local label=$1 launcher=$2 root=$3
    cat <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>$(xml "$label")</string>
    <key>ProgramArguments</key>
    <array>
        <string>/bin/bash</string>
        <string>--noprofile</string>
        <string>--norc</string>
        <string>$(xml "$launcher")</string>
        <string>$(xml "$root")</string>
    </array>
    <key>StartCalendarInterval</key>
    <dict>
        <key>Hour</key>
        <integer>2</integer>
        <key>Minute</key>
        <integer>0</integer>
    </dict>
    <key>ProcessType</key>
    <string>Standard</string>
    <key>Nice</key>
    <integer>10</integer>
    <key>StandardOutPath</key>
    <string>$(xml "$root/nightly/launchd.log")</string>
    <key>StandardErrorPath</key>
    <string>$(xml "$root/nightly/launchd.log")</string>
</dict>
</plist>
EOF
}

label() {
    local id
    id=$(plutil -extract CFBundleIdentifier raw "$repo/packaging/macos/Info.plist") \
        || die "no bundle id in Info.plist"
    [[ "$id" =~ ^[A-Za-z0-9.-]+$ ]] || die "the bundle id does not fit"
    echo "$id.cef-nightly"
}

install_job() {
    local root=$1 url gh name email lbl agent
    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "the job runs on an Apple silicon Mac"
    [[ "$root" = /* ]] && [ -d "$root" ] && [ ! -L "$root" ] || die "$root is not a folder's absolute path"
    url=$(git -C "$repo" remote get-url origin)
    [[ "$url" =~ ^https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] \
        || die "this checkout's origin is not an https address on GitHub: $url"
    gh=$(command -v gh) || die "no gh: the job opens its pull requests with it"
    [[ "$gh" = /* ]] && [[ "$gh" =~ ^[A-Za-z0-9._/-]+$ ]] || die "gh's path does not fit: $gh"
    "$gh" auth status >/dev/null 2>&1 || die "gh is not logged in"
    name=$(git -C "$repo" config user.name) && email=$(git -C "$repo" config user.email) \
        || die "this checkout has no git user.name or user.email for the job's commits"
    mkdir -p "$root/nightly"
    printf 'gh %s\n' "$gh" > "$root/nightly/config"
    if [ ! -d "$root/oso" ]; then
        GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git clone -q "$url" "$root/oso"
    fi
    [ "$(git -C "$root/oso" remote get-url origin)" = "$url" ] \
        || die "$root/oso is a clone of something else"
    git -C "$root/oso" config user.name "$name"
    git -C "$root/oso" config user.email "$email"
    mkdir -p "$launcher_dir"
    install -m 755 "$here/launch.sh" "$launcher_dir/launch.sh"
    lbl=$(label)
    agent="$HOME/Library/LaunchAgents/$lbl.plist"
    mkdir -p "$HOME/Library/LaunchAgents"
    plist "$lbl" "$launcher_dir/launch.sh" "$root" > "$agent"
    plutil -lint -s "$agent" || die "the plist does not lint"
    launchctl bootout "gui/$(id -u)/$lbl" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$agent"
    echo "installed $lbl: runs at 02:00 from $launcher_dir/launch.sh, for $root"
    echo "a run by hand: just cef-nightly-run"
}

uninstall_job() {
    local lbl
    lbl=$(label)
    launchctl bootout "gui/$(id -u)/$lbl" 2>/dev/null || true
    rm -f "$HOME/Library/LaunchAgents/$lbl.plist"
    rm -rf "$launcher_dir"
    echo "removed $lbl; the CEF build folder stays"
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    install:1) install_job "$@" ;;
    uninstall:0) uninstall_job ;;
    plist:3) plist "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
