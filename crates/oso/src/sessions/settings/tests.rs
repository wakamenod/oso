//! Tests of a session's `--settings`: the hook it installs, Remote Control turned off in it, and
//! quoting checked by a real `/bin/sh`.
//!
//! Must not depend on: Claude Code or a spawn of its own; the shell starts as every child of
//! oso does.

use std::path::Path;

use serde_json::{Value, json};

use super::{Parts, RemoteControl, remote_control_off, settings};

#[test]
fn settings_with_nothing_on_are_none() {
    assert_eq!(settings(Path::new("/bin/oso"), &Parts::default()), Ok(None));
}

#[test]
fn settings_install_the_hook() {
    let parts = Parts {
        steer_worktrees: true,
        ..Parts::default()
    };
    let text = settings(Path::new("/Apps/it's oso/oso"), &parts)
        .unwrap()
        .unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        value,
        json!({"hooks": {"PreToolUse": [{
            "matcher": "EnterWorktree|Bash",
            "hooks": [{"type": "command", "command": r"'/Apps/it'\''s oso/oso' hook deny-worktree"}],
        }]}})
    );
}

/// Turning Remote Control off names no path, so it needs none in UTF-8.
#[cfg(unix)]
#[test]
fn settings_turn_remote_control_off_whatever_osos_path() {
    use std::os::unix::ffi::OsStrExt;
    let path = Path::new(std::ffi::OsStr::from_bytes(b"/bin/\xffoso"));
    let parts = Parts {
        remote_control: RemoteControl::Off,
        ..Parts::default()
    };
    assert_eq!(
        settings(path, &parts),
        Ok(Some(r#"{"disableRemoteControl":true}"#.to_owned()))
    );
}

/// Not off, only oso's request connects it, whatever the person's own setting says.
#[test]
fn settings_that_leave_it_on_keep_it_from_connecting_by_itself() {
    let parts = Parts {
        remote_control: RemoteControl::Asked,
        ..Parts::default()
    };
    assert_eq!(
        settings(Path::new("/bin/oso"), &parts),
        Ok(Some(r#"{"remoteControlAtStartup":false}"#.to_owned()))
    );
    assert_eq!(remote_control_off(), r#"{"disableRemoteControl":true}"#);
}

#[cfg(unix)]
#[test]
fn settings_need_a_utf8_path() {
    use std::os::unix::ffi::OsStrExt;
    let path = Path::new(std::ffi::OsStr::from_bytes(b"/bin/\xffoso"));
    let parts = Parts {
        steer_worktrees: true,
        tells: Some(77),
        remote_control: RemoteControl::Off,
        thought_summaries: true,
        reports: false,
        devices: false,
        tells_person: false,
    };
    assert_eq!(settings(path, &parts), Err(super::SettingsError::NotUtf8));
    assert_eq!(
        super::SettingsError::NotUtf8.to_string(),
        "oso's own path is not UTF-8, so a hook cannot name it"
    );
}

#[cfg(unix)]
#[test]
fn quoted_text_reaches_the_shell_as_it_is() {
    use std::ffi::OsString;

    use oso_platform::process::{self, Executable, Sink, Source, Spawn};

    use super::shell_quote;

    let sh = Executable::absolute("/bin/sh").unwrap();
    for text in [
        "/Apps/it's oso/oso",
        "a  b",
        "$(touch pwned) `id` $HOME",
        "line\nbreak",
        "'",
        "''\\'",
        "",
    ] {
        let script = format!("printf %s {}", shell_quote(text));
        let args = [OsString::from("-c"), OsString::from(script)];
        let child = process::spawn(&Spawn {
            executable: &sh,
            args: &args,
            cwd: Some(&std::env::temp_dir()),
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), text, "{text:?}");
    }
}

/// A native session's thoughts come with their summaries' text, beside its other parts.
#[test]
fn settings_ask_for_thought_summaries() {
    let parts = Parts {
        remote_control: RemoteControl::Off,
        thought_summaries: true,
        ..Parts::default()
    };
    let text = settings(Path::new("/bin/oso"), &parts).unwrap().unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        value,
        json!({"disableRemoteControl": true, "showThinkingSummaries": true})
    );
}

/// The hooks that tell of commands run in the background, beside the one that steers, which is waited for.
#[test]
fn settings_install_the_hooks_that_tell_of_commands() {
    let hooks = |steer_worktrees: bool| -> Value {
        let parts = Parts {
            steer_worktrees,
            tells: Some(77),
            ..Parts::default()
        };
        let text = settings(Path::new("/bin/oso"), &parts).unwrap().unwrap();
        serde_json::from_str::<Value>(&text).unwrap()["hooks"].take()
    };
    let tells = |matcher: &str| {
        json!({ "matcher": matcher, "hooks": [{ "type": "command",
            "command": "'/bin/oso' hook ran --pid 77", "async": true, "timeout": 10 }] })
    };
    let ends = "Bash|Edit|MultiEdit|Write|NotebookEdit";
    let after = json!([tells(ends)]);
    assert_eq!(
        hooks(false),
        json!({ "PreToolUse": [tells("Bash")], "PostToolUse": after, "PostToolUseFailure": after })
    );
    let steers = json!({ "matcher": "EnterWorktree|Bash", "hooks": [{ "type": "command",
        "command": "'/bin/oso' hook deny-worktree" }] });
    assert_eq!(hooks(true)["PreToolUse"], json!([steers, tells("Bash")]));
}

/// One tool by its whole name: no other of oso's goes unasked with it, as no rule names the server or a pattern.
#[test]
fn a_native_sessions_settings_allow_telling_the_person_and_no_other_tool() {
    let parts = Parts {
        tells_person: true,
        ..Parts::default()
    };
    let text = settings(Path::new("/bin/oso"), &parts).unwrap().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({ "permissions": { "allow": ["mcp__oso__tell_person"] } })
    );
    let none = settings(Path::new("/bin/oso"), &Parts::default()).unwrap();
    assert!(!none.unwrap_or_default().contains("tell_person"));
}

/// The tools named whole, and nothing else is allowed: an act on a device asks as before.
#[test]
fn settings_allow_a_report_an_ask_for_a_device_and_a_look_at_it() {
    let devices = ["mcp__oso__device_ask", "mcp__oso__device_look"];
    let report = "mcp__oso__session_report";
    for (reports, shows, wanted) in [
        (true, false, vec![report]),
        (false, true, devices.to_vec()),
        (true, true, [&[report][..], &devices].concat()),
    ] {
        let parts = Parts {
            reports,
            devices: shows,
            ..Parts::default()
        };
        let text = settings(Path::new("/bin/oso"), &parts).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({ "permissions": { "allow": wanted } })
        );
    }
}
