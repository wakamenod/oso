#!/usr/bin/env bash
# oso.app without the browser (ADR 0187, ADR 0205): the bundle `just install` and `just dist`
# share. The browser's part is browser-bundle.sh's (ADR 0206).
#
#   app-bundle.sh needs
#       Fails unless the tarballs and the Zig that oso-term's build script needs are there
#       (ADR 0120), which the build would say only after a long while.
#   app-bundle.sh assemble APP BIN VERSION WORK VIEW_HELPER
#       Makes APP, which must not exist yet, from the executable BIN: Contents/MacOS/oso,
#       Contents/Info.plist from packaging/macos/Info.plist with VERSION, and the icon in
#       Contents/Resources, drawn in the directory WORK. The executable VIEW_HELPER goes beside
#       oso as Contents/MacOS/oso-view-helper, which decodes pictures in its sandbox (ADR 0231).
#   app-bundle.sh sign APP IDENTITY none|secure
#       Signs APP's view helper, then APP as a whole, with IDENTITY (`-` for ad hoc), the
#       hardened runtime and no entitlements; with a secure timestamp or none. Prints the kind:
#       ad-hoc, local or developer-id.
#   app-bundle.sh sign-view-helper APP IDENTITY none|secure
#       Signs only APP's view helper, as `sign` does: for browser-bundle.sh, which signs the
#       rest of APP itself.
#   app-bundle.sh check APP
#       Fails unless APP verifies strictly, its Mach-Os are Contents/MacOS/oso and the view
#       helper, and both signatures have the hardened runtime and no entitlements.
#   app-bundle.sh check-view-helper APP
#       Fails unless APP's view helper is there, verifies, and is signed with the hardened
#       runtime and no entitlements: for browser-bundle.sh's check.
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
#
# The identity's name is never printed: a Developer ID's holds the person's name and Team ID.
set -euo pipefail

id=io.github.wakamenod.oso
# The view helper (ADR 0231): beside oso, where oso looks for it, with an identifier of its own.
view_helper=Contents/MacOS/oso-view-helper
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
    local app=$1 bin=$2 version=$3 work=$4 helper=$5
    # CFBundleVersion takes only numbers and dots.
    [[ "$version" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] \
        || die "the crate version $version does not fit CFBundleVersion"
    [ ! -e "$app" ] && [ ! -L "$app" ] || die "$app is there already"
    [ -d "$work" ] || die "$work is not a directory"
    [ -f "$helper" ] || die "no view helper executable at $helper"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$bin" "$app/Contents/MacOS/oso"
    chmod 755 "$app/Contents/MacOS/oso"
    cp "$helper" "$app/$view_helper"
    chmod 755 "$app/$view_helper"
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

sign() {
    local app=$1 identity=$2 stamp
    stamp=$(stamp_of "$3")
    # Extended attributes, such as Finder information, make codesign refuse the bundle.
    xattr -cr "$app"
    sign_view_helper "$app" "$identity" "$3"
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

check() {
    local app=$1 file magic
    codesign --verify --strict "$app" 2>/dev/null || die "$app does not verify"
    # The Mach-Os are oso's and the view helper's: anything else would run unsigned by this, or
    # unchecked.
    while IFS= read -r -d '' file; do
        magic=$(head -c 4 "$file" | xxd -p)
        case "$magic" in
            cffaedfe | cefaedfe | feedfacf | feedface | cafebabe | bebafeca)
                [ "$file" = "$app/Contents/MacOS/oso" ] || [ "$file" = "$app/$view_helper" ] \
                    || die "$app holds another Mach-O: $file" ;;
        esac
    done < <(find "$app" -type f -print0)
    check_signature "$app"
    check_view_helper "$app"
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

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    needs:0) needs ;;
    assemble:5) assemble "$@" ;;
    sign:3) sign "$@" ;;
    sign-view-helper:3) sign_view_helper "$@" ;;
    check:1) check "$@" ;;
    check-view-helper:1) check_view_helper "$@" ;;
    kind:1) kind "$@" ;;
    zip:2) zip_app "$@" ;;
    check-zip:1) check_zip "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
