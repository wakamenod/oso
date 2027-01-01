//! The task list's keys that read a date (ADR 0191, E5), against the fake enghi: `s` opens the
//! calendar on the task's day, then the repeat's pick, whether it stops and its last day, and
//! sends one change at the version read once every answer is in; `C-g` in the calendar sends
//! nothing. A project's `m` asks whether to set a review date: `n` moves it with none, `y` asks
//! the date on the calendar, opened on the one it had. The list hides behind each prompt and
//! comes back, and nothing enghi answered or was typed reaches the log. No flow presses `RET` or
//! `o` in the list, which would open a page.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the questions'
//! order, the presets and the changes' bodies have their own tests.

use serde_json::{Value, json};

use super::config::set_mode;
use super::enghi::{
    Fake, asked, hidden, json_body, prompt_label, task, tasks, wait_for_loads, wait_for_prompt,
};
use super::harness::{App, Scratch};

/// The task's day, a Friday years ahead, so that it is never today.
const ON: &str = "2031-05-09";
/// The project's review date.
const REVIEW: &str = "2031-06-02";

/// The fake enghi of this flow: an Inbox of one task scheduled on [`ON`] and one project in
/// review on [`REVIEW`]. Each load gives the same lists; each change, the row as it was.
fn dates_fake(scratch: &Scratch) -> Fake {
    let mut rent = task(1, "Pay the secret rent", "inbox", 3);
    rent["scheduled_on"] = json!(ON);
    let empty = tasks(&[]);
    let mut lists = vec![tasks(&[rent.clone()])];
    lists.extend(std::iter::repeat_n(empty, 5));
    let house = json!({
        "id": 8, "title": "Old house", "status": "active", "version": 2, "review_on": REVIEW,
    });
    Fake::start(
        scratch,
        &json!({"routes": {
            // The six lists, over and over, as the last answer comes again once they run out.
            "GET /api/tasks": lists.iter().cycle().take(6 * 8).collect::<Vec<_>>(),
            "GET /api/projects": [{"status": 200, "body": {"projects": [house.clone()]}}],
            "GET /api/projects/stalled": [{"status": 200, "body": {"projects": []}}],
            "PATCH /api/tasks/1": [{"status": 200, "body": rent}],
            "PATCH /api/projects/8": [{"status": 200, "body": house}],
        }}),
    )
}

/// The innermost prompt's calendar: its selected day, today and default.
fn calendar(state: &Value) -> Value {
    let prompts = state["prompts"].as_array().cloned().unwrap_or_default();
    prompts
        .last()
        .map_or(Value::Null, |prompt| prompt["date"].clone())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn s_and_a_project_s_m_read_dates_on_the_calendar_and_change_once_every_answer_is_in() {
    let scratch = Scratch::new("enghi-dates");
    set_mode(scratch.path(), 0o700);
    let fake = dates_fake(&scratch);
    let at = format!("127.0.0.1:{}", fake.port);
    let config = scratch.write(
        "config.toml",
        format!("[enghi]\nurl = \"http://{at}\"\n").as_bytes(),
    );
    set_mode(&config, 0o644);
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("enghi shown", |state| hidden(state, false));
    app.send_keys("C-c n p");
    let float = json!({"buffer": "*enghi*", "shown": true});
    app.wait_for("the task list", |state| state["float"] == float);

    schedule(&mut app, &fake, &float);
    someday(&mut app, &fake, &float);

    app.send_keys("q");
    assert_eq!(app.state()["float"], Value::Null);
    drop(fake);
    // What enghi answered and what was typed stay out of the log.
    let log = app.stop_and_read_log();
    for word in ["secret rent", "Old house", "weekly:fri", ON, REVIEW] {
        assert!(!log.contains(word), "{word} reached the log");
    }
}

/// `C-g` in `s`'s calendar, then `s` answered through to its end: the second load.
fn schedule(app: &mut App, fake: &Fake, float: &Value) {
    // `C-g` in the calendar cancels, and nothing is sent.
    let before = fake.requests().len();
    app.send_keys("s");
    wait_for_prompt(app, "Date: ");
    app.send_keys("C-g");
    app.wait_for("back after C-g", |state| state["float"] == *float);
    assert_eq!(fake.requests().len(), before, "nothing sent");

    // `s` opens the calendar on the task's day, which is not today's.
    app.send_keys("s");
    wait_for_prompt(app, "Date: ");
    let shown = calendar(&app.state());
    assert_eq!(shown["default"], ON, "{shown}");
    assert_eq!(shown["selected"], ON, "{shown}");
    assert_ne!(shown["today"], ON, "{shown}");
    app.send_keys("RET");
    // The repeat's pick: none first, then the presets of a Friday.
    wait_for_prompt(app, "Repeat: ");
    let state = app.state();
    let rows = &state["prompts"].as_array().unwrap().last().unwrap()["completion"]["rows"];
    assert_eq!(rows[0], "Does not repeat", "{rows}");
    assert_eq!(rows[3], "weekly:fri", "{rows}");
    app.send_keys("C-n C-n C-n RET");
    wait_for_prompt(app, "Stop repeating on a date?");
    app.send_keys("y");
    // The last day opens on today, the task having none, and moves a day on.
    wait_for_prompt(app, "Last date: ");
    app.send_keys("S-<right>");
    let ends = calendar(&app.state())["selected"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        fake.requests().len(),
        before,
        "nothing sent until the last answer"
    );
    app.send_keys("RET");
    wait_for_loads(app, fake, 2);
    let requests = fake.requests();
    let patch = asked(&requests, "PATCH", "/api/tasks/1");
    assert_eq!(patch.len(), 1, "{requests:?}");
    let scheduled = json!({
        "state": "scheduled",
        "scheduled_on": ON,
        "recurrence": "weekly:fri",
        "recurrence_ends_on": ends,
        "version": 3,
    });
    assert_eq!(json_body(patch[0]), scheduled);
    app.wait_for("the list back", |state| state["float"] == *float);
}

/// A project's `m` answered `n`, then `y` and its date: the third and fourth loads.
fn someday(app: &mut App, fake: &Fake, float: &Value) {
    // A project's `m`: `n` to a review date moves it with none.
    app.send_keys("S-TAB m");
    wait_for_prompt(app, "Set a review date?");
    app.send_keys("n");
    wait_for_loads(app, fake, 3);
    let requests = fake.requests();
    let patch = asked(&requests, "PATCH", "/api/projects/8");
    assert_eq!(patch.len(), 1, "{requests:?}");
    let someday = json!({"status": "someday", "version": 2});
    assert_eq!(json_body(patch[0]), someday);
    app.wait_for("the list back", |state| state["float"] == *float);

    // `y` asks the date on the calendar, opened on the one it had.
    app.send_keys("m");
    wait_for_prompt(app, "Set a review date?");
    app.send_keys("y");
    wait_for_prompt(app, "Review on: ");
    assert_eq!(calendar(&app.state())["default"], REVIEW);
    app.send_keys("RET");
    wait_for_loads(app, fake, 4);
    let requests = fake.requests();
    let patch = asked(&requests, "PATCH", "/api/projects/8");
    assert_eq!(patch.len(), 2, "{requests:?}");
    let reviewed = json!({"status": "someday", "review_on": REVIEW, "version": 2});
    assert_eq!(json_body(patch[1]), reviewed);
    app.wait_for("the list back", |state| {
        state["float"] == *float && prompt_label(state).is_none()
    });
}
