# Read by pre-commit.sh. Reads a Bash command on stdin and prints whether it
# runs `git commit`:
#   none       no commit
#   commit     a commit, in the working directory
#   elsewhere  a commit that may run in another checkout: `git -C`,
#              `--git-dir`, `--work-tree`, `env -C`, or a `cd`/`pushd` in the
#              same command
# It splits simple commands the way sh does, for quotes, backslashes,
# comments, heredoc bodies (data) and the separators ; & | ( ) and newline.
# A command other than git, echo or printf matches when its words hold `git`
# and later `commit`, since it may run them (`sudo git commit`).
# It does not parse nested code: on `$(`, backticks, `<(`, a shell, eval or
# xargs as the command, a `$` in the command word, `env -S`, or an unclosed
# quote or heredoc, it falls back to the loose match `git.*commit` over the
# whole text, so it fails closed. Tests: git-commit-test.sh.

{ text = text (NR > 1 ? "\n" : "") $0 }

END {
    n = length(text)
    nested = 0; cd_seen = 0; found = 0; away = 0
    nw = 0; word = ""; inword = 0
    nheredoc = 0; want_delim = 0
    i = 1
    while (i <= n) {
        c = substr(text, i, 1)
        nx = substr(text, i + 1, 1)
        if (c == "'") {
            j = index(substr(text, i + 1), "'")
            if (j == 0) { nested = 1; break }
            word = word substr(text, i + 1, j - 1); inword = 1
            i += j + 1
            continue
        }
        if (c == "\"") {
            i++; inword = 1; closed = 0
            while (i <= n) {
                d = substr(text, i, 1)
                if (d == "\"") { closed = 1; break }
                if (d == "\\") {
                    e = substr(text, i + 1, 1)
                    if (e == "$" || e == "`" || e == "\"" || e == "\\") { word = word e; i += 2; continue }
                    if (e == "\n") { i += 2; continue }
                }
                if (d == "`" || (d == "$" && substr(text, i + 1, 1) == "(")) nested = 1
                word = word d; i++
            }
            if (!closed) { nested = 1; break }
            i++
            continue
        }
        if (c == "\\") {
            if (nx != "\n") { word = word nx; inword = 1 }
            i += 2
            continue
        }
        if (c == "`" || (c == "$" && nx == "(") || ((c == "<" || c == ">") && nx == "(")) {
            nested = 1
        }
        if (c == "#" && !inword) {
            while (i <= n && substr(text, i, 1) != "\n") i++
            continue
        }
        if (c == "<" && nx == "<" && substr(text, i + 2, 1) == "<") {
            # A here-string: its word is data, like any argument.
            word = word "<<<"; inword = 1; i += 3
            continue
        }
        if (c == "<" && nx == "<") {
            end_word()
            dash = substr(text, i + 2, 1) == "-"
            want_delim = 1
            i += dash ? 3 : 2
            continue
        }
        if (c == "&" && (nx == ">" || word ~ /[<>]$/)) {
            # A redirection: `&>file`, `2>&1`.
            word = word c; inword = 1; i++
            continue
        }
        if (c == " " || c == "\t") { end_word(); i++; continue }
        if (c == ";" || c == "&" || c == "|" || c == "(" || c == ")") {
            end_word(); end_command(); i++
            continue
        }
        if (c == "\n") {
            end_word(); end_command(); i++
            # Heredoc bodies are data: skip each to its delimiter line.
            for (h = 1; h <= nheredoc; h++) {
                closed = 0
                while (i <= n) {
                    j = index(substr(text, i), "\n")
                    line = j ? substr(text, i, j - 1) : substr(text, i)
                    i = j ? i + j : n + 1
                    if (hdash[h]) sub(/^\t+/, "", line)
                    if (line == hdelim[h]) { closed = 1; break }
                }
                if (!closed) nested = 1
            }
            nheredoc = 0
            continue
        }
        word = word c; inword = 1; i++
    }
    end_word(); end_command()
    if (nheredoc > 0) nested = 1

    if (nested) {
        if (!found && text !~ /git.*commit/) { print "none"; exit 0 }
        away = away || cd_seen || text ~ /git[ \t\n]+-C[^;&|]*commit/
        print away ? "elsewhere" : "commit"
        exit 0
    }
    if (!found) { print "none"; exit 0 }
    print (away || cd_seen) ? "elsewhere" : "commit"
}

function end_word() {
    if (!inword) return
    if (want_delim) {
        nheredoc++; hdelim[nheredoc] = word; hdash[nheredoc] = dash
        want_delim = 0
    } else {
        w[++nw] = word
    }
    word = ""; inword = 0
}

function end_command(    g, gat, j, k, cmd, base, sub_away) {
    if (nw == 0) return
    k = 1
    # Skip what can come before the command word.
    while (k <= nw) {
        if (w[k] ~ /^[A-Za-z_][A-Za-z0-9_]*=/ || w[k] ~ /^(!|\{|if|then|do|else|elif|while|until|command|exec|nohup)$/) { k++; continue }
        if (w[k] ~ /^[0-9]*([<>]|>>|<>|>\||[<>]&)$/) { k += 2; continue }
        if (w[k] ~ /^[0-9]*[<>&]/) { k++; continue }
        if (w[k] == "time") {
            k++
            while (k <= nw && w[k] ~ /^-/) k++
            continue
        }
        if (w[k] == "env" || w[k] ~ /\/env$/) {
            k++
            while (k <= nw && w[k] ~ /^-/) {
                if (w[k] ~ /^(-S|--split-string)/ || w[k] ~ /^-[^-]*S/) nested = 1
                if (w[k] == "-C" || w[k] ~ /^--chdir/ || w[k] ~ /^-[^-]*C/) sub_away = 1
                if (w[k] == "-u" || w[k] == "-C" || w[k] == "--unset" || w[k] == "--chdir") k++
                k++
            }
            continue
        }
        if (w[k] == "nice") {
            k++
            while (k <= nw && w[k] ~ /^-/) { if (w[k] == "-n") k++; k++ }
            continue
        }
        if (w[k] == "timeout") {
            k++
            while (k <= nw && w[k] ~ /^-/) { if (w[k] == "-s" || w[k] == "-k") k++; k++ }
            k++
            continue
        }
        break
    }
    if (k <= nw) {
        cmd = w[k]
        base = cmd
        sub(/.*\//, "", base)
        if (cmd ~ /\$/ || base ~ /^(sh|bash|zsh|dash|ksh|fish|eval|xargs|source|\.)$/) nested = 1
        # An unknown command word (`$GIT commit`) may be git.
        if (cmd ~ /\$/) for (j = k + 1; j <= nw; j++) if (w[j] == "commit") found = 1
        if (base == "cd" || base == "pushd") cd_seen = 1
        if (base == "git") {
            k++
            while (k <= nw && w[k] ~ /^-/) {
                if (w[k] ~ /^(-C|--git-dir|--work-tree)/) sub_away = 1
                if (w[k] ~ /^(-C|-c|--git-dir|--work-tree|--namespace|--config-env|--super-prefix|--attr-source)$/) k++
                k++
            }
            if (k <= nw && w[k] == "commit") {
                found = 1
                if (sub_away) away = 1
            }
        } else if (base != "echo" && base != "printf") {
            # Another command may run its arguments (`sudo git commit`,
            # `caffeinate -i git commit`): a word `git` followed by a word
            # `commit` counts, and -C, --git-dir or --work-tree between them
            # counts as elsewhere.
            for (j = k + 1; j <= nw; j++) {
                g = w[j]
                sub(/.*\//, "", g)
                if (g == "git") gat = j
                if (gat && w[j] ~ /^(-C|--git-dir|--work-tree)/) sub_away = 1
                if (gat && w[j] == "commit") {
                    found = 1
                    if (sub_away) away = 1
                }
            }
        }
    }
    for (k = 1; k <= nw; k++) delete w[k]
    nw = 0
}
