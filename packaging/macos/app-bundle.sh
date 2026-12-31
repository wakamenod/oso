#!/usr/bin/env bash
# oso.app without the browser (ADR 0187, ADR 0205): the bundle `just install` and `just dist`
# share. The browser's part is browser-bundle.sh's (ADR 0206).
#
#   app-bundle.sh needs
#       Fails unless the tarballs and the Zig that oso-term's build script needs are there
#       (ADR 0120), which the build would say only after a long while.
#   app-bundle.sh assemble APP BIN VERSION WORK VIEW_HELPER SESSION_HOST DEVICE_HELPER
#       Makes APP, which must not exist yet, from the executable BIN: Contents/MacOS/oso,
#       Contents/Info.plist from packaging/macos/Info.plist with VERSION, and the icon in
#       Contents/Resources, drawn in the directory WORK. The executable VIEW_HELPER goes beside
#       oso as Contents/MacOS/oso-view-helper, which decodes pictures in its sandbox (ADR 0231),
#       SESSION_HOST as Contents/MacOS/oso-session-host, a native session's host (ADR 0312), and
#       DEVICE_HELPER as Contents/MacOS/oso-device-helper, which gets a simulator's live picture
#       (ADR 0357).
#   app-bundle.sh dist-parts APP
#       For `just dist`, once APP holds its mark and before it is signed: takes the device helper
#       out again while dist_device_helper, below, says no. Any APP with no mark keeps it.
#   app-bundle.sh sign APP IDENTITY none|secure
#       Signs APP's view helper, session host and device helper, then APP as a whole, with
#       IDENTITY (`-` for ad hoc), the hardened runtime and no entitlements; with a secure
#       timestamp or none. Prints the kind: ad-hoc, local or developer-id.
#   app-bundle.sh sign-view-helper APP IDENTITY none|secure
#       Signs only APP's view helper, as `sign` does: for browser-bundle.sh, which signs the
#       rest of APP itself.
#   app-bundle.sh sign-session-host APP IDENTITY none|secure
#       Signs only APP's session host, as `sign` does: for browser-bundle.sh too.
#   app-bundle.sh sign-device-helper APP IDENTITY none|secure
#       The same for APP's device helper.
#   app-bundle.sh check APP
#       Fails unless APP verifies strictly, its Mach-Os are Contents/MacOS/oso, the view
#       helper, the session host and the device helper, and the four signatures have the hardened
#       runtime and no entitlements.
#   app-bundle.sh check-view-helper APP
#       Fails unless APP's view helper is there, verifies, and is signed with the hardened
#       runtime and no entitlements: for browser-bundle.sh's check.
#   app-bundle.sh check-session-host APP
#       The same for APP's session host.
#   app-bundle.sh check-device-helper APP
#       The same for APP's device helper.
#   app-bundle.sh kind APP
#       Prints the kind of APP's signature: ad-hoc, local or developer-id.
#   app-bundle.sh zip APP ZIP
#       Makes ZIP, which holds APP's folder, with no resource forks, extended attributes,
#       quarantine or access lists, then checks it as check-zip does. A plain `ditto -c -k`
#       stores each file's extended attributes (every file the dist build Mac makes carries
#       com.apple.provenance) as an AppleDouble `._` file, which an unpacker that drops Mac
#       metadata writes as a real file inside the sealed bundle, and the seal breaks.
#   app-bundle.sh check-zip ZIP
#       Fails if ZIP lists an AppleDouble `._` entry or a `__MACOSX` folder.
#   app-bundle.sh smoke ZIP
#       For a dist, with the browser (ADR 0205, ADR 0211): checks ZIP as check-zip does,
#       unpacks it into a new scratch directory as an install would, and fails unless it holds
#       oso.app alone, every file of smoke_needs is there, every library each Mach-O names is
#       the system's or a file inside the app, and the app starts: `oso --help` prints the
#       usage, `oso shell-integration zsh` a script, and the view helper, the session host
#       and the device helper, with no channel, each stop with its own status 2. Each runs with
#       no environment but a scratch HOME, OSO_STATE_DIR, XDG_CONFIG_HOME, CLAUDE_CONFIG_DIR and TMPDIR, which must stay empty,
#       for at most 30 s. Signatures are not its part: `just dist` and dist-publish.sh check
#       them before. The scratch directory goes, whatever the end.
#   app-bundle.sh smoke-with ZIP SECONDS
#       `smoke` with SECONDS in place of 30, for app-bundle-test.sh.
#
# The identity's name is never printed: a Developer ID's holds the person's name and Team ID.
set -euo pipefail

id=io.github.wakamenod.oso
# The view helper (ADR 0231): beside oso, where oso looks for it, with an identifier of its own.
view_helper=Contents/MacOS/oso-view-helper
# A native session's host (ADR 0312): beside oso too, with an identifier of its own.
session_host=Contents/MacOS/oso-session-host
# The device helper (ADR 0357): the same.
device_helper=Contents/MacOS/oso-device-helper
# Whether a dist holds the device helper: `no` for the one dist that brings the updater which
# takes it (ADR 0212, the bridge), `yes` from the next one. Only a bundle with the dist mark
# asks: any other always holds it. `sign`, `check` and `smoke` hold a dist to exactly this, so a
# dist is built and published from checkouts that say the same.
dist_device_helper=no
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../.." && pwd)

die() {
    echo "error: $*" >&2
    exit 1
}

needs() {
    local lock=$root/crates/oso-term/ghostty-vt.lock version tarballs name zig
    field() { awk -v k="$1" '$1 == k { print $2 }' "$lock"; }
    version=$(field version)
    tarballs="${OSO_GHOSTTY_VT_DIR:-${OSO_VENDOR_DIR:-$HOME/.cache/oso/vendor}/libghostty-vt-$version}"
    for name in $(awk '$1 == "source" || $1 == "deps" { print $2 }' "$lock"); do
        [ -f "$tarballs/$name" ] || die "$tarballs/$name is missing: run \`just ghostty-vt\` first"
    done
    zig="${ZIG:-zig}"
    command -v "$zig" >/dev/null || die "needs Zig $(field zig) on PATH, or set ZIG (ADR 0120)"
}

assemble() {
    local app=$1 bin=$2 version=$3 work=$4 helper=$5 host=$6 device=$7
    # CFBundleVersion takes only numbers and dots.
    [[ "$version" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] \
        || die "the crate version $version does not fit CFBundleVersion"
    [ ! -e "$app" ] && [ ! -L "$app" ] || die "$app is there already"
    [ -d "$work" ] || die "$work is not a directory"
    [ -f "$helper" ] || die "no view helper executable at $helper"
    [ -f "$host" ] || die "no session host executable at $host"
    [ -f "$device" ] || die "no device helper executable at $device"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$bin" "$app/Contents/MacOS/oso"
    chmod 755 "$app/Contents/MacOS/oso"
    cp "$helper" "$app/$view_helper"
    chmod 755 "$app/$view_helper"
    cp "$host" "$app/$session_host"
    chmod 755 "$app/$session_host"
    cp "$device" "$app/$device_helper"
    chmod 755 "$app/$device_helper"
    sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
    plutil -lint -s "$app/Contents/Info.plist"
    # The icon, scaled down from the 1024 px picture. A size drawn apart for small use (fewer,
    # thicker lines), icon-small-16.png or icon-small-32.png, is taken as it is.
    local set=$work/oso.iconset spec px small
    mkdir "$set"
    cp "$here/icon.png" "$set/icon_512x512@2x.png"
    for spec in 16x16:16 16x16@2x:32 32x32:32 32x32@2x:64 128x128:128 128x128@2x:256 \
        256x256:256 256x256@2x:512 512x512:512; do
        px=${spec#*:}
        small=$here/icon-small-$px.png
        if [ -f "$small" ]; then
            cp "$small" "$set/icon_${spec%:*}.png"
        else
            sips -z "$px" "$px" "$here/icon.png" --out "$set/icon_${spec%:*}.png" >/dev/null
        fi
    done
    iconutil -c icns "$set" -o "$app/Contents/Resources/oso.icns"
    rm -rf "$set"
}

# Whether `app` must hold the device helper; if not, it must hold nothing in its place.
wants_device_helper() {
    [ ! -e "$1/Contents/Resources/distribution" ] || [ "$dist_device_helper" = yes ]
}

# Fails if `app`, a dist that must hold no device helper, has something in its place.
no_device_helper() {
    [ ! -e "$1/$device_helper" ] && [ ! -L "$1/$device_helper" ] \
        || die "$1 has a device helper, which a dist must not hold yet (dist_device_helper)"
}

dist_parts() {
    local app=$1
    [ -f "$app/Contents/Resources/distribution" ] || die "$app is not marked as a dist"
    [ -f "$app/$device_helper" ] || die "$app has no device helper"
    wants_device_helper "$app" || rm "$app/$device_helper"
}

kind() {
    local details
    details=$(codesign --display --verbose=2 "$1" 2>&1)
    if grep -q '^Signature=adhoc' <<< "$details"; then
        echo ad-hoc
    elif grep -q '^Authority=Developer ID Application:' <<< "$details"; then
        echo developer-id
    else
        echo local
    fi
}

# The codesign option for the timestamp `none` or `secure`.
stamp_of() {
    case "$1" in
        none) echo --timestamp=none ;;
        secure) echo --timestamp ;;
        *) die "the timestamp is none or secure" ;;
    esac
}

# Signs `path` with the identifier `ident`, IDENTITY, the hardened runtime and no entitlements.
# What codesign says names the identity when it fails; that name is left out.
sign_as() {
    local path=$1 ident=$2 identity=$3 stamp=$4 said
    said=$(codesign --force --sign "$identity" --identifier "$ident" --options runtime "$stamp" \
        "$path" 2>&1) || die "codesign could not sign $path: ${said//"$identity"/the identity}"
}

# Nested code is signed before the bundle that seals it.
sign_view_helper() {
    local app=$1 identity=$2 stamp
    stamp=$(stamp_of "$3")
    [ -f "$app/$view_helper" ] || die "$app has no view helper"
    xattr -c "$app/$view_helper"
    sign_as "$app/$view_helper" "$id.view-helper" "$identity" "$stamp"
}

sign_session_host() {
    local app=$1 identity=$2 stamp
    stamp=$(stamp_of "$3")
    [ -f "$app/$session_host" ] || die "$app has no session host"
    xattr -c "$app/$session_host"
    sign_as "$app/$session_host" "$id.session-host" "$identity" "$stamp"
}

sign_device_helper() {
    local app=$1 identity=$2 stamp
    stamp=$(stamp_of "$3")
    wants_device_helper "$app" || { no_device_helper "$app"; return; }
    [ -f "$app/$device_helper" ] || die "$app has no device helper"
    xattr -c "$app/$device_helper"
    sign_as "$app/$device_helper" "$id.device-helper" "$identity" "$stamp"
}

sign() {
    local app=$1 identity=$2 stamp
    stamp=$(stamp_of "$3")
    # Extended attributes, such as Finder information, make codesign refuse the bundle.
    xattr -cr "$app"
    sign_view_helper "$app" "$identity" "$3"
    sign_session_host "$app" "$identity" "$3"
    sign_device_helper "$app" "$identity" "$3"
    sign_as "$app" "$id" "$identity" "$stamp"
    kind "$app"
}

# Fails unless `path` is signed with the hardened runtime and no entitlements.
check_signature() {
    local path=$1 details
    details=$(codesign --display --verbose=1 "$path" 2>&1)
    grep -Eq '^CodeDirectory .* flags=0x[0-9a-f]+\([^)]*runtime' <<< "$details" \
        || die "the signature of $path has no hardened runtime"
    details=$(codesign --display --entitlements - "$path" 2>/dev/null) \
        || die "the entitlements of $path could not be read"
    [ -z "$details" ] || die "the signature of $path has entitlements"
}

check_view_helper() {
    local app=$1
    [ -f "$app/$view_helper" ] || die "$app has no view helper"
    codesign --verify --strict "$app/$view_helper" 2>/dev/null \
        || die "$app/$view_helper does not verify"
    check_signature "$app/$view_helper"
}

check_session_host() {
    local app=$1
    [ -f "$app/$session_host" ] || die "$app has no session host"
    codesign --verify --strict "$app/$session_host" 2>/dev/null \
        || die "$app/$session_host does not verify"
    check_signature "$app/$session_host"
}

check_device_helper() {
    local app=$1
    wants_device_helper "$app" || { no_device_helper "$app"; return; }
    [ -f "$app/$device_helper" ] || die "$app has no device helper"
    codesign --verify --strict "$app/$device_helper" 2>/dev/null \
        || die "$app/$device_helper does not verify"
    check_signature "$app/$device_helper"
}

is_mach_o() {
    case "$(head -c 4 "$1" | xxd -p)" in
        cffaedfe | cefaedfe | feedfacf | feedface | cafebabe | bebafeca) return 0 ;;
        *) return 1 ;;
    esac
}

check() {
    local app=$1 file
    codesign --verify --strict "$app" 2>/dev/null || die "$app does not verify"
    # The Mach-Os are oso's, the two helpers' and the session host's: anything else would run
    # unsigned by this, or unchecked.
    while IFS= read -r -d '' file; do
        if is_mach_o "$file"; then
            [ "$file" = "$app/Contents/MacOS/oso" ] || [ "$file" = "$app/$view_helper" ] \
                || [ "$file" = "$app/$session_host" ] || [ "$file" = "$app/$device_helper" ] \
                || die "$app holds another Mach-O: $file"
        fi
    done < <(find "$app" -type f -print0)
    check_signature "$app"
    check_view_helper "$app"
    check_session_host "$app"
    check_device_helper "$app"
}

zip_app() {
    local app=$1 zip=$2
    ditto -c -k --norsrc --noextattr --noqtn --noacl --keepParent "$app" "$zip" \
        || die "could not zip $app"
    check_zip "$zip"
}

check_zip() {
    local zip=$1 entries bad
    entries=$(zipinfo -1 "$zip") || die "$zip is not a zip zipinfo can list"
    bad=$(grep -E '(^|/)(\._[^/]*|__MACOSX)(/|$)' <<< "$entries" || true)
    [ -z "$bad" ] || die "$zip holds $(wc -l <<< "$bad" | tr -d ' ') AppleDouble or __MACOSX" \
        "entries, which would land as files in the sealed app, such as $(head -n 1 <<< "$bad")"
}

# What the dist `app` holds besides what its Mach-Os name: oso, the view helper (ADR 0231), the
# session host (ADR 0312), the device helper (ADR 0357) if it is to hold one, the browser's two
# helper apps, the CEF framework's library and its sandbox, which oso and the helpers open (ADR
# 0206), and what oso reads from Contents/Resources. Other files of the framework are CEF's to
# name: Chromium reports their lack only when the browser starts.
smoke_needs() {
    local app=$1 frameworks=Contents/Frameworks name
    local cef="$frameworks/Chromium Embedded Framework.framework"
    printf '%s\n' Contents/Info.plist Contents/MacOS/oso "$view_helper" "$session_host" \
        Contents/Resources/oso.icns Contents/Resources/cef-version \
        Contents/Resources/cef-source Contents/Resources/distribution \
        "$cef/Chromium Embedded Framework" "$cef/Libraries/libcef_sandbox.dylib"
    if wants_device_helper "$app"; then printf '%s\n' "$device_helper"; fi
    for name in "oso Helper" "oso Helper (Renderer)"; do
        printf '%s\n' "$frameworks/$name.app/Contents/Info.plist" \
            "$frameworks/$name.app/Contents/MacOS/$name"
    done
}

# The paths of the load commands `cmds` (|-separated) in the Mach-O `file`, one a line: the
# libraries it needs, or its LC_RPATHs. otool reads it from its input: it takes a path that
# ends in `)`, as `oso Helper (Renderer)` does, for a member of an archive. Its callers run it
# in $( ) and pass its failure on with `|| exit 1`, as die only ends that subshell.
load_paths() {
    local file=$1 cmds=$2 said
    said=$(otool -l /dev/stdin < "$file" 2>&1) || die "otool cannot read ${file#"$app_root"/}"
    case "$said" in
        *"Load command 0"*) ;;
        *) die "otool reads no load command in ${file#"$app_root"/}" ;;
    esac
    awk -v cmds="|$cmds|" '
        $1 == "cmd" { cmd = $2 }
        ($1 == "name" || $1 == "path") && index(cmds, "|" cmd "|") {
            sub(/^ *(name|path) /, ""); sub(/ \(offset [0-9]+\)$/, ""); print
        }' <<< "$said"
}

# Whether the path is a file, not a link, inside the app, its folder taken through any link.
in_app() {
    local dir
    dir=$(cd "$(dirname "$1")" 2>/dev/null && pwd -P) || return 1
    case "$dir/" in
        "$app_root"/*) [ -f "$dir/$(basename "$1")" ] && [ ! -L "$dir/$(basename "$1")" ] ;;
        *) return 1 ;;
    esac
}

# `file`'s LC_RPATHs, each as `FOLDER<tab>RPATH`, FOLDER the one @loader_path stands for.
rpaths_of() {
    local file=$1 dir rpath paths
    paths=$(load_paths "$file" LC_RPATH) || exit 1
    dir=$(dirname "$file")
    while IFS= read -r rpath; do
        if [ -n "$rpath" ]; then printf '%s\t%s\n' "$dir" "$rpath"; fi
    done <<< "$paths"
}

# Whether the dependency `dep` of the Mach-O `file` resolves: a system library by its absolute
# path, or a file in the app by @loader_path, @executable_path (any of the app's executables'
# folders) or @rpath (`file`'s own LC_RPATHs, `rpaths` as rpaths_of prints them, and the
# executables', each from its own folder).
resolves() {
    local file=$1 dep=$2 rpaths=$3 base rpath exe rest
    case "$dep" in
        /usr/lib/* | /System/Library/*) return 0 ;;
        @loader_path/*) in_app "$(dirname "$file")/${dep#@loader_path/}"; return ;;
        @executable_path/*)
            while IFS= read -r exe; do
                in_app "$exe/${dep#@executable_path/}" && return 0
            done <<< "$executable_dirs"
            return 1 ;;
        @rpath/*) rest=${dep#@rpath/} ;;
        *) return 1 ;;
    esac
    while IFS=$'\t' read -r base rpath; do
        case "$rpath" in
            "") continue ;;
            @loader_path | @loader_path/*) rpath=$base${rpath#@loader_path} ;;
            @executable_path | @executable_path/*)
                while IFS= read -r exe; do
                    in_app "$exe${rpath#@executable_path}/$rest" && return 0
                done <<< "$executable_dirs"
                continue ;;
            /usr/lib/* | /System/Library/*) return 0 ;;
            /*) ;;
            *) continue ;;
        esac
        in_app "$rpath/$rest" && return 0
    done <<< "$rpaths"$'\n'"$executable_rpaths"
    return 1
}

# The load commands that name a library a Mach-O needs.
needs_cmds=LC_LOAD_DYLIB\|LC_LOAD_WEAK_DYLIB\|LC_REEXPORT_DYLIB\|LC_LOAD_UPWARD_DYLIB
needs_cmds=$needs_cmds\|LC_LAZY_LOAD_DYLIB

# The LC_RPATHs of the executables among `mach_os`, oso's and each helper app's, as rpaths_of.
# Apart from smoke_links: bash 3.2, the system's, cannot read a case inside $( ).
executables_rpaths() {
    local app=$1 mach_os=$2 file
    while IFS= read -r file; do
        case "$file" in
            "$app/Contents/MacOS/"* | "$app/Contents/Frameworks/"*.app/Contents/MacOS/*)
                rpaths_of "$file" || exit 1 ;;
        esac
    done <<< "$mach_os"
}

# Every library each Mach-O in the app names is the system's or a file in the app.
smoke_links() {
    local app=$1 file dep mach_os deps rpaths
    mach_os=$(find "$app" -type f -print0 | while IFS= read -r -d '' file; do
        if is_mach_o "$file"; then printf '%s\n' "$file"; fi
    done)
    [ -n "$mach_os" ] || die "oso.app holds no Mach-O"
    # The folders of the app's executables, oso's and each helper app's, and their rpaths.
    executable_dirs=$(printf '%s\n' "$app/Contents/MacOS"
        find "$app/Contents/Frameworks" -path '*.app/Contents/MacOS' -type d 2>/dev/null)
    executable_rpaths=$(executables_rpaths "$app" "$mach_os") || exit 1
    while IFS= read -r file; do
        deps=$(load_paths "$file" "$needs_cmds") || exit 1
        rpaths=$(rpaths_of "$file") || exit 1
        while IFS= read -r dep; do
            [ -n "$dep" ] || continue
            resolves "$file" "$dep" "$rpaths" || case "$dep" in
                @*) die "${file#"$app"/} needs $dep, which is not in the app" ;;
                *) die "${file#"$app"/} needs $dep, which is neither the system's nor in the app" ;;
            esac
        done <<< "$deps"
    done <<< "$mach_os"
}

# Runs the command with no environment but the scratch folders under `scratch`, from no input,
# with descriptor 3 closed, for at most `limit` seconds, its output in scratch/out and
# scratch/err. Returns its status, 128 + N when signal N ended it; sets timed_out when it ran
# too long and was killed.
run_scratch() {
    local scratch=$1 limit=$2 pid tenths=0
    shift 2
    timed_out=0
    env -i HOME="$scratch/home" OSO_STATE_DIR="$scratch/state" \
        XDG_CONFIG_HOME="$scratch/config" CLAUDE_CONFIG_DIR="$scratch/claude" \
        TMPDIR="$scratch/tmp/" PATH=/usr/bin:/bin LANG=C \
        "$@" < /dev/null > "$scratch/out" 2> "$scratch/err" 3>&- &
    pid=$!
    while kill -0 "$pid" 2>/dev/null; do
        if [ "$tenths" -ge $((limit * 10)) ]; then
            timed_out=1
            kill -KILL "$pid" 2>/dev/null || true
            break
        fi
        sleep 0.1
        tenths=$((tenths + 1))
    done
    wait "$pid" 2>/dev/null
}

# Fails, saying how the run `what` ended and the start of what it wrote to its error output.
run_failed() {
    local what=$1 status=$2 scratch=$3 how
    if [ "$timed_out" = 1 ]; then
        how="ran past the limit and was stopped"
    elif [ "$status" -gt 128 ]; then
        how="was ended by signal $((status - 128))"
    else
        how="ended with status $status"
    fi
    die "$what $how; its error output began:"$'\n'"$(head -n 20 "$scratch/err")"
}

smoke_runs() {
    local app=$1 scratch=$2 limit=$3 status dir
    status=0
    run_scratch "$scratch" "$limit" "$app/Contents/MacOS/oso" --help || status=$?
    [ "$status" = 0 ] && [ "$timed_out" = 0 ] || run_failed "oso --help" "$status" "$scratch"
    head -n 1 "$scratch/out" | grep -q '^usage: oso ' || die "oso --help printed no usage"
    status=0
    run_scratch "$scratch" "$limit" "$app/Contents/MacOS/oso" shell-integration zsh || status=$?
    [ "$status" = 0 ] && [ "$timed_out" = 0 ] \
        || run_failed "oso shell-integration zsh" "$status" "$scratch"
    [ -s "$scratch/out" ] || die "oso shell-integration zsh printed nothing"
    # With no channel at descriptor 3, the view helper stops at once with status 2, before
    # its sandbox: its own code ran. A library the loader cannot find ends it with a signal.
    status=0
    run_scratch "$scratch" "$limit" "$app/$view_helper" || status=$?
    [ "$status" = 2 ] && [ "$timed_out" = 0 ] \
        || run_failed "oso-view-helper with no channel" "$status" "$scratch"
    # The session host the same: with no channel, status 2, before it binds or starts anything.
    status=0
    run_scratch "$scratch" "$limit" "$app/$session_host" || status=$?
    [ "$status" = 2 ] && [ "$timed_out" = 0 ] \
        || run_failed "oso-session-host with no channel" "$status" "$scratch"
    # The device helper the same: with no channel, status 2, before it loads a framework.
    if wants_device_helper "$app"; then
        status=0
        run_scratch "$scratch" "$limit" "$app/$device_helper" || status=$?
        [ "$status" = 2 ] && [ "$timed_out" = 0 ] \
            || run_failed "oso-device-helper with no channel" "$status" "$scratch"
    fi
    for dir in home state config claude tmp; do
        [ -z "$(ls -A "$scratch/$dir")" ] || die "the runs wrote into the scratch $dir" \
            "folder: $(find "$scratch/$dir" -mindepth 1 -maxdepth 1 | head -n 3)"
    done
}

smoke_with() (
    zip=$1
    limit=$2
    [[ "$limit" =~ ^[1-9][0-9]{0,3}$ ]] || die "the limit is a number of seconds from 1"
    [ -f "$zip" ] || die "no zip at $zip"
    otool -h /usr/bin/true >/dev/null 2>&1 || die "needs otool, from the Command Line Tools"
    check_zip "$zip"
    scratch=$(mktemp -d "${TMPDIR:-/tmp}/oso-smoke.XXXXXX")
    # shellcheck disable=SC2064 # the path is fixed now
    trap "rm -rf '$scratch'" EXIT
    mkdir "$scratch/unpacked" "$scratch/home" "$scratch/state" "$scratch/config" \
        "$scratch/claude" "$scratch/tmp"
    ditto -x -k --norsrc --noextattr --noqtn --noacl "$zip" "$scratch/unpacked" \
        || die "$zip does not unpack"
    [ "$(ls -A "$scratch/unpacked")" = oso.app ] || die "$zip holds more than oso.app"
    app=$scratch/unpacked/oso.app
    [ -d "$app" ] && [ ! -L "$app" ] || die "oso.app in $zip is not a folder"
    app_root=$(cd "$app" && pwd -P)
    app=$app_root
    while IFS= read -r need; do
        [ -f "$app/$need" ] && [ ! -L "$app/$need" ] || die "oso.app has no $need"
    done < <(smoke_needs "$app")
    wants_device_helper "$app" || no_device_helper "$app"
    smoke_links "$app"
    smoke_runs "$app" "$scratch" "$limit"
    echo "smoke: $(basename "$zip") unpacks, holds its files, finds its libraries and starts"
)

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    needs:0) needs ;;
    assemble:7) assemble "$@" ;;
    dist-parts:1) dist_parts "$@" ;;
    sign:3) sign "$@" ;;
    sign-view-helper:3) sign_view_helper "$@" ;;
    sign-session-host:3) sign_session_host "$@" ;;
    sign-device-helper:3) sign_device_helper "$@" ;;
    check:1) check "$@" ;;
    check-view-helper:1) check_view_helper "$@" ;;
    check-session-host:1) check_session_host "$@" ;;
    check-device-helper:1) check_device_helper "$@" ;;
    kind:1) kind "$@" ;;
    zip:2) zip_app "$@" ;;
    check-zip:1) check_zip "$@" ;;
    smoke:1) smoke_with "$1" 30 ;;
    smoke-with:2) smoke_with "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
