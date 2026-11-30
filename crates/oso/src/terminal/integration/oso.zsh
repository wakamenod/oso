# oso's shell integration for zsh (ADR 0120, step 6; ADR 0203, step 2b). In an oso terminal it
# marks each prompt and each command with OSC 133, for copy mode's moves between prompts, and
# says the working directory with OSC 7 at each prompt. Load it last in ~/.zshrc, after a
# prompt theme such as starship, whose prompt it marks:
#
#     [[ $TERM_PROGRAM == oso ]] && eval "$(oso shell-integration zsh)"
#
# Loading it runs nothing but its definitions, and it leaves other terminals alone.

# The marks: `P` starts a prompt without the fresh line `A` may make, so a prompt the line
# editor draws again stays marked; `A` goes once, before the prompt, from `precmd`.
__oso_start=$'%{\e]133;P;k=i\a%}'
__oso_input=$'%{\e]133;B\a%}'

# OSC 7: `file://`, this host and the directory, every byte but a URI's plain ones escaped.
__oso_directory() {
    emulate -L zsh
    setopt no_multibyte
    local escaped='' char i
    for ((i = 1; i <= ${#PWD}; i++)); do
        char=${PWD[i]}
        case $char in
            [A-Za-z0-9/._~-]) escaped+=$char ;;
            *) escaped+=$(printf '%%%02X' "'$char") ;;
        esac
    done
    printf '\e]7;file://%s%s\a' "$HOST" "$escaped"
}

# First of the `precmd` functions: the last command's end and its status.
__oso_ended() {
    local exit_status=$?
    if (( ${__oso_ran:-0} )); then
        printf '\e]133;D;%s\a' "$exit_status"
    fi
    __oso_ran=0
    return $exit_status
}

# Last of them: the directory, the prompt marked again, as a theme may make it anew, then `A`.
__oso_prompt() {
    local exit_status=$?
    __oso_directory
    PROMPT=${PROMPT//$__oso_start/}
    PROMPT=${PROMPT//$__oso_input/}
    PROMPT=$__oso_start$PROMPT$__oso_input
    printf '\e]133;A\a'
    return $exit_status
}

# Once a command line is read and before it runs: `C`.
__oso_started() {
    __oso_ran=1
    printf '\e]133;C\a'
}

__oso_integrate() {
    __oso_integration=1
    precmd_functions=(__oso_ended ${precmd_functions:#__oso_*} __oso_prompt)
    preexec_functions=(${preexec_functions:#__oso_*} __oso_started)
}

if [[ -o interactive && ${TERM_PROGRAM-} == oso && -z ${__oso_integration-} ]]; then
    __oso_integrate
fi
