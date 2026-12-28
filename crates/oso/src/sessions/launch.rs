//! How a hosted session's `claude` starts (ADR 0121, Q22), and a space's naming run (ADR 0159):
//! as the person's login shell would run it, so that their `PATH`, version managers and
//! proxies apply; which `claude`; and which variables it takes. `opencode` is found and started
//! by the same rules (ADR 0341), with `[sessions] opencode`.
//!
//! Must not depend on: `app` or the UI thread; finding the program ([`launch()`]) may look on
//! `PATH`, which stats files, so it runs on the session's start thread, or the naming run's.
//!
//! - For `sh`, `bash`, `zsh`, `dash` and `ksh`, by the shell's file name, the program is
//!   `SHELL -l -c SCRIPT PROJECT CLAUDE ARGS…`. The arguments are positional parameters, never
//!   text inside the script, so nothing in a name or a brief is parsed by the shell.
//! - [`SCRIPT`] runs `[sessions] claude` as given. Else it looks for `claude` on the `PATH` the
//!   login shell set, as oso's own look does: only in absolute entries, and in none inside the
//!   session's directory or its project.
//! - For any other shell (`fish`, `nu`), `claude` runs directly, with the environment the
//!   terminal gives: `[sessions] claude`, else `claude` on oso's own `PATH`, else the person is
//!   told to set `[sessions] claude`.

use std::ffi::OsString;
use std::path::Path;

use oso_platform::process::Executable;

/// The shells that run [`SCRIPT`] as POSIX has it, by file name.
const POSIX_SHELLS: [&str; 5] = ["sh", "bash", "zsh", "dash", "ksh"];

/// The script a POSIX login shell runs: its first operand as the project, `-` for none, its
/// second as the program, the rest as its arguments, each as given. A program that is not an
/// absolute path is looked for on `PATH`, in its absolute entries outside the directory the
/// session runs in and outside the project, each compared by the directory it is with links
/// resolved; if none has it, the script says so and ends with 127.
pub const SCRIPT: &str = r#"o=$0; c=$1; shift
case $c in /*) exec "$c" "$@";; esac
here=$(pwd -P)
top=
case $o in /*) top=$(cd "$o" 2>/dev/null && pwd -P) || top=$o;; esac
p=$PATH:
while [ -n "$p" ]; do
  d=${p%%:*}; p=${p#*:}
  case $d in /*) ;; *) continue ;; esac
  r=$(cd "$d" 2>/dev/null && pwd -P) || continue
  case $r in "$here"|"$here"/*) continue ;; esac
  if [ -n "$top" ]; then case $r in "$top"|"$top"/*) continue ;; esac; fi
  if [ -f "$r/$c" ] && [ -x "$r/$c" ]; then exec "$r/$c" "$@"; fi
done
printf 'oso: no %s on an absolute PATH entry outside this directory and its project; set [sessions] %s\n' "$c" "$c" >&2
exit 127"#;

/// What a POSIX login shell runs before [`SCRIPT`] for opencode: oso's end of its flags (ADR 0341), behind
/// what the person has. Here and not in the environment alone, as the shell's profile may set them. Where the
/// profile made them read-only, some shells would go on without it, so it is tried first, and nothing starts.
const FLAGS_SCRIPT: &str = r#"(export OPENCODE_FLAGS=) 2>/dev/null || {
  printf 'oso: the login shell keeps OPENCODE_FLAGS from being set, and oso starts opencode only with -machines in it\n' >&2
  exit 126
}
export OPENCODE_FLAGS="${OPENCODE_FLAGS-},-machines"
"#;

/// The program's name when the login shell finds it on its own `PATH`, which is also the name of
/// its setting in `[sessions]`.
const CLAUDE: &str = "claude";

/// opencode's, as [`CLAUDE`].
const OPENCODE: &str = "opencode";

/// Where oso's sockets are on Linux (`oso-platform::control`): a session's `oso mcp` needs it
/// to find the channel, and a terminal does not pass it on.
const CONTROL_VARIABLE: &str = "XDG_RUNTIME_DIR";

/// `[sessions] claude`, if set, as the executable it names.
///
/// # Errors
///
/// It names no executable file.
pub fn configured(claude: Option<&Path>) -> Result<Option<Executable>, String> {
    configured_as(CLAUDE, claude)
}

/// `[sessions] opencode`, as [`configured`] reads `claude`.
///
/// # Errors
///
/// It names no executable file.
pub fn configured_opencode(opencode: Option<&Path>) -> Result<Option<Executable>, String> {
    configured_as(OPENCODE, opencode)
}

/// `[sessions] NAME`, if set, as the executable it names.
fn configured_as(name: &str, path: Option<&Path>) -> Result<Option<Executable>, String> {
    path.map(|path| {
        Executable::absolute(path)
            .map_err(|_| format!("[sessions] {name} is not an executable file"))
    })
    .transpose()
}

/// The names a run of `claude` takes from oso's environment: a terminal's, `[sessions] env`'s,
/// and `CLAUDE_CONFIG_DIR`, so that its login and registry are the person's, as oso reads them.
/// A space's naming takes these alone (ADR 0159).
pub fn claude_inherit(terminal: &[String], sessions: &[String]) -> Vec<String> {
    let mut names = crate::terminal::shell::inherit(terminal);
    for name in (sessions.iter().map(String::as_str)).chain([super::registry::CONFIG_VARIABLE]) {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// The names a session's terminal passes on: [`claude_inherit`]'s, and [`CONTROL_VARIABLE`],
/// so that its bridge reaches this oso.
pub fn inherit(terminal: &[String], sessions: &[String]) -> Vec<String> {
    let mut names = claude_inherit(terminal, sessions);
    if !names.iter().any(|known| known == CONTROL_VARIABLE) {
        names.push(CONTROL_VARIABLE.to_owned());
    }
    names
}

/// The names an `opencode acp` takes from oso's environment (ADR 0341): a session's, but for
/// Claude Code's directory, and for `set`, the names oso gives values of its own.
pub fn opencode_inherit(terminal: &[String], sessions: &[String], set: &[&str]) -> Vec<String> {
    let mut names = inherit(terminal, sessions);
    names.retain(|name| {
        let claude = name == super::registry::CONFIG_VARIABLE && !sessions.contains(name);
        !claude && !set.contains(&name.as_str())
    });
    names
}

/// What starts a session: a program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: Executable,
    pub args: Vec<OsString>,
}

/// Why a session cannot start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchError {
    /// The shell is not one that runs [`SCRIPT`], and the program of this name is neither
    /// configured nor on oso's `PATH`.
    NotFound(&'static str),
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(name) => write!(
                f,
                "{name} is not on oso's PATH; set [sessions] {name} to its absolute path"
            ),
        }
    }
}

/// Whether `shell` runs [`SCRIPT`] as POSIX has it, by its file name.
pub fn is_posix(shell: &Path) -> bool {
    shell
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| POSIX_SHELLS.contains(&name))
}

/// What starts `claude` with `args` in a terminal whose shell is `shell`. `claude` is
/// `[sessions] claude`, if set; `project` is left out of the `PATH` searched.
pub fn launch(
    shell: &Executable,
    claude: Option<&Executable>,
    args: Vec<OsString>,
    project: Option<&Path>,
) -> Result<Launch, LaunchError> {
    launch_as(CLAUDE, shell, claude, args, project)
}

/// What starts `opencode` with `args`, as [`launch()`] does `claude`.
pub fn launch_opencode(
    shell: &Executable,
    opencode: Option<&Executable>,
    args: Vec<OsString>,
    project: Option<&Path>,
) -> Result<Launch, LaunchError> {
    launch_as(OPENCODE, shell, opencode, args, project)
}

/// [`launch()`] of the program `name`: `configured`, if set, else the one of that name found.
fn launch_as(
    name: &'static str,
    shell: &Executable,
    configured: Option<&Executable>,
    args: Vec<OsString>,
    project: Option<&Path>,
) -> Result<Launch, LaunchError> {
    if is_posix(shell.path()) {
        let program = configured.map_or_else(|| OsString::from(name), |c| c.path().into());
        // Not absolute, so the script leaves out no project.
        let project = project.map_or_else(|| OsString::from("-"), |p| p.into());
        let script = if name == OPENCODE {
            format!("{FLAGS_SCRIPT}{SCRIPT}")
        } else {
            SCRIPT.to_owned()
        };
        let mut wrapped: Vec<OsString> =
            vec!["-l".into(), "-c".into(), script.into(), project, program];
        wrapped.extend(args);
        return Ok(Launch {
            program: shell.clone(),
            args: wrapped,
        });
    }
    let program = match configured {
        Some(configured) => configured.clone(),
        None => Executable::from_path(name, project).map_err(|_| LaunchError::NotFound(name))?,
    };
    Ok(Launch { program, args })
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use oso_platform::process::{self, Executable, Sink, Source, Spawn};

    use super::{
        LaunchError, SCRIPT, configured_opencode, is_posix, launch, launch_opencode,
        opencode_inherit,
    };

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "oso-launch-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A fake `claude` that writes each argument it got, NUL after each, to `$OUT`.
    fn fake_claude(dir: &Path) -> Executable {
        let path = dir.join("claude");
        crate::loopback::script::write(
            &path,
            "#!/bin/sh\nfor a; do printf '%s\\0' \"$a\"; done > \"$OUT\"\n",
        );
        Executable::absolute(path).unwrap()
    }

    /// Arguments a shell must not parse: substitutions, separators, quotes, a line break, an
    /// option's shape and bytes that are not UTF-8.
    fn hostile() -> Vec<OsString> {
        let mut args: Vec<OsString> = [
            "--name=$(touch pwned)",
            "`touch pwned`",
            "; touch pwned",
            "a\nb",
            "it's \"quoted\"",
            "-l",
            "",
            "$0 $@ $HOME",
        ]
        .map(OsString::from)
        .to_vec();
        args.push(OsString::from_vec(b"\xff\xfe".to_vec()));
        args
    }

    fn run(launch: &super::Launch, scratch: &Scratch) -> Vec<OsString> {
        assert!(status(launch, scratch), "{launch:?}");
        read_out(scratch)
    }

    /// Whether the launch ran and ended with 0.
    fn status(launch: &super::Launch, scratch: &Scratch) -> bool {
        status_in(launch, scratch, &scratch.0)
    }

    /// Whether the launch ran in `cwd` and ended with 0.
    fn status_in(launch: &super::Launch, scratch: &Scratch, cwd: &Path) -> bool {
        let out = scratch.0.join("out");
        let home = scratch.0.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let set = [
            ("OUT", out.as_os_str()),
            // The login shell reads this home's profile, which is empty.
            ("HOME", home.as_os_str()),
        ];
        let mut child = process::spawn(&Spawn {
            executable: &launch.program,
            args: &launch.args,
            cwd: Some(cwd),
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &set,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        child.wait().unwrap().success()
    }

    /// What the fake wrote of its arguments.
    fn read_out(scratch: &Scratch) -> Vec<OsString> {
        std::fs::read(scratch.0.join("out"))
            .unwrap()
            .split(|&b| b == 0)
            // Each argument ends with a NUL, so the last piece is empty.
            .map(|arg| OsStr::from_bytes(arg).to_owned())
            .collect::<Vec<_>>()
            .split_last()
            .map(|(_, args)| args.to_vec())
            .unwrap_or_default()
    }

    #[test]
    fn posix_shells_by_name() {
        for shell in [
            "/bin/sh",
            "/bin/bash",
            "/usr/bin/zsh",
            "/bin/dash",
            "/bin/ksh",
        ] {
            assert!(is_posix(Path::new(shell)), "{shell}");
        }
        for shell in ["/usr/bin/fish", "/opt/nu", "/bin/zsh5", "/bin/tcsh"] {
            assert!(!is_posix(Path::new(shell)), "{shell}");
        }
    }

    #[test]
    fn every_installed_posix_shell_passes_the_arguments_intact() {
        let mut ran = 0;
        // One for every shell: macOS checks a new executable at its first start, which a loaded
        // machine can take seconds over.
        let fake = Scratch::new("intact-claude");
        let claude = fake_claude(&fake.0);
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash", "/bin/ksh"] {
            let Ok(shell) = Executable::absolute(shell) else {
                continue;
            };
            let scratch = Scratch::new(shell.path().file_name().unwrap().to_str().unwrap());
            let launch = launch(&shell, Some(&claude), hostile(), None).unwrap();
            assert_eq!(launch.program, shell);
            assert_eq!(launch.args[..3], ["-l", "-c", SCRIPT].map(OsString::from));
            assert_eq!(
                run(&launch, &scratch),
                hostile(),
                "{}",
                shell.path().display()
            );
            assert!(!scratch.0.join("pwned").exists());
            ran += 1;
        }
        assert!(ran > 0, "no POSIX shell found");
    }

    /// A login profile, for each shell, that sets `PATH` to `path`.
    fn profile(home: &Path, path: &str) {
        std::fs::create_dir_all(home).unwrap();
        for file in [".profile", ".bash_profile", ".zprofile"] {
            std::fs::write(home.join(file), format!("PATH='{path}'\nexport PATH\n")).unwrap();
        }
    }

    #[test]
    fn a_bare_claude_is_found_only_on_absolute_path_entries_outside_the_session() {
        let mut ran = 0;
        // One for every shell, as macOS checks a new executable at its first start.
        let elsewhere = Scratch::new("bare-elsewhere");
        let _ = fake_claude(&elsewhere.0);
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash", "/bin/ksh"] {
            let Ok(shell) = Executable::absolute(shell) else {
                continue;
            };
            let name = shell.path().file_name().unwrap().to_str().unwrap();
            let session = Scratch::new(&format!("bare-{name}"));
            // The session's own `claude`, which must never run.
            let bin = session.0.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(
                bin.join("claude"),
                "#!/bin/sh\n/usr/bin/touch \"$OUT.pwned\"\n",
            )
            .unwrap();
            std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755))
                .unwrap();
            let launch = launch(&shell, None, hostile(), None).unwrap();
            let home = session.0.join("home");
            let path = format!("bin:{}:{}", bin.display(), elsewhere.0.display());
            profile(&home, &path);
            assert_eq!(run(&launch, &session), hostile(), "{name}");
            // With no other, nothing runs.
            profile(&home, &format!("bin:{}", bin.display()));
            assert!(!status(&launch, &session), "{name}");
            assert!(!session.0.join("out.pwned").exists(), "{name}");
            ran += 1;
        }
        assert!(ran > 0, "no POSIX shell found");
    }

    #[test]
    fn a_bare_claude_is_never_found_inside_the_project() {
        let mut ran = 0;
        // One for every shell, as macOS checks a new executable at its first start.
        let elsewhere = Scratch::new("project-elsewhere");
        let _ = fake_claude(&elsewhere.0);
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash", "/bin/ksh"] {
            let Ok(shell) = Executable::absolute(shell) else {
                continue;
            };
            let name = shell.path().file_name().unwrap().to_str().unwrap();
            let project = Scratch::new(&format!("project-{name}"));
            // The session runs below the project, whose own `claude` must never run.
            let session = project.0.join("sub").join("dir");
            std::fs::create_dir_all(&session).unwrap();
            let bin = project.0.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(
                bin.join("claude"),
                "#!/bin/sh\n/usr/bin/touch \"$OUT.pwned\"\n",
            )
            .unwrap();
            std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755))
                .unwrap();
            let launch = launch(&shell, None, hostile(), Some(&project.0)).unwrap();
            let home = project.0.join("home");
            profile(
                &home,
                &format!("{}:{}", bin.display(), elsewhere.0.display()),
            );
            assert!(status_in(&launch, &project, &session), "{name}");
            assert_eq!(read_out(&project), hostile(), "{name}");
            // With no other, nothing runs.
            profile(&home, &bin.display().to_string());
            assert!(!status_in(&launch, &project, &session), "{name}");
            assert!(!project.0.join("out.pwned").exists(), "{name}");
            ran += 1;
        }
        assert!(ran > 0, "no POSIX shell found");
    }

    #[test]
    fn another_shell_runs_claude_directly() {
        let scratch = Scratch::new("fish");
        let claude = fake_claude(&scratch.0);
        let fish = scratch.0.join("fish");
        std::fs::write(&fish, "#!/bin/sh\nexit 9\n").unwrap();
        std::fs::set_permissions(&fish, std::fs::Permissions::from_mode(0o755)).unwrap();
        let fish = Executable::absolute(fish).unwrap();
        let launch = launch(&fish, Some(&claude), hostile(), None).unwrap();
        assert_eq!(launch.program, claude);
        assert_eq!(run(&launch, &scratch), hostile());
    }

    #[test]
    fn without_a_posix_shell_claude_must_be_found() {
        let scratch = Scratch::new("nu");
        let nu = scratch.0.join("nu");
        std::fs::write(&nu, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&nu, std::fs::Permissions::from_mode(0o755)).unwrap();
        let nu = Executable::absolute(nu).unwrap();
        // Looked for on oso's PATH, leaving out this directory as the project: found or not,
        // never a `claude` of the project's.
        let project = scratch.0.clone();
        let _ = fake_claude(&scratch.0);
        match launch(&nu, None, Vec::new(), Some(&project)) {
            Ok(launch) => assert!(!launch.program.path().starts_with(&project)),
            Err(e) => assert!(e.to_string().contains("[sessions] claude")),
        }
    }

    /// `opencode` is found by the rules `claude` is, and what is said names it (ADR 0341).
    #[test]
    fn opencode_is_found_outside_the_project_and_named_when_it_is_not() {
        let elsewhere = Scratch::new("opencode-elsewhere");
        let real = elsewhere.0.join("opencode");
        std::fs::rename(fake_claude(&elsewhere.0).path(), &real).unwrap();
        let project = Scratch::new("opencode-project");
        let bin = project.0.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(
            bin.join("opencode"),
            "#!/bin/sh\n/usr/bin/touch \"$OUT.pwned\"\n",
        )
        .unwrap();
        std::fs::set_permissions(bin.join("opencode"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let sh = Executable::absolute("/bin/sh").unwrap();
        let args = vec![OsString::from("acp")];
        let launch = launch_opencode(&sh, None, args.clone(), Some(&project.0)).unwrap();
        let home = project.0.join("home");
        let path = format!("{}:{}", bin.display(), elsewhere.0.display());
        profile(&home, &path);
        assert_eq!(run(&launch, &project), args);
        // With no other, nothing runs.
        profile(&home, &bin.display().to_string());
        assert!(!status(&launch, &project));
        assert!(!project.0.join("out.pwned").exists());

        assert_eq!(
            LaunchError::NotFound("opencode").to_string(),
            "opencode is not on oso's PATH; set [sessions] opencode to its absolute path"
        );
        assert_eq!(
            configured_opencode(Some(&project.0.join("none"))),
            Err("[sessions] opencode is not an executable file".to_owned())
        );
        let named = configured_opencode(Some(&real)).unwrap();
        let launch = launch_opencode(&sh, named.as_ref(), args, None).unwrap();
        assert_eq!(launch.args[4], real.as_os_str());
    }

    /// A login profile, for each shell, of these lines.
    fn profile_of(home: &Path, lines: &str) {
        std::fs::create_dir_all(home).unwrap();
        for file in [".profile", ".bash_profile", ".zprofile"] {
            std::fs::write(home.join(file), lines).unwrap();
        }
    }

    /// opencode's flags end with `-machines` whatever a login shell's profile makes of them, and nothing
    /// starts where they cannot be set (ADR 0341).
    #[test]
    fn opencode_has_no_machines_after_any_profile() {
        let fake = Scratch::new("flags-opencode");
        let path = fake.0.join("opencode");
        let text = "#!/bin/sh\nprintf '%s\\0' \"$OPENCODE_FLAGS\" > \"$OUT\"\n";
        crate::loopback::script::write(&path, text);
        let opencode = Executable::absolute(path).unwrap();
        let mut ran = 0;
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash", "/bin/ksh"] {
            let Ok(shell) = Executable::absolute(shell) else {
                continue;
            };
            let scratch = Scratch::new("flags");
            let home = scratch.0.join("home");
            let launch = launch_opencode(&shell, Some(&opencode), Vec::new(), None).unwrap();
            for (profile, given) in [
                ("", ",-machines"),
                ("export OPENCODE_FLAGS=\n", ",-machines"),
                ("export OPENCODE_FLAGS=machines\n", "machines,-machines"),
                ("OPENCODE_FLAGS='all, x'\n", "all, x,-machines"),
                ("set -u\n", ",-machines"),
            ] {
                profile_of(&home, profile);
                assert_eq!(run(&launch, &scratch), [given], "{shell:?} {profile}");
                std::fs::remove_file(scratch.0.join("out")).unwrap();
            }
            for profile in [
                "readonly OPENCODE_FLAGS=machines\n",
                "export OPENCODE_FLAGS=machines\nreadonly OPENCODE_FLAGS\n",
                // It takes the shell's place, so the script is never run.
                "exec /bin/sh -c 'exit 3'\n",
            ] {
                profile_of(&home, profile);
                assert!(!status(&launch, &scratch), "{shell:?} {profile}");
                assert!(!scratch.0.join("out").exists(), "{shell:?} {profile}");
            }
            ran += 1;
        }
        assert!(ran > 0, "no POSIX shell found");
    }

    #[test]
    fn opencode_takes_a_session_s_names_but_claude_s_directory_and_those_oso_sets() {
        let sessions = ["HTTPS_PROXY", "OPENCODE_CONFIG_CONTENT"].map(str::to_owned);
        let set = crate::sessions::driver::opencode::config::SET;
        assert_eq!(
            opencode_inherit(&["LANG".to_owned()], &sessions, &set),
            ["SSH_AUTH_SOCK", "LANG", "HTTPS_PROXY", "XDG_RUNTIME_DIR"]
        );
        let listed = ["CLAUDE_CONFIG_DIR".to_owned()];
        assert!(
            opencode_inherit(&[], &listed, &set).contains(&listed[0]),
            "the person asked for it"
        );
    }
}
