# oso's shell integration for fish (ADR 0120, step 6; ADR 0203, step 2b). In an oso terminal it
# says the working directory with OSC 7 at each prompt, and before fish 4, which marks its
# prompts itself, it marks each prompt and each command with OSC 133, for copy mode's moves
# between prompts. Load it last in ~/.config/fish/config.fish, after a prompt theme such as
# starship, whose prompt it marks:
#
#     test "$TERM_PROGRAM" = oso; and oso shell-integration fish | source
#
# Loading it runs nothing but its definitions, and it leaves other terminals alone.

if status is-interactive; and test "$TERM_PROGRAM" = oso; and not set -q __oso_integration
    set -g __oso_integration 1

    # OSC 7: `file://`, this host and the directory, every byte but a URI's plain ones escaped.
    function __oso_directory --on-event fish_prompt
        set -l escaped (string escape --style=url -- $PWD | string replace -a '%2F' /)
        printf '\e]7;file://%s%s\a' (hostname) $escaped
    end

    if string match -qr '^[0-3]\.' -- $version
        # The last command's end and its status, then `A`, before each prompt.
        function __oso_ended --on-event fish_prompt
            set -l exit_status $status
            if set -q __oso_ran
                printf '\e]133;D;%s\a' $exit_status
                set -e __oso_ran
            end
            printf '\e]133;A\a'
        end

        # Once a command line is read and before it runs: `C`.
        function __oso_started --on-event fish_preexec
            set -g __oso_ran 1
            printf '\e]133;C\a'
        end

        # The prompt between `P` and `B`, around the theme's own.
        functions --copy fish_prompt __oso_theme_prompt
        function fish_prompt
            printf '\e]133;P;k=i\a'
            __oso_theme_prompt
            printf '\e]133;B\a'
        end
    end
end
