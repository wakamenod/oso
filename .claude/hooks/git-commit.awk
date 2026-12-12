# Read by pre-commit.sh. Reads a Bash command on stdin and prints whether it
# runs `git commit`:
#   none       no commit
#   commit     a commit of the index as it is: the only simple command, with
#              no option or path that commits more or less than the index
#   elsewhere  a commit that may run in another checkout: `git -C`,
#              `--git-dir`, `--work-tree`, `env -C`, or a `cd`/`pushd` in the
#              same command
#   mixed      a commit with other commands, or nested code that may commit:
#              an earlier command may stage what the hook did not see
#   widened    a commit that takes more or less than the index: -a, -i, -o,
#              -p, --interactive, --pathspec-from-file, a path, or a GIT_*
#              variable other than GIT_EDITOR, GIT_AUTHOR_* and
#              GIT_COMMITTER_* (GIT_INDEX_FILE, GIT_DIR, ...)
# ADR 0289: the hook checks the work tree before the command runs, so the
# commit must take exactly the index, which must equal the work tree.
# It splits simple commands the way sh does, for quotes, backslashes,
# comments, heredoc bodies (data) and the separators ; & | ( ) and newline.
# A command other than git, echo or printf matches when its words hold `git`
# and later `commit`, since it may run them (`sudo git commit`).
# It does not parse nested code: on `$(`, backticks, `<(`, a shell, eval or
# xargs as the command, a `$` in the command word, `env -S`, or an unclosed
# quote or heredoc, it falls back to the loose match `git.*commit` over the
# whole text, and a match is `mixed` or `elsewhere`, so it fails closed. One
# form is read as data: "$(cat <<'EOF' ... EOF)" inside double quotes, with a
# quoted delimiter, so nothing in its body expands. Tests: git-commit-test.sh.

{ text = text (NR > 1 ? "\n" : "") $0 }

END {
    n = length(text)
    nested = 0; cd_seen = 0; found = 0; away = 0; ncmd = 0; widened = 0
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
                if (d == "$" && substr(text, i + 1, 1) == "(" && cat_heredoc(i)) {
                    word = word ch_body; i = ch_end
                    continue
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
        print away ? "elsewhere" : "mixed"
        exit 0
    }
    if (!found) { print "none"; exit 0 }
    if (away || cd_seen) print "elsewhere"
    else if (ncmd > 1) print "mixed"
    else if (widened) print "widened"
    else print "commit"
}

# At text position p, "$(cat <<'DELIM'", lines, a line DELIM, then ")": sets
# ch_body to the lines and ch_end to the position after ")". The delimiter is
# quoted, so the body is data. Anything else returns 0.
function cat_heredoc(p,    s, head, delim, q, line, j, body) {
    s = substr(text, p)
    if (!match(s, /^\$\([ \t]*cat[ \t]+<<[ \t]*('[A-Za-z0-9_]+'|"[A-Za-z0-9_]+")[ \t]*\n/)) return 0
    head = substr(s, 1, RLENGTH)
    match(head, /('[A-Za-z0-9_]+'|"[A-Za-z0-9_]+")/)
    delim = substr(head, RSTART + 1, RLENGTH - 2)
    q = p + length(head)
    body = ""
    while (1) {
        if (q > n) return 0
        j = index(substr(text, q), "\n")
        line = j ? substr(text, q, j - 1) : substr(text, q)
        q = j ? q + j : n + 1
        if (line == delim) break
        body = body line "\n"
    }
    while (q <= n && substr(text, q, 1) ~ /[ \t\n]/) q++
    if (substr(text, q, 1) != ")") return 0
    ch_body = body
    ch_end = q + 1
    return 1
}

# Whether a shell given the words from k on runs a script file: an operand,
# and no -c, -s (in any option cluster), --command or here-string anywhere.
function shell_runs_file(k,    a, file) {
    file = 0
    for (; k <= nw; k++) {
        a = w[k]
        if (a ~ /^<<</ || a ~ /^[-+][A-Za-z]*[cs]/ || a ~ /^--command/) return 0
        if (a ~ /^[0-9]*([<>]|>>|<>|>\||[<>]&)$/) { k++; continue }
        if (a ~ /^[0-9]*[<>&]/) continue
        # Options that take the next word: -o, -O, --rcfile, --init-file.
        if (a ~ /^[-+][A-Za-z]*[oO]$/ || a ~ /^--(rcfile|init-file)$/) { k++; continue }
        if (a !~ /^[-+]/) file = 1
    }
    return file
}

# Whether name, an option's name without its dashes, is a prefix of one of the
# space-separated names in list: git takes a unique prefix of a long option.
function prefix_of(name, list,    names, m, t) {
    if (name == "") return 0
    m = split(list, names, " ")
    for (t = 1; t <= m; t++) if (substr(names[t], 1, length(name)) == name) return 1
    return 0
}

# Whether the words from k on, a commit's arguments, take more or less than
# the index: an option that stages or picks paths, or any path.
function commit_widens(k,    a, name, c, m) {
    while (k <= nw) {
        a = w[k]
        if (a ~ /^[0-9]*([<>]|>>|<>|>\||[<>]&)$/) { k += 2; continue }
        if (a ~ /^[0-9]*[<>&]/) { k++; continue }
        if (a == "--") return k < nw
        if (a ~ /^--/) {
            name = substr(a, 3)
            sub(/=.*/, "", name)
            if (prefix_of(name, "all include only patch interactive pathspec-from-file pathspec-file-nul")) return 1
            if (a !~ /=/ && prefix_of(name, "message file author date template reuse-message reedit-message fixup squash cleanup trailer")) k++
            k++
            continue
        }
        if (a ~ /^-./) {
            for (c = 2; c <= length(a); c++) {
                m = substr(a, c, 1)
                if (m ~ /[aiop]/) return 1
                # The rest of the word is the argument, or else the next word.
                if (m ~ /[mFcCt]/) { if (c == length(a)) k++; break }
                # An optional argument, only in the same word.
                if (m ~ /[Su]/) break
            }
            k++
            continue
        }
        # A path, or `-`.
        return 1
    }
    return 0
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

function end_command(    g, gat, j, k, cmd, base, sub_away, git_env) {
    if (nw == 0) return
    ncmd++
    k = 1
    # Skip what can come before the command word.
    while (k <= nw) {
        if (w[k] ~ /^GIT_[A-Za-z0-9_]*=/ && w[k] !~ /^GIT_(EDITOR|(AUTHOR|COMMITTER)_(NAME|EMAIL|DATE))=/) git_env = 1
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
        if (cmd ~ /\$/ || base ~ /^(eval|xargs|source|\.)$/) nested = 1
        # A shell that runs a script file is as opaque as any other program;
        # one that runs code from -c, stdin or a here-string is nested code.
        if (base ~ /^(sh|bash|zsh|dash|ksh|fish)$/ && !shell_runs_file(k + 1)) nested = 1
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
                found++
                if (sub_away) away = 1
                if (git_env || commit_widens(k + 1)) widened = 1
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
                    found++
                    if (sub_away) away = 1
                    if (git_env || commit_widens(j + 1)) widened = 1
                }
            }
        }
    }
    for (k = 1; k <= nw; k++) delete w[k]
    nw = 0
}
