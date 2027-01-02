//! The editor that programs in a terminal start for the person, which is this oso (ADR 0394): `EDITOR`, its
//! value and when it is left alone.
//!
//! Must not depend on: `app`, or what the programs are. [`own`] looks at the disk, so it belongs on the
//! thread that starts a terminal.

use std::ffi::OsString;
use std::path::Path;

/// `EDITOR` for a terminal of `shell`, as [`variable`] gives it for this oso's program. Looks at
/// the disk, so not on the UI thread.
pub(crate) fn own(shell: &Path, env: &[String]) -> Result<Option<(String, OsString)>, String> {
    let program = std::env::current_exe()
        .ok()
        .filter(|program| program.is_file());
    let program = program.ok_or("EDITOR is not set: where oso's program is cannot be told")?;
    variable(shell, env, &program)
}

/// The variable that names the editor programs such as `git` start.
const EDITOR: &str = "EDITOR";

/// `EDITOR` for a terminal whose shell is `shell`: this oso, `program`, which then takes the files of
/// `git commit` and others (ADR 0394). `None` if the person passes one of their own on with `env`.
/// A startup file of theirs that sets one wins too, as it runs later; so would `VISUAL`, which
/// programs ask first and oso leaves alone.
///
/// # Errors
///
/// Why it is not set, for `*Messages*`.
fn variable(
    shell: &Path,
    env: &[String],
    program: &Path,
) -> Result<Option<(String, OsString)>, String> {
    if env.iter().any(|name| name == EDITOR || name == "VISUAL") {
        return Ok(None);
    }
    let path = program
        .to_str()
        .ok_or("EDITOR is not set: oso's own path is no text")?;
    // zsh takes vi's keys for its command line if the value holds "vi" anywhere.
    if shell.file_name().is_some_and(|name| name == "zsh") && path.contains("vi") {
        let why =
            "EDITOR is not set: oso's own path has \"vi\" in it, which would give zsh vi's keys";
        return Err(why.into());
    }
    Ok(Some((
        EDITOR.to_owned(),
        format!("{} --wait", quoted(path)).into(),
    )))
}

/// `path` as a shell reads it back as one word, in quotes only if it must be: not every program hands
/// its editor to a shell.
fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if path.chars().all(plain) {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn the_editor_is_this_oso_unless_the_person_passes_their_own_on() {
        let (zsh, bash) = (Path::new("/bin/zsh"), Path::new("/bin/bash"));
        let value = |shell, env: &[&str], program| {
            let env: Vec<String> = env.iter().map(|name| (*name).to_owned()).collect();
            let set = super::variable(shell, &env, Path::new(program))?;
            Ok::<_, String>(set.map(|(name, value)| {
                assert_eq!(name, "EDITOR");
                value.into_string().unwrap()
            }))
        };
        let oso = "/Applications/oso.app/Contents/MacOS/oso";
        let plain = Ok(Some(format!("{oso} --wait")));
        assert_eq!(value(zsh, &["LANG"], oso), plain);
        for own in ["EDITOR", "VISUAL"] {
            assert_eq!(value(zsh, &["LANG", own], oso), Ok(None));
        }
        let quoted = Ok(Some(r"'/a b/it'\''s/oso' --wait".to_owned()));
        assert_eq!(value(bash, &[], "/a b/it's/oso"), quoted);
        // zsh would read its own command line with vi's keys.
        assert!(value(zsh, &[], "/opt/vital/oso").is_err());
        let vital = Ok(Some("/opt/vital/oso --wait".to_owned()));
        assert_eq!(value(bash, &[], "/opt/vital/oso"), vital);
    }
}
