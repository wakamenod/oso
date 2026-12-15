#!/usr/bin/env bash
# oso's first install on another Mac, in one command (ADR 0270): the newest dist from the
# private dists repository, checked as dist-publish.sh checks it, into ~/Applications/oso.app,
# and the read-only token into the login keychain, where the dist's own updater reads it
# (ADR 0212). Run on that Mac, from the public repository at a dist-N tag:
#
#   curl -fsSLo /tmp/oso-install.sh \
#     https://raw.githubusercontent.com/wakamenod/oso/dist-N/packaging/macos/dist-install.sh \
#     && bash /tmp/oso-install.sh OWNER/DISTS
#
# Downloaded whole, then run, so a cut download cannot run half a script.
#
#   dist-install.sh OWNER/DISTS
#       1. Asks for the token once, hidden, from the terminal. It stays in this shell: never
#          in a command line, a child's environment, a file or a log. curl reads it on its
#          standard input as its configuration, as oso's updater sends it.
#       2. dists.txt through GitHub's API; its newest line; that release asset, through the
#          one redirect GitHub answers with, to release-assets.githubusercontent.com alone and
#          without the token; its size and SHA-256 against the line.
#       3. No AppleDouble `._` entry and no `__MACOSX` folder; unpacked with no extended
#          attributes; the signature strictly, with its nested code, as oso's, from Apple's
#          anchor and notarized; the stapled ticket (when the developer tools are there);
#          Gatekeeper's "Notarized Developer ID"; the dist mark; the line's build number,
#          version and CEF.
#       4. Into ~/Applications/oso.app. One there already must be an older dist, and not
#          running, nor any session's host from it, which would be left without its code and
#          could not be attached again (ADR 0320).
#       5. The token as the keychain item oso reads (service io.github.wakamenod.oso.dists,
#          account OWNER/DISTS), which oso alone may read without asking, fed to `security`
#          on its standard input. Then the command to run if macOS asks before oso reads it.
#
#   dist-install.sh token OWNER/DISTS [APP]
#       For a Mac whose oso is built from source (ADR 0271), or a new token for a dist: step 1's
#       token and step 5's keychain item, for APP, by default ~/Applications/oso.app, whose
#       CEF updater reads it to fetch the self-built CEF from OWNER/DISTS. Nothing is fetched or
#       installed. A Developer-ID build reads the item in its daily check; any other reads it
#       only on `browser-update-check`, when macOS may ask once ("Always Allow").
#
# The trust is the private repository's: only a token for it reads the index and the zip, and
# the zip must be the index's. No Team ID is in this repository, so the signature's team is
# not pinned here; oso's updater pins every later dist to this one's team.
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}

service=io.github.wakamenod.oso.dists
identifier=io.github.wakamenod.oso
api=https://api.github.com
api_version=2022-11-28
assets=release-assets.githubusercontent.com
most_index=65536
most_zip=629145600
cef_re='[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\+g[0-9a-f]{7,40}\+chromium-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5}'
# As dist-publish.sh's: dist N VERSION CEF SIZE SHA256 ASSET DATE.
line_re="^dist ([1-9][0-9]{0,8}) ([0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}) ($cef_re) ([1-9][0-9]{0,8}) ([0-9a-f]{64}) ([1-9][0-9]{0,19}) ([0-9]{4}-[0-9]{2}-[0-9]{2})$"

# The newest line of the index in `file`, after checking every line as ADR 0211 says.
newest() {
    local file=$1 line top=0 best="" first=1
    while IFS= read -r line || [ -n "$line" ]; do
        if [ "$first" = 1 ]; then
            [ "$line" = "oso-dists 1" ] || die "dists.txt does not start with 'oso-dists 1'"
            first=0
            continue
        fi
        [[ "$line" =~ $line_re ]] || die "a line of dists.txt does not fit"
        if [ "${BASH_REMATCH[1]}" -gt "$top" ]; then
            top=${BASH_REMATCH[1]}
            best=$line
        fi
    done < "$file"
    [ "$first" = 0 ] || die "dists.txt is empty"
    [ -n "$best" ] || die "dists.txt lists no dist yet"
    echo "$best"
}

# curl with the token, which it reads on its standard input as its configuration.
api_curl() {
    printf 'header = "Authorization: Bearer %s"\n' "$token" \
        | curl -q --config - --proto =https --max-redirs 0 -sS \
            -H "X-GitHub-Api-Version: $api_version" "$@"
}

# The app at `app` is a dist: the mark, and its build number, or nothing.
dist_number() {
    local app=$1 n
    [ -f "$app/Contents/Resources/distribution" ] && [ ! -L "$app/Contents/Resources/distribution" ] \
        || return 0
    n=$(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist" 2>/dev/null) || return 0
    [[ "$n" =~ ^[1-9][0-9]{0,8}$ ]] && echo "$n"
}

# Asks for the token once, hidden, from the terminal, into the caller's `token`.
ask_token() {
    local repo=$1
    echo "A fine-grained token that reads $repo's contents (GitHub → Settings → Developer"
    echo "settings → Fine-grained tokens). It is not shown as you type."
    printf 'Token: '
    if [ -t 0 ]; then
        IFS= read -rs token || true
    else
        IFS= read -rs token < /dev/tty || true
    fi
    echo
    [[ "$token" =~ ^[A-Za-z0-9_]{20,255}$ ]] || die "that is not a GitHub token"
}

# Stores the caller's `token` as the item oso reads, for the app at `target` alone, then forgets
# it: `security -i` reads the command on its standard input, so the token is in no command line.
# -U replaces an item there already. Then reads the item back, its attributes only.
store_token() {
    local repo=$1 target=$2
    printf 'add-generic-password -U -s %s -a %s -T %s -w %s\n' "$service" "$repo" "$target" \
        "$token" | security -i >/dev/null || die "security could not store the token"
    unset token
    security find-generic-password -s "$service" -a "$repo" >/dev/null 2>&1 \
        || die "the keychain holds no token for $repo after storing it"
    echo "stored the token in your login keychain for oso alone ($service, $repo)"
}

# The Team ID that signed the app at `target`, or nothing.
team_of() {
    codesign -dv "$1" 2>&1 | sed -n 's/^TeamIdentifier=\([A-Z0-9]\{10\}\)$/\1/p'
}

# Stops if the dist `have` at `target` is running, or a session's host from it (ADR 0320).
running_check() {
    local have=$1 target=$2
    ! pgrep -f "^$target/Contents/MacOS/oso( |\$)" >/dev/null \
        || die "oso dist-$have is running: quit it (C-x C-c, or oso → Quit oso), then run this again"
    ! pgrep -f "^$target/Contents/MacOS/oso-session-host( |\$)" >/dev/null \
        || die "a session's host of oso dist-$have still runs, which this would leave without its code: open oso and end its session, or wait until the host ends by itself, then run this again"
}

install_dist() {
    local repo=$1 work stage token="" index line n version cef size sha asset said code location
    local zip got app have="" team target=$HOME/Applications/oso.app
    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "oso's dists are for Apple silicon Macs"
    [[ "$repo" =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || die "the dists repository is OWNER/NAME"
    [[ "$HOME" =~ ^/[A-Za-z0-9._/-]+$ ]] || die "your home folder's path holds a character this does not take"

    # 4, first: what is there already, before asking for anything.
    if [ -e "$target" ] || [ -L "$target" ]; then
        [ ! -L "$target" ] || die "$target is a link: move it away first"
        have=$(dist_number "$target")
        [ -n "$have" ] || die "$target is there and is not a dist: move it away first"
        running_check "$have" "$target"
    fi

    umask 077
    work=$(mktemp -d)
    mkdir -p "$HOME/Applications"
    stage=$(mktemp -d "$HOME/Applications/.oso-install.XXXXXX")
    # shellcheck disable=SC2064 # the paths are fixed now
    trap "rm -rf '$work' '$stage'" EXIT

    # 1. The token.
    ask_token "$repo"

    # 2. The index, then the zip.
    index=$work/dists.txt
    code=$(api_curl -H "Accept: application/vnd.github.raw" --max-filesize "$most_index" -m 60 \
        -o "$index" -w '%{http_code}' "$api/repos/$repo/contents/dists.txt") \
        || die "could not read dists.txt from GitHub"
    case $code in
        200) ;;
        401 | 403) die "GitHub refused the token for $repo" ;;
        404) die "the token reads no dists.txt in $repo" ;;
        *) die "GitHub answered $code for dists.txt" ;;
    esac
    line=$(newest "$index")
    [[ "$line" =~ $line_re ]]
    n=${BASH_REMATCH[1]} version=${BASH_REMATCH[2]} cef=${BASH_REMATCH[3]}
    size=${BASH_REMATCH[4]} sha=${BASH_REMATCH[5]} asset=${BASH_REMATCH[6]}
    [ "$size" -le "$most_zip" ] || die "dist-$n's zip is past $most_zip bytes"
    if [ -n "${have:-}" ] && [ "$have" -ge "$n" ]; then
        die "$target is dist-$have already, not older than the newest, dist-$n; it updates itself"
    fi
    echo "dist-$n: oso $version, CEF $cef, $size bytes"
    said=$(api_curl -H "Accept: application/octet-stream" -m 60 -o /dev/null \
        -w '%{http_code} %{redirect_url}' "$api/repos/$repo/releases/assets/$asset") \
        || die "GitHub did not answer for dist-$n's zip"
    code=${said%% *} location=${said#* }
    [ "$code" = 302 ] || die "GitHub answered $code for dist-$n's zip, not a redirect"
    [[ "$location" =~ ^https://$assets/[^[:space:]]+$ ]] && [[ "$location" != *@* ]] \
        && [ "${#location}" -le 4096 ] \
        || die "GitHub redirected dist-$n's zip somewhere other than $assets"
    zip=$work/dist.zip
    # Without the token, and without any header of the first request.
    curl -q --proto =https --max-redirs 0 -fsS --max-filesize "$size" -m 1800 -o "$zip" \
        "$location" || die "could not download dist-$n's zip"
    got=$(stat -f %z "$zip")
    [ "$got" = "$size" ] || die "the zip holds $got bytes, not the index's $size"
    got=$(shasum -a 256 "$zip" | cut -d ' ' -f 1)
    [ "$got" = "$sha" ] || die "the zip's SHA-256 is not the index's"

    # 3. Its contents, then the app.
    got=$(zipinfo -1 "$zip") || die "the zip does not list"
    ! grep -qE '(^|/)(\._[^/]*|__MACOSX)(/|$)' <<< "$got" \
        || die "the zip holds AppleDouble or __MACOSX entries, which would break the app's seal"
    ditto -x -k --norsrc --noextattr --noqtn --noacl "$zip" "$stage" || die "the zip does not unpack"
    [ "$(ls -A "$stage")" = oso.app ] || die "the zip holds more than oso.app"
    app=$stage/oso.app
    [ -d "$app" ] && [ ! -L "$app" ] || die "oso.app in the zip is not a folder"
    codesign --verify --strict --deep \
        -R="anchor apple generic and identifier \"$identifier\" and notarized" "$app" 2>/dev/null \
        || die "the app's signature is not a notarized one of oso's (codesign --verify --strict --deep)"
    # stapler comes with the developer tools; without them, the line above checked notarization.
    if xcode-select -p >/dev/null 2>&1; then
        xcrun stapler validate "$app" >/dev/null 2>&1 || die "the app holds no valid ticket"
    fi
    # spctl names the identity, so only the source line is read.
    said=$(spctl --assess --type execute -vv "$app" 2>&1) || die "Gatekeeper refuses the app"
    grep -q '^source=Notarized Developer ID$' <<< "$said" \
        || die "Gatekeeper does not take the app as a notarized Developer ID one"
    [ "$(dist_number "$app")" = "$n" ] \
        && [ "$(cat "$app/Contents/Resources/distribution")" = 1 ] \
        || die "the app is not marked as dist-$n"
    [ "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version" ] \
        || die "the app's version is not the index's"
    [ "$(cat "$app/Contents/Resources/cef-version" 2>/dev/null)" = "$cef" ] \
        || die "the app's CEF is not the index's"

    # 4. Into place; checked again, as oso may have started meanwhile.
    if [ -n "${have:-}" ]; then
        running_check "$have" "$target"
        mv "$target" "$stage/old.app"
    fi
    mv "$app" "$target"
    echo "installed dist-$n in $target"

    # 5. The token, for oso's updater.
    store_token "$repo" "$target"
    team=$(team_of "$target")
    echo "Open oso from $target. If macOS asks before oso reads the token, allow oso's team once:"
    echo "  security set-generic-password-partition-list -S apple-tool:,teamid:${team:-TEAMID} -s $service"
}

# `token`: the item alone, for the app at `target`, built from source or a dist.
token_only() {
    local repo=$1 target=${2:-$HOME/Applications/oso.app} token="" team
    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "oso's browser is for Apple silicon Macs"
    [[ "$repo" =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || die "the dists repository is OWNER/NAME"
    # The path goes into security's command line, which splits at spaces.
    [[ "$target" =~ ^/[A-Za-z0-9._/-]+\.app$ ]] \
        || die "the app is an absolute path ending in .app, of letters, digits and . _ - / only"
    [ -d "$target" ] && [ ! -L "$target" ] && [ -f "$target/Contents/MacOS/oso" ] \
        || die "$target is not an oso.app: install oso first (just install)"
    ask_token "$repo"
    store_token "$repo" "$target"
    team=$(team_of "$target")
    if [ -n "$team" ]; then
        echo "$target is signed with a Developer ID: its daily check reads the token. If macOS"
        echo "asks before oso reads it, allow oso's team once:"
        echo "  security set-generic-password-partition-list -S apple-tool:,teamid:$team -s $service"
    else
        echo "$target is not signed with a Developer ID: run M-x browser-update-check in oso to"
        echo "fetch the self-built CEF; when macOS asks before oso reads the token, choose Always Allow."
    fi
}

main() {
    case ${1:-}:$# in
        token:2 | token:3)
            shift
            token_only "$@" ;;
        *:1) install_dist "$1" ;;
        *) die "usage: dist-install.sh OWNER/DISTS, or dist-install.sh token OWNER/DISTS [APP]" ;;
    esac
}

main "$@"
