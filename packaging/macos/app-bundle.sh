#!/usr/bin/env bash
# oso.app without the browser (ADR 0187, ADR 0205): the bundle `just install` and `just dist`
# share. The browser's part is browser-bundle.sh's (ADR 0206).
#
#   app-bundle.sh needs
#       Fails unless the tarballs and the Zig that oso-term's build script needs are there
#       (ADR 0120), which the build would say only after a long while.
#   app-bundle.sh assemble APP BIN VERSION WORK
#       Makes APP, which must not exist yet, from the executable BIN: Contents/MacOS/oso,
#       Contents/Info.plist from packaging/macos/Info.plist with VERSION, and the icon in
#       Contents/Resources, drawn in the directory WORK.
#   app-bundle.sh sign APP IDENTITY none|secure
#       Signs APP, which holds one Mach-O, as a whole with IDENTITY (`-` for ad hoc), the
#       hardened runtime and no entitlements; with a secure timestamp or none. Prints the kind:
#       ad-hoc, local or developer-id.
#   app-bundle.sh check APP
#       Fails unless APP verifies strictly, its one Mach-O is Contents/MacOS/oso, and its
#       signature has the hardened runtime and no entitlements.
#   app-bundle.sh kind APP
#       Prints the kind of APP's signature: ad-hoc, local or developer-id.
#
# The identity's name is never printed: a Developer ID's holds the person's name and Team ID.
set -euo pipefail

id=io.github.wakamenod.oso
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
    local app=$1 bin=$2 version=$3 work=$4
    # CFBundleVersion takes only numbers and dots.
    [[ "$version" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] \
        || die "the crate version $version does not fit CFBundleVersion"
    [ ! -e "$app" ] && [ ! -L "$app" ] || die "$app is there already"
    [ -d "$work" ] || die "$work is not a directory"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$bin" "$app/Contents/MacOS/oso"
    chmod 755 "$app/Contents/MacOS/oso"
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

sign() {
    local app=$1 identity=$2 stamp said
    case "$3" in
        none) stamp=--timestamp=none ;;
        secure) stamp=--timestamp ;;
        *) die "the timestamp is none or secure" ;;
    esac
    # Extended attributes, such as Finder information, make codesign refuse the bundle.
    xattr -cr "$app"
    # What codesign says names the identity when it fails; that name is left out.
    said=$(codesign --force --sign "$identity" --identifier "$id" --options runtime "$stamp" \
        "$app" 2>&1) || die "codesign could not sign $app: ${said//"$identity"/the identity}"
    kind "$app"
}

check() {
    local app=$1 details file magic
    codesign --verify --strict "$app" 2>/dev/null || die "$app does not verify"
    # The one Mach-O is oso's: anything else would run unsigned by this, or unchecked.
    while IFS= read -r -d '' file; do
        magic=$(head -c 4 "$file" | xxd -p)
        case "$magic" in
            cffaedfe | cefaedfe | feedfacf | feedface | cafebabe | bebafeca)
                [ "$file" = "$app/Contents/MacOS/oso" ] || die "$app holds another Mach-O: $file" ;;
        esac
    done < <(find "$app" -type f -print0)
    details=$(codesign --display --verbose=1 "$app" 2>&1)
    grep -Eq '^CodeDirectory .* flags=0x[0-9a-f]+\([^)]*runtime' <<< "$details" \
        || die "the signature of $app has no hardened runtime"
    details=$(codesign --display --entitlements - "$app" 2>/dev/null) \
        || die "the entitlements of $app could not be read"
    [ -z "$details" ] || die "the signature of $app has entitlements"
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    needs:0) needs ;;
    assemble:4) assemble "$@" ;;
    sign:3) sign "$@" ;;
    check:1) check "$@" ;;
    kind:1) kind "$@" ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
