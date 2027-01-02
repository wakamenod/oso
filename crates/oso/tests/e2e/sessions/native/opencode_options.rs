//! `/model`, `/effort`, the slash commands and the agents of a session on opencode (ADR 0341, steps 8.1 and 8.2), with the fake ACP agent
//! and its plugin in their place: completion offers what the agent lists, a choice is set at once and never sent
//! as a message, and the footer shows what the agent says is in force.
//!
//! Must not depend on: the app's internals; the rules and the words have their own tests. No flow runs a
//! real opencode.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::model::argument_prompt;
use super::modes::footer;
use super::opencode::{CONVERSATION, FAKE, begun_with, read, script, send_long, update};
use super::opencode_hosted::{Goes, exits, next};
use super::opencode_restart::{ENDS, WATCHED, resumable};
use super::{Flow, MESSAGE, in_composer, text, tracked};

/// What the agent can be set to, as opencode 2.6.7 says it: `effort` is absent for a model without levels.
fn options(model: &str, effort: Option<&str>) -> Value {
    let select = |id: &str, category: &str, now: &str, values: &[&str]| {
        let values: Vec<Value> = (values.iter())
            .map(|value| json!({ "value": value, "name": format!("The {value}") }))
            .collect();
        json!({ "id": id, "name": id, "category": category, "type": "select",
            "currentValue": now, "options": values })
    };
    let mut all = vec![select("model", "model", model, &["stand/m", "stand/m2"])];
    all.extend(
        effort.map(|now| select("effort", "thought_level", now, &["low", "high", "default"])),
    );
    all.push(select("mode", "mode", "build", &["build", "plan"]));
    json!(all)
}

/// The first options, with `agent` in force.
fn answered_by(agent: &str) -> Value {
    let mut options = options("stand/m", Some("high"));
    let mode = options.as_array_mut().unwrap().last_mut().unwrap();
    mode["currentValue"] = json!(agent);
    json!([{ "reply": { "configOptions": options } }])
}

/// `script`, whose session lists its options and `commands`, and does `set` at each set in turn.
fn listing(mut script: Value, commands: &[&str], set: &[Value]) -> Value {
    let rules = script["rules"].as_array_mut().unwrap();
    let new = (rules.iter_mut())
        .find(|rule| rule["method"] == "session/new" && rule["nth"].is_null())
        .unwrap();
    let listed: Vec<Value> = (commands.iter())
        .map(|name| json!({ "name": name, "description": format!("Does {name}") }))
        .collect();
    new["do"] = json!([
        { "reply": { "sessionId": CONVERSATION, "configOptions": options("stand/m", Some("high")) } },
        update(&json!({ "sessionUpdate": "available_commands_update", "availableCommands": listed })),
    ]);
    for (nth, steps) in (1..).zip(set) {
        rules.push(json!({ "method": "session/set_config_option", "nth": nth, "do": steps }));
    }
    script
}

fn set_to(model: &str, effort: Option<&str>) -> Value {
    json!([{ "reply": { "configOptions": options(model, effort) } }])
}

/// The values oso asked to have set, each with its option.
fn sets(flow: &Flow) -> Vec<(String, String)> {
    let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    (read(flow, "session/set_config_option").iter())
        .map(|set| {
            (
                word(&set["params"]["configId"]),
                word(&set["params"]["value"]),
            )
        })
        .collect()
}

/// The session begun, its plugin standing, and its first message answered; its composer is selected.
fn answered(test: &str, script: &Value, fake: &str) -> (Flow, App) {
    let (flow, mut app) = begun_with(test, script, fake, "");
    flow.scratch.write("plug", b"");
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    (flow, app)
}

/// The oso after `old`, its session shown. It recaps the turn that ended before, at the first key after the last line of its
/// start, and a recap hides the footer from the socket until the next key. So that one comes here, and says `Quit`.
fn restarted(flow: &Flow, old: App) -> (Option<App>, App) {
    let (old, mut new) = next(flow, old, Goes::Restart);
    new.send_keys("C-g");
    (old, new)
}

/// Writes `command`, which begins with `/`, into the empty composer: its `/` asks for a command, which is given up.
fn write(app: &mut App, command: &str) {
    app.send_keys("/");
    app.wait_for("the commands", |state| {
        state["prompts"][0]["prompt"] == "Command:"
    });
    app.send_keys("C-g");
    app.wait_for("the `/` left", |state| {
        in_composer(state) && text(state) == "/"
    });
    app.send_keys(&keys(&command[1..]));
}

/// Sends `command` from the empty composer, and waits until oso says `words`.
fn send_and_hear(app: &mut App, command: &str, words: &str) -> Value {
    write(app, command);
    app.send_keys("C-c C-c");
    app.wait_for(words, |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(words))
    })
}

/// Empties the composer.
fn empty(app: &mut App) {
    app.send_keys("C-x h DEL");
    app.wait_for("an empty composer", |state| {
        in_composer(state) && text(state).is_empty()
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_model_and_an_effort_are_completed_set_at_once_and_never_sent() {
    let refused = json!([{ "error": { "code": -32602, "message": "not today" } }]);
    let set = [
        set_to("stand/m2", Some("default")),
        set_to("stand/m2", Some("low")),
        refused,
    ];
    let script = listing(script(), &["review", "compact"], &set);
    let (flow, mut app) = answered("opencode-options", &script, FAKE);
    app.wait_for("the model and its effort", |state| {
        footer(state).ends_with("stand/m high")
    });

    let rows = argument_prompt(&mut app, "model", "Model:");
    assert_eq!(rows, json!(["stand/m", "stand/m2"]));
    app.send_keys(&format!("{} RET", keys("m2")));
    app.wait_for("the model chosen", |state| text(state) == "/model stand/m2");
    assert_eq!(sets(&flow), []);
    app.send_keys("C-c C-c");
    let state = app.wait_for("the model set", |state| {
        state["echo"] == "The model is now stand/m2, with the effort default"
    });
    assert!(in_composer(&state) && text(&state).is_empty(), "{state}");
    // The model's own effort is not named.
    app.wait_for("the footer", |state| footer(state).ends_with("stand/m2"));

    // A turn under way does not hold it back.
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| !in_composer(state));
    send_long(&mut app, &flow, "take long");
    let rows = argument_prompt(&mut app, "effort", "Effort:");
    assert_eq!(rows, json!(["low", "high", "default"]));
    app.send_keys(&format!("{} RET", keys("low")));
    app.wait_for("the level chosen", |state| text(state) == "/effort low");
    app.send_keys("C-c C-c");
    app.wait_for("the effort set", |state| {
        state["echo"] == "The effort is now low"
    });
    app.wait_for("the footer", |state| footer(state).contains("stand/m2 low"));

    let state = send_and_hear(
        &mut app,
        "/model stand/m",
        "opencode did not change the model: not today",
    );
    assert!(footer(&state).contains("stand/m2 low"), "{state}");

    // One that is not listed is not asked for, and stays to be put right.
    let state = send_and_hear(&mut app, "/model nope", "opencode lists no model nope");
    assert_eq!(text(&state), "/model nope");
    let word = |of: &str, value: &str| (of.to_owned(), value.to_owned());
    let asked = [
        word("model", "stand/m2"),
        word("effort", "low"),
        word("model", "stand/m"),
    ];
    assert_eq!(sets(&flow), asked);
    assert_eq!(read(&flow, "session/prompt").len(), 2, "none was a message");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn opencodes_commands_are_completed_and_a_clear_goes_only_where_it_is_listed() {
    let script = listing(script(), &["review", "new"], &[]);
    let (flow, mut app) = answered("opencode-commands", &script, FAKE);
    app.send_keys("/");
    let state = app.wait_for("the commands", |state| {
        state["prompts"][0]["prompt"] == "Command:"
    });
    let rows = &state["prompts"][0]["completion"]["rows"];
    assert_eq!(*rows, json!(["new", "model", "effort", "review"]));
    app.send_keys("C-g");
    app.wait_for("the `/` left", |state| {
        in_composer(state) && text(state) == "/"
    });
    empty(&mut app);

    let state = send_and_hear(
        &mut app,
        "/clear",
        "opencode has no /clear, so nothing was sent: ",
    );
    assert_eq!(text(&state), "/clear");
    empty(&mut app);
    write(&mut app, "/new");
    app.send_keys("C-c C-c");
    app.wait_for("the command sent", |_| {
        read(&flow, "session/prompt").len() == 2
    });
    let sent = read(&flow, "session/prompt").pop().unwrap();
    assert_eq!(sent["params"]["prompt"][0]["text"], "/new");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Nor is it kept as a message for later, which opencode would then read as words.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_model_for_a_session_that_does_not_run_stays_in_the_composer() {
    let script = listing(script(), &["review"], &[]);
    let (flow, mut app) = answered("opencode-set-stopped", &script, FAKE);
    // `session-stop` asks while the session works, and the reply shows before its turn ends.
    app.wait_for("the turn over", |state| tracked(state) != "working");
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| tracked(state) == "stopped");
    let words = "The session does not run: resume it to change the model";
    // It lists nothing now, so the `/` asks for no command.
    app.send_keys(&keys("/model stand/m2"));
    app.send_keys("C-c C-c");
    let state = app.wait_for(words, |state| state["echo"] == words);
    assert_eq!(text(&state), "/model stand/m2");
    next_agent(
        &mut app,
        "The session does not run: resume it to change the agent",
    );
    assert_eq!(sets(&flow), []);
    assert_eq!(read(&flow, "session/prompt").len(), 1);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// The agent answers the set only at the next prompt, which the next oso sends.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_set_that_waits_over_a_restart_is_shown_once_answered() {
    let mut script = listing(resumable(), &["review"], &[json!([])]);
    let answer = json!({ "reply_to": { "method": "session/set_config_option",
        "result": { "configOptions": options("stand/m2", None) } } });
    let rules = script["rules"].as_array_mut().unwrap();
    let later = (rules.iter_mut())
        .find(|rule| rule["method"] == "session/prompt" && rule["nth"] != 1)
        .unwrap();
    later["do"].as_array_mut().unwrap().insert(0, answer);
    let fake = WATCHED.replace("RUN", ENDS);
    let (flow, mut old) = answered("opencode-set-restart", &script, &fake);
    flow.scratch.write("again", b"");
    write(&mut old, "/model stand/m2");
    old.send_keys("C-c C-c");
    old.wait_for("the set", |_| sets(&flow).len() == 1);

    let (_old, mut new) = restarted(&flow, old);
    new.wait_for("what was in force", |state| {
        footer(state).contains("stand/m high")
    });
    send_long(&mut new, &flow, "go on");
    new.wait_for("the model set", |state| {
        footer(state).contains("stand/m2") && !footer(state).contains("high")
    });
    assert_eq!(sets(&flow).len(), 1, "it is not asked again");
    exits(new);
}

/// Goes to the next agent, and waits until oso says `words`.
fn next_agent(app: &mut App, words: &str) -> Value {
    app.send_keys("S-TAB");
    app.wait_for(words, |state| state["echo"] == words)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_key_of_the_mode_goes_through_opencodes_agents() {
    let refused = json!([{ "error": { "code": -32602, "message": "not today" } }]);
    let set = [answered_by("plan"), answered_by("build"), refused];
    let script = listing(script(), &["review"], &set);
    let (flow, mut app) = answered("opencode-agents", &script, FAKE);
    app.wait_for("the agent", |state| footer(state).contains("agent build"));
    let state = next_agent(&mut app, "The agent is now plan");
    assert!(in_composer(&state) && text(&state).is_empty(), "{state}");
    app.wait_for("the footer", |state| {
        footer(state).contains("agent plan") && footer(state).ends_with("stand/m high")
    });

    // From the transcript, and with a turn under way.
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| !in_composer(state));
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| !in_composer(state));
    next_agent(&mut app, "The agent is now build");
    let state = next_agent(&mut app, "opencode did not change the agent: not today");
    assert!(footer(&state).contains("agent build"), "{state}");

    let word = |value: &str| ("mode".to_owned(), value.to_owned());
    assert_eq!(sets(&flow), [word("plan"), word("build"), word("plan")]);
    assert_eq!(read(&flow, "session/prompt").len(), 2, "none was a message");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// The next oso knows it from the answer that the host held.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_agent_chosen_is_shown_after_a_restart() {
    let set = [answered_by("plan"), answered_by("build")];
    let script = listing(resumable(), &["review"], &set);
    let fake = WATCHED.replace("RUN", ENDS);
    let (flow, mut old) = answered("opencode-agent-restart", &script, &fake);
    flow.scratch.write("again", b"");
    next_agent(&mut old, "The agent is now plan");

    let (_old, mut new) = restarted(&flow, old);
    new.wait_for("the agent", |state| footer(state).contains("agent plan"));
    // Taken over, it goes on to the next, though the oso before may not have gone.
    send_long(&mut new, &flow, "go on");
    new.send_keys("C-c C-o");
    new.wait_for("the transcript", |state| !in_composer(state));
    next_agent(&mut new, "The agent is now build");
    assert_eq!(sets(&flow).len(), 2, "the first is not asked again");
    exits(new);
}
