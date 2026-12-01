#!/usr/bin/env bash
# The Developer ID that `just install-devid` signs with (ADR 0205).
#
#   developer-id.sh pick
#       Reads what `security find-identity -v -p codesigning` printed on stdin and prints the
#       SHA-1 of its one "Developer ID Application" identity. Fails, saying why, when it lists
#       none or more than one. Other kinds of identity, such as "Apple Development" or
#       `oso local signing`, are left out.
#
# Only the SHA-1 is printed: the name holds the person's name and Team ID. The SHA-1 also
# tells two identities of the same name apart, which a renewed certificate leaves behind.
# It reads no keychain itself, so the tests give it sample text.
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}

pick() {
    local line found=() hash
    # `  1) <40 hex digits> "Developer ID Application: Name (TEAMID)"`. A SHA-1 listed twice
    # is one identity.
    while IFS= read -r line; do
        [[ "$line" =~ ^[[:space:]]*[0-9]+\)[[:space:]]+([0-9A-Fa-f]{40})[[:space:]]+\"Developer\ ID\ Application:\ [^\"]+\"[[:space:]]*$ ]] \
            || continue
        hash=$(tr '[:lower:]' '[:upper:]' <<< "${BASH_REMATCH[1]}")
        [[ " ${found[*]-} " == *" $hash "* ]] || found+=("$hash")
    done
    case ${#found[@]} in
        1) echo "${found[0]}" ;;
        0) die "no valid \"Developer ID Application\" identity in the keychain" ;;
        *)
            {
                echo "error: ${#found[@]} valid \"Developer ID Application\" identities in the keychain:"
                printf '  %s\n' "${found[@]}"
                echo "  Set OSO_SIGN_IDENTITY to the SHA-1 of the one to sign with;"
                echo "  \`security find-identity -v -p codesigning\` lists their names."
            } >&2
            exit 1 ;;
    esac
}

command=${1:-}
[ $# -gt 0 ] && shift
case "$command:$#" in
    pick:0) pick ;;
    *) die "usage: see the comment at the top of $0" ;;
esac
