# shellcheck shell=bash
# The dist settings file, read by dist-release.sh and dist-publish.sh (ADR 0267). Sourced by
# them, not run; it defines dist_env and nothing else.
#
# dist_env fills each dist setting that the environment leaves unset or empty from
# $XDG_CONFIG_HOME/oso/dist.env (when XDG_CONFIG_HOME is set and absolute, as oso's own config;
# else ~/.config/oso/dist.env), exports it, and prints where each one came from. A variable
# set in the environment wins. The file is parsed, never sourced: blank lines, `#` comments
# and KEY=VALUE lines, the value as written with no quotes and no spaces around it, a leading
# `~/` expanded. Only the keys of dist_env_keys are taken, each once. It must be a regular
# file of the user's, mode 600 or 644. Anything else stops the script with why.

dist_env_keys="OSO_DIST_HOST OSO_DIST_REPOSITORY OSO_CEF_TARBALLS OSO_DIST_SIGNING_KEY SSH_SK_PROVIDER"

dist_env() {
    local config file line n=0 key value owner mode k from said="" taken=" "
    local line_re='^([A-Z_]+)=([^"'"'"'[:space:]]|[^"'"'"'[:space:]][^"'"'"']*[^"'"'"'[:space:]])$'
    config=${XDG_CONFIG_HOME:-}
    [[ "$config" = /* ]] || config=$HOME/.config
    file=$config/oso/dist.env
    if [ -e "$file" ] || [ -L "$file" ]; then
        [ ! -L "$file" ] && [ -f "$file" ] || die "$file is a symlink or not a regular file"
        if [ "$(uname -s)" = Darwin ]; then
            read -r owner mode < <(stat -f '%u %Lp' "$file")
        else
            read -r owner mode < <(stat -c '%u %a' "$file")
        fi
        [ "$owner" = "$(id -u)" ] || die "$file is not yours"
        case $mode in
            600 | 644) ;;
            *) die "$file has mode $mode, not 600 or 644: chmod 600 '$file'" ;;
        esac
        while IFS= read -r line || [ -n "$line" ]; do
            n=$((n + 1))
            [[ "$line" =~ ^[[:space:]]*(#.*)?$ ]] && continue
            [[ "$line" =~ $line_re ]] \
                || die "$file, line $n: not KEY=VALUE (no quotes, no spaces around the value)"
            key=${BASH_REMATCH[1]} value=${BASH_REMATCH[2]}
            # The admin of the Mac mini's build, gone with it (ADR 0272).
            [ "$key" != OSO_DIST_ADMIN ] \
                || die "$file, line $n: OSO_DIST_ADMIN is no longer used (ADR 0272): remove the line"
            case " $dist_env_keys " in
                *" $key "*) ;;
                *) die "$file, line $n: $key is not one of $dist_env_keys" ;;
            esac
            case "$said" in *" $key "*) die "$file, line $n: $key is there twice" ;; esac
            said="$said $key "
            # shellcheck disable=SC2088 # a literal ~/ in the file, expanded here
            case $value in "~/"*) value=$HOME/${value#"~/"} ;; esac
            if [ -z "${!key:-}" ]; then
                export "$key=$value"
                taken="$taken$key "
            fi
        done < "$file"
    fi
    line="settings:"
    for k in $dist_env_keys; do
        case "$taken" in
            *" $k "*) from=$file ;;
            *) if [ -n "${!k:-}" ]; then from="environment"; else from="unset"; fi ;;
        esac
        line="$line $k ($from),"
    done
    echo "${line%,}"
}
