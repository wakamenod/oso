//! The start tools' calls, `start_worktree_session` and `session_start`, and `session_wake`
//! (ADR 0302, step 3), parsed from what was sent.
//!
//! Must not depend on: sockets, threads, editor state or the sessions module.
//!
//! - `wake`, on each of the three, is one of [`WAKES`], the rules' names, checked here and
//!   again by the sessions module; this layer cannot see its rules, and a test there checks
//!   the names are its own.

use std::path::PathBuf;

use serde_json::{Map, Value};

use super::{
    Call, MAX_MODEL, MAX_NAME, MAX_PATH, MAX_WITH_DIRS, RunMode, brief, is_model, only, optional,
    path, text,
};

/// The names a `wake` takes, the rules', in the order a tool's schema lists them.
pub const WAKES: [&str; 5] = ["end", "failure", "all", "quiet", "none"];

pub(super) fn parse_start_worktree(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "start_worktree_session";
    only(
        params,
        method,
        &[
            "branch",
            "base",
            "brief",
            "name",
            "repo",
            "with_dirs",
            "model",
            "mode",
            "wake",
        ],
    )?;
    Ok(Call::StartWorktree {
        branch: text(params, method, "branch", MAX_NAME)?,
        base: optional(params, method, "base", MAX_NAME)?,
        brief: brief(params, method)?.ok_or("start_worktree_session needs a \"brief\"")?,
        name: optional(params, method, "name", MAX_NAME)?,
        repo: optional(params, method, "repo", MAX_NAME)?,
        with_dirs: with_dirs(params, method)?,
        model: model(params, method)?,
        mode: mode(params, method)?,
        wake: wake(params, method)?,
    })
}

pub(super) fn parse_start(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "session_start";
    only(
        params,
        method,
        &[
            "directory",
            "name",
            "brief",
            "repo",
            "with_dirs",
            "model",
            "mode",
            "wake",
        ],
    )?;
    Ok(Call::Start {
        directory: path(params, method, "directory")?,
        name: optional(params, method, "name", MAX_NAME)?,
        brief: brief(params, method)?,
        repo: optional(params, method, "repo", MAX_NAME)?,
        with_dirs: with_dirs(params, method)?,
        model: model(params, method)?,
        mode: mode(params, method)?,
        wake: wake(params, method)?,
    })
}

/// `with_dirs` of `method`: at most [`MAX_WITH_DIRS`] absolute paths, none twice; none when
/// not given.
fn with_dirs(params: &Map<String, Value>, method: &str) -> Result<Vec<PathBuf>, String> {
    let items = match params.get("with_dirs") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(format!("{method}'s \"with_dirs\" must be a list of paths")),
    };
    if items.len() > MAX_WITH_DIRS {
        return Err(format!(
            "{method}'s \"with_dirs\" names at most {MAX_WITH_DIRS} directories"
        ));
    }
    let mut dirs: Vec<PathBuf> = Vec::with_capacity(items.len());
    for item in items {
        let text = match item {
            Value::String(text) if !text.is_empty() && text.len() <= MAX_PATH => text,
            _ => {
                return Err(format!(
                    "{method}'s \"with_dirs\" holds a path that is no path"
                ));
            }
        };
        let dir = PathBuf::from(text);
        if !dir.is_absolute() {
            return Err(format!("{method}'s \"with_dirs\" paths must be absolute"));
        }
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    Ok(dirs)
}

/// `model` of `method`, if given: one that [`is_model`] takes.
fn model(params: &Map<String, Value>, method: &str) -> Result<Option<String>, String> {
    let model = optional(params, method, "model", MAX_MODEL)?;
    if model.as_deref().is_some_and(|text| !is_model(text)) {
        return Err(format!(
            "{method}'s \"model\" must be a model's alias or id: ASCII letters, digits and ._:/@[]-, not starting with -"
        ));
    }
    Ok(model)
}

/// `mode` of `method`, if given: `"native"` or `"tui"`.
fn mode(params: &Map<String, Value>, method: &str) -> Result<Option<RunMode>, String> {
    match params.get("mode") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text == "native" => Ok(Some(RunMode::Native)),
        Some(Value::String(text)) if text == "tui" => Ok(Some(RunMode::Tui)),
        Some(_) => Err(format!("{method}'s \"mode\" must be \"native\" or \"tui\"")),
    }
}

/// `session_wake`'s call: the session, and the rule its turn ends wake its orchestrator by.
pub(super) fn parse_wake(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "session_wake";
    only(params, method, &["session", "wake"])?;
    Ok(Call::Wake {
        session: text(params, method, "session", MAX_NAME)?,
        wake: wake(params, method)?.ok_or("session_wake needs a string \"wake\"")?,
    })
}

/// `wake` of `method`, if given: one of [`WAKES`].
fn wake(params: &Map<String, Value>, method: &str) -> Result<Option<&'static str>, String> {
    match params.get("wake") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => (WAKES.iter())
            .find(|name| *name == text)
            .map(|name| Some(*name))
            .ok_or_else(|| refused(method)),
        Some(_) => Err(refused(method)),
    }
}

/// Why `method`'s `wake` was refused.
fn refused(method: &str) -> String {
    format!("{method}'s \"wake\" is \"end\", \"failure\", \"all\", \"quiet\" or \"none\"")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::{Call, Hold, parse};
    use super::WAKES;

    fn call(method: &str, value: Value) -> Result<Call, String> {
        let Value::Object(params) = value else {
            panic!("not an object");
        };
        parse(method, &params).unwrap()
    }

    #[test]
    fn session_wake_takes_a_session_and_one_of_the_rules() {
        for name in WAKES {
            let wake = call("session_wake", json!({ "session": "api", "wake": name })).unwrap();
            assert_eq!(
                wake,
                Call::Wake {
                    session: "api".into(),
                    wake: name
                }
            );
            assert_eq!(wake.name(), "session_wake");
            assert_eq!(wake.hold(), Hold::Usual);
        }
        let refused = |value| call("session_wake", value).unwrap_err();
        let rule = r#"session_wake's "wake" is "end", "failure", "all", "quiet" or "none""#;
        assert_eq!(refused(json!({ "session": "api", "wake": "always" })), rule);
        assert_eq!(refused(json!({ "session": "api", "wake": "End" })), rule);
        assert_eq!(refused(json!({ "session": "api", "wake": 1 })), rule);
        assert!(refused(json!({ "session": "api" })).contains("needs"));
        assert!(refused(json!({ "wake": "end" })).contains("needs"));
        assert!(refused(json!({ "session": "api", "wake": "end", "off": true })).contains("off"));
    }

    #[test]
    fn a_start_takes_a_wake() {
        let worktree = json!({ "branch": "x", "brief": "b", "wake": "failure" });
        match call("start_worktree_session", worktree) {
            Ok(Call::StartWorktree { wake, .. }) => assert_eq!(wake, Some("failure")),
            other => panic!("{other:?}"),
        }
        match call("session_start", json!({ "wake": "quiet" })) {
            Ok(Call::Start { wake, .. }) => assert_eq!(wake, Some("quiet")),
            other => panic!("{other:?}"),
        }
        match call("session_start", json!({})) {
            Ok(Call::Start { wake, .. }) => assert_eq!(wake, None),
            other => panic!("{other:?}"),
        }
        let refused = call("session_start", json!({ "wake": "sometimes" })).unwrap_err();
        assert!(refused.starts_with("session_start's \"wake\""), "{refused}");
    }
}
