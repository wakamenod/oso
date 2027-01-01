//! Perl's words, and what makes a name.
//!
//! Must not depend on: anything; it sees bytes.

/// The words of the language, in order.
pub(super) const KEYWORDS: [&[u8]; 47] = [
    b"ADJUST",
    b"AUTOLOAD",
    b"BEGIN",
    b"CHECK",
    b"DESTROY",
    b"END",
    b"INIT",
    b"UNITCHECK",
    b"and",
    b"catch",
    b"class",
    b"cmp",
    b"continue",
    b"default",
    b"defer",
    b"do",
    b"else",
    b"elsif",
    b"eq",
    b"eval",
    b"field",
    b"finally",
    b"for",
    b"foreach",
    b"ge",
    b"given",
    b"goto",
    b"gt",
    b"if",
    b"isa",
    b"last",
    b"le",
    b"local",
    b"lt",
    b"my",
    b"ne",
    b"next",
    b"no",
    b"not",
    b"or",
    b"our",
    b"package",
    b"redo",
    b"require",
    b"return",
    b"state",
    b"sub",
];
pub(super) const MORE_KEYWORDS: [&[u8]; 9] = [
    b"try",
    b"unless",
    b"until",
    b"use",
    b"wantarray",
    b"when",
    b"while",
    b"x",
    b"xor",
];

/// The built-in functions, in order.
pub(super) const BUILT_IN: [&[u8]; 175] = [
    b"abs",
    b"accept",
    b"alarm",
    b"atan2",
    b"bind",
    b"binmode",
    b"bless",
    b"caller",
    b"chdir",
    b"chmod",
    b"chomp",
    b"chop",
    b"chown",
    b"chr",
    b"chroot",
    b"close",
    b"closedir",
    b"connect",
    b"cos",
    b"crypt",
    b"dbmclose",
    b"dbmopen",
    b"defined",
    b"delete",
    b"die",
    b"dump",
    b"each",
    b"endgrent",
    b"endhostent",
    b"endpwent",
    b"eof",
    b"exec",
    b"exists",
    b"exit",
    b"exp",
    b"fc",
    b"fcntl",
    b"fileno",
    b"flock",
    b"fork",
    b"formline",
    b"getc",
    b"getgrent",
    b"getgrgid",
    b"getgrnam",
    b"gethostbyaddr",
    b"gethostbyname",
    b"getlogin",
    b"getpeername",
    b"getpgrp",
    b"getppid",
    b"getpriority",
    b"getprotobyname",
    b"getpwent",
    b"getpwnam",
    b"getpwuid",
    b"getservbyname",
    b"getsockname",
    b"getsockopt",
    b"glob",
    b"gmtime",
    b"grep",
    b"hex",
    b"import",
    b"index",
    b"int",
    b"ioctl",
    b"join",
    b"keys",
    b"kill",
    b"lc",
    b"lcfirst",
    b"length",
    b"link",
    b"listen",
    b"localtime",
    b"lock",
    b"log",
    b"lstat",
    b"map",
    b"mkdir",
    b"msgctl",
    b"msgget",
    b"msgrcv",
    b"msgsnd",
    b"oct",
    b"open",
    b"opendir",
    b"ord",
    b"pack",
    b"pipe",
    b"pop",
    b"pos",
    b"print",
    b"printf",
    b"prototype",
    b"push",
    b"quotemeta",
    b"rand",
    b"read",
    b"readdir",
    b"readline",
    b"readlink",
    b"readpipe",
    b"recv",
    b"ref",
    b"rename",
    b"reset",
    b"reverse",
    b"rewinddir",
    b"rindex",
    b"rmdir",
    b"say",
    b"scalar",
    b"seek",
    b"seekdir",
    b"select",
    b"semctl",
    b"semget",
    b"semop",
    b"send",
    b"setgrent",
    b"setpgrp",
    b"setpriority",
    b"setpwent",
    b"setsockopt",
    b"shift",
    b"shmctl",
    b"shmget",
    b"shmread",
    b"shmwrite",
    b"shutdown",
    b"sin",
    b"sleep",
    b"socket",
    b"socketpair",
    b"sort",
    b"splice",
    b"split",
    b"sprintf",
    b"sqrt",
    b"srand",
    b"stat",
    b"study",
    b"substr",
    b"symlink",
    b"syscall",
    b"sysopen",
    b"sysread",
    b"sysseek",
    b"system",
    b"syswrite",
    b"tell",
    b"telldir",
    b"tie",
    b"tied",
    b"time",
    b"times",
    b"truncate",
    b"uc",
    b"ucfirst",
    b"umask",
    b"undef",
    b"unimport",
    b"unlink",
    b"unpack",
    b"unshift",
    b"untie",
    b"utime",
    b"values",
    b"vec",
    b"wait",
    b"waitpid",
    b"warn",
    b"write",
];

/// Those that are a value by themselves: a `/` after one divides.
pub(super) const VALUES: [&[u8]; 9] = [
    b"fork",
    b"getppid",
    b"pop",
    b"pos",
    b"shift",
    b"time",
    b"times",
    b"wait",
    b"wantarray",
];

pub(super) fn in_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

pub(super) fn starts_name(byte: u8) -> bool {
    in_name(byte) && !byte.is_ascii_digit()
}

pub(super) fn run(text: &[u8], is: impl Fn(u8) -> bool) -> usize {
    (text.iter())
        .position(|&byte| !is(byte))
        .unwrap_or(text.len())
}

pub(super) fn blanks(text: &[u8]) -> usize {
    run(text, |byte| byte.is_ascii_whitespace())
}

/// How long the name `text` starts with is, with the packages it is in.
pub(super) fn name_len(text: &[u8]) -> usize {
    let mut at = 0;
    loop {
        at += run(&text[at..], in_name);
        let rest = &text[at..];
        if rest.starts_with(b"::") {
            at += 2;
        } else {
            return at;
        }
    }
}

pub(super) fn among(list: &[&[u8]], word: &[u8]) -> bool {
    list.binary_search(&word).is_ok()
}

#[cfg(test)]
mod tests {
    use super::{BUILT_IN, KEYWORDS, MORE_KEYWORDS};

    #[test]
    fn lists_are_in_order() {
        for list in [&KEYWORDS[..], &MORE_KEYWORDS, &BUILT_IN] {
            assert!(list.is_sorted(), "{list:?}");
        }
    }
}
