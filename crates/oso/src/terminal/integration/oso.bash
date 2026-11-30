# oso's shell integration for bash (ADR 0120, step 6; ADR 0203, step 2b). In an oso terminal it
# marks each prompt and each command with OSC 133, for copy mode's moves between prompts, and
# says the working directory with OSC 7 at each prompt. Load it last in ~/.bashrc, after a
# prompt theme such as starship, whose prompt it marks:
#
#     [[ $TERM_PROGRAM == oso ]] && eval "$(oso shell-integration bash)"
#
# Loading it runs nothing but its definitions, and it leaves other terminals alone.

# The marks. `P` starts a prompt without the fresh line `A` may make, so a prompt the line
# editor draws again stays marked; `A` goes once, before the prompt, from the prompt command.
__oso_start='\[\e]133;P;k=i\a\]'
__oso_more='\[\e]133;P;k=s\a\]'
__oso_input='\[\e]133;B\a\]'

# OSC 7: `file://`, this host and the directory, every byte but a URI's plain ones escaped.
__oso_directory() {
    local LC_ALL=C path=$PWD escaped='' char i
    for ((i = 0; i < ${#path}; i++)); do
        char=${path:i:1}
        case $char in
            [A-Za-z0-9/._~-]) escaped+=$char ;;
            *) printf -v char '%%%02X' "'$char" && escaped+=$char ;;
        esac
    done
    printf '\e]7;file://%s%s\a' "${HOSTNAME-}" "$escaped"
}

# Sets `$?` to $1 for what runs next.
__oso_status_was() { return "${1:-0}"; }

# The prompt command: the last command's end and its status; the prompt commands there were
# before, each with that status; the directory; the prompt marked again, as a theme such as
# starship makes it anew each time; then `A`.
__oso_prompt() {
    local status=$? hook
    if [[ -n ${__oso_ran-} ]]; then
        printf '\e]133;D;%s\a' "$status"
    fi
    # With no PS0 to say a command ran, every prompt but the first ends one.
    __oso_ran=${__oso_no_ps0-}
    for hook in "${__oso_hooks[@]}"; do
        __oso_status_was "$status"
        eval "$hook"
    done
    __oso_directory
    PS1=${PS1//"$__oso_start"/}
    PS1=${PS1//"$__oso_more"/}
    PS1=${PS1//"$__oso_input"/}
    # Each line after the first goes on the prompt.
    PS1=$__oso_start${PS1//$'\n'/$'\n'$__oso_more}$__oso_input
    PS2=${PS2-}
    PS2=${PS2//"$__oso_more"/}
    PS2=${PS2//"$__oso_input"/}
    PS2=$__oso_more$PS2$__oso_input
    printf '\e]133;A\a'
    __oso_status_was "$status"
}

# Takes over the prompt command, keeping the ones there were, a string or bash 5.1's array, and
# marks `C` from PS0 once a command line is read and before it runs (bash 4.4 and later; an
# older bash marks no `C`, and ends a command at every prompt). PS0's arithmetic notes that a
# command ran, for the next `D`.
__oso_integrate() {
    local hook
    __oso_integration=1
    __oso_hooks=()
    for hook in "${PROMPT_COMMAND[@]}"; do
        [[ -n $hook ]] && __oso_hooks+=("$hook")
    done
    unset PROMPT_COMMAND
    PROMPT_COMMAND=__oso_prompt
    if ((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4))); then
        PS0=${PS0-}'${__oso_ran:$((__oso_ran=1,0)):0}\e]133;C\a'
    else
        __oso_no_ps0=1
    fi
}

if [[ $- == *i* && ${TERM_PROGRAM-} == oso && -z ${__oso_integration-} ]]; then
    __oso_integrate
fi
