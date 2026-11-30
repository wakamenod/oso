//! `oso shell-integration <shell>` (ADR 0120, step 6; ADR 0203, step 2b): prints oso's shell
//! integration script for bash, zsh or fish, which the person loads from their shell's startup
//! file in an oso terminal. A script marks each prompt and each command with OSC 133, which copy
//! mode moves between, and says the working directory with OSC 7. oso writes no startup file
//! and injects nothing into a shell's start. The scripts are built into the binary: printing
//! one reads no file and starts no process.
//!
//! Must not depend on: `app`, `config` or the terminal's thread; nothing here opens a window.

use std::io::{self, Write};

/// The subcommand's name.
const NAME: &str = "shell-integration";

const USAGE: &str = "usage: oso shell-integration bash|zsh|fish";

/// Each shell's script.
const BASH: &str = include_str!("integration/oso.bash");
const ZSH: &str = include_str!("integration/oso.zsh");
const FISH: &str = include_str!("integration/oso.fish");

/// Prints the script `oso shell-integration` asks for, when oso was started as that: its exit
/// status, 0, or 2 with the usage for another shell or none.
pub(crate) fn main_if_requested() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != NAME) {
        return None;
    }
    let rest: Vec<_> = args.collect();
    let shell = match rest.as_slice() {
        [shell] => shell.to_str(),
        _ => None,
    };
    Some(run(
        shell,
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    ))
}

/// Writes `shell`'s script to `out`, or the usage to `errors`.
fn run(shell: Option<&str>, out: &mut impl Write, errors: &mut impl Write) -> i32 {
    match shell.and_then(script) {
        Some(text) => match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
            Ok(()) => 0,
            Err(_) => 1,
        },
        None => {
            let _ = writeln!(errors, "{USAGE}");
            2
        }
    }
}

/// The script for `shell`, by its name.
fn script(shell: &str) -> Option<&'static str> {
    match shell {
        "bash" => Some(BASH),
        "zsh" => Some(ZSH),
        "fish" => Some(FISH),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{BASH, FISH, ZSH, run};

    fn ran(shell: Option<&str>) -> (i32, String, String) {
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        let status = run(shell, &mut out, &mut errors);
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (status, text(out), text(errors))
    }

    #[test]
    fn each_shell_gets_its_script_and_anything_else_the_usage() {
        assert_eq!(ran(Some("bash")), (0, BASH.to_owned(), String::new()));
        assert_eq!(ran(Some("zsh")).1, ZSH);
        assert_eq!(ran(Some("fish")).1, FISH);
        for other in [Some("sh"), Some("BASH"), None] {
            let (status, out, errors) = ran(other);
            assert_eq!((status, out.as_str()), (2, ""), "{other:?}");
            assert!(errors.starts_with("usage: oso shell-integration"));
        }
    }

    /// Each script acts only in an oso terminal, and marks prompts, commands and the directory.
    #[test]
    fn each_script_acts_only_in_oso_and_marks_what_copy_mode_reads() {
        for script in [BASH, ZSH, FISH] {
            assert!(script.contains("TERM_PROGRAM"), "{script}");
            assert!(script.contains("133;P;k=i") && script.contains("133;B"));
            assert!(script.contains("133;A") && script.contains("133;C"));
            assert!(script.contains("133;D;"));
            assert!(script.contains("]7;file://"));
        }
    }
}
