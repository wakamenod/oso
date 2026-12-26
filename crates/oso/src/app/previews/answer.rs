//! What the `android` program answers when it drew a project's previews (ADR 0360, step 5): each
//! one's picture, or why it has none.
//!
//! Must not depend on: the editor, processes or the file system: it is given the text.
//!
//! - The JSON object comes after other lines, such as the build's errors. Neither the exit code nor
//!   `success` says which preview failed: each has its own `issues`.
//! - A path is taken only below the folder oso asked for, as the text comes from the project's build.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::picture::Drawn;

/// What stands before why a build failed.
const WENT_WRONG: &str = "* What went wrong:";
/// What is said when the answer cannot be read, or gives no reason.
const NO_ANSWER: &str = "`android` gave no answer that oso can read.";
const NO_REASON: &str = "`android` gave no picture and no reason.";

/// The previews of one drawing, or why it drew none.
pub(super) type Answer = Result<Vec<Preview>, String>;

/// What a preview's drawing gave.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Preview {
    /// Its function, with its package and its file's class.
    pub(super) function: String,
    /// What names it among its function's.
    pub(super) id: String,
    pub(super) drawn: Drawn,
}

/// Reads `text`, all that `android` wrote for pictures in the folder `under`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "what draws comes with step 5b (ADR 0360)")
)]
pub(super) fn read(text: &str, under: &Path) -> Answer {
    let (before, answer) = split(text).ok_or_else(|| reason(text, NO_ANSWER))?;
    let results = answer["results"].as_array().map_or(&[][..], Vec::as_slice);
    if results.is_empty() {
        let said = answer["globalError"].as_str().unwrap_or(NO_REASON);
        return Err(reason(before, said));
    }
    Ok((results.iter())
        .filter_map(|result| {
            let function = result["methodFqn"].as_str()?.to_owned();
            let id = result["previewId"].as_str().unwrap_or(&function).to_owned();
            Some(Preview {
                function,
                id,
                drawn: drawn(result, under),
            })
        })
        .collect())
}

/// The text before the answer, and the answer: the first object that starts a line.
fn split(text: &str) -> Option<(&str, Value)> {
    let starts = (text.match_indices('{').map(|(at, _)| at))
        .filter(|&at| at == 0 || text.as_bytes()[at - 1] == b'\n');
    for at in starts {
        let mut values = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>();
        if let Some(Ok(value)) = values.next()
            && value["success"].is_boolean()
        {
            return Some((&text[..at], value));
        }
    }
    None
}

fn drawn(result: &Value, under: &Path) -> Drawn {
    let issues = result["issues"].as_array().map_or(&[][..], Vec::as_slice);
    let error = issues.iter().find(|issue| issue["severity"] == "ERROR");
    if let Some(error) = error {
        let said = error["message"].as_str().filter(|said| !said.is_empty());
        return Drawn::Failed(said.unwrap_or(NO_REASON).to_owned());
    }
    (result["imagePath"].as_str().map(PathBuf::from))
        .filter(|path| {
            let straight = |part: Component<'_>| !matches!(part, Component::ParentDir);
            path.starts_with(under) && path.components().all(straight)
        })
        .map_or_else(|| Drawn::Failed(NO_REASON.to_owned()), Drawn::Picture)
}

/// Why a build failed, from what it wrote: the compiler's errors, each with its file's name alone,
/// else what Gradle says went wrong, else `otherwise`.
fn reason(text: &str, otherwise: &str) -> String {
    let errors: Vec<String> = (text.lines())
        .filter_map(|line| line.strip_prefix("e: "))
        .map(|error| match error.strip_prefix("file://") {
            // Up to its last folder: what follows the path has a `:` before any `/`.
            Some(path) => {
                let end = path.find(':').unwrap_or(path.len());
                let name = path[..end].rfind('/').map_or(0, |slash| slash + 1);
                format!("e: {}", &path[name..])
            }
            None => format!("e: {error}"),
        })
        .collect();
    if !errors.is_empty() {
        return errors.join("\n");
    }
    let wrong = text.split_once(WENT_WRONG).map(|(_, wrong)| {
        (wrong.trim_start().lines())
            .take_while(|line| !line.trim().is_empty() && !line.starts_with('*'))
            .collect::<Vec<_>>()
            .join("\n")
    });
    wrong
        .filter(|wrong| !wrong.is_empty())
        .unwrap_or_else(|| otherwise.to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Drawn, NO_ANSWER, NO_REASON, Preview, read};

    const UNDER: &str = "/tmp/out";

    fn answer(results: &str) -> String {
        format!(
            "Picked up JAVA_TOOL_OPTIONS: -Da={{b}}\nBuild log: /tmp/a.log\n{{\n \"success\": false,\n \
             \"results\": [{results}]\n}}\n"
        )
    }

    #[test]
    fn each_preview_has_its_own_picture_or_its_own_error() {
        let text = answer(
            r#"{"previewId": "a.CardKt.Card_Long name_0dce", "methodFqn": "a.CardKt.Card",
                "imagePath": "/tmp/out/a/CardKt/Card_Long name_0dce_0.png",
                "issues": [{"severity": "WARNING", "message": "slow"}]},
               {"previewId": "a.CardKt.Bad", "methodFqn": "a.CardKt.Bad",
                "imagePath": "/tmp/out/a/CardKt/Bad_0.png",
                "issues": [{"severity": "ERROR", "status": "SUCCESS", "message": "No ViewModel\nHint"}]}"#,
        );
        let drawn = read(&text, Path::new(UNDER)).unwrap();
        assert_eq!(
            drawn,
            [
                Preview {
                    function: "a.CardKt.Card".into(),
                    id: "a.CardKt.Card_Long name_0dce".into(),
                    drawn: Drawn::Picture("/tmp/out/a/CardKt/Card_Long name_0dce_0.png".into()),
                },
                Preview {
                    function: "a.CardKt.Bad".into(),
                    id: "a.CardKt.Bad".into(),
                    drawn: Drawn::Failed("No ViewModel\nHint".into()),
                },
            ]
        );
    }

    #[test]
    fn a_picture_outside_the_folder_asked_for_is_none() {
        for path in [
            "/etc/a.png",
            "/tmp/out/../a.png",
            "/tmp/outer/a.png",
            "a.png",
        ] {
            let text = answer(&format!(r#"{{"methodFqn": "a.B", "imagePath": "{path}"}}"#));
            let drawn = read(&text, Path::new(UNDER)).unwrap();
            assert_eq!(drawn[0].drawn, Drawn::Failed(NO_REASON.into()), "{path}");
        }
    }

    #[test]
    fn a_failed_build_says_the_compilers_errors_else_gradles_else_its_own() {
        let ends =
            "{\n \"success\": false,\n \"globalError\": \"exit code 1\",\n \"results\": []\n}";
        let wrong = "* What went wrong:\nNo Java found.\n> Try 23\n\n* Try:\nmore\n";
        let errors = "e: file:///a b/src/Card.kt:93:9 Unresolved: a/b\ne: no file\n";
        let said = |before: &str| read(&format!("{before}{ends}"), Path::new(UNDER)).unwrap_err();
        assert_eq!(
            said(&format!("{errors}{wrong}")),
            "e: Card.kt:93:9 Unresolved: a/b\ne: no file"
        );
        assert_eq!(said(wrong), "No Java found.\n> Try 23");
        assert_eq!(said(""), "exit code 1");
        assert_eq!(
            read(wrong, Path::new(UNDER)).unwrap_err(),
            "No Java found.\n> Try 23"
        );
    }

    #[test]
    fn what_is_no_answer_is_said_to_be_none() {
        for text in [
            "",
            "{",
            "{}\n",
            "{\"success\": tr",
            "[1]\nカード{\n",
            "é{\"success\": true}",
        ] {
            assert_eq!(
                read(text, Path::new(UNDER)),
                Err(NO_ANSWER.into()),
                "{text:?}"
            );
        }
        let empty = "{\"success\": true, \"results\": 3}";
        assert_eq!(read(empty, Path::new(UNDER)), Err(NO_REASON.into()));
    }
}
