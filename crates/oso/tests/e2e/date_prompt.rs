//! The date prompt in the running app (ADR 0193), on `dev-read-date`: it floats at the
//! completion float's place with its calendar drawn under the answer, the calendar's keys write
//! the day they move to, what is typed moves the calendar, and `RET` gives the date. The dev
//! socket's keys stand in for the person's.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: date arithmetic,
//! the input's reading, the calendar's rows and the prompt's layout have their own tests.

use serde_json::{Value, json};

use super::harness::{App, Scratch};
use super::numbered_lines;

fn date(state: &Value) -> &Value {
    &state["prompts"][0]["date"]
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_date_prompt_shows_a_calendar_its_keys_move_and_ret_gives_the_date() {
    let scratch = Scratch::new("date-prompt");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let before = app.screenshot();

    app.send_keys("<f33>");
    let state = app.state();
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["kind"], "date");
    assert_eq!(prompt["prompt"], "Date (dev): ");
    assert_eq!(prompt["text"], "");
    let today = date(&state)["today"].as_str().unwrap().to_owned();
    assert_eq!(date(&state)["default"], today.as_str(), "today, by default");
    assert_eq!(date(&state)["selected"], today.as_str());
    // At the center, with the calendar's eight rows under the answer's, its keys' row below them
    // (ADR 0315), and two rows for the room around them (ADR 0299).
    let region = &prompt["region"];
    assert!(region["row"].as_u64().unwrap() > 0, "not on the top edge");
    assert_eq!(region["rows"], 12);
    assert_eq!(state["buffer"]["name"], "lines.txt", "the window beneath");
    let shown = app.screenshot();
    let height = shown.height;
    assert!(
        shown.differs_in(&before, 0..height) > 0,
        "the float changed what shows"
    );

    // A day on, written into the answer, and the calendar redrawn on it.
    app.send_keys("S-<right>");
    let state = app.state();
    let next = date(&state)["selected"].as_str().unwrap().to_owned();
    assert_ne!(next, today);
    assert_eq!(state["prompts"][0]["text"], next.as_str());
    let moved = app.screenshot();
    assert!(
        moved.differs_in(&shown, 0..height) > 0,
        "the selection moved"
    );
    // A month back and on again comes back to it, `<` and `>` typing nothing.
    app.send_keys("< >");
    assert_eq!(app.state()["prompts"][0]["text"], next.as_str());

    // What is typed moves the calendar; what names no date says so and keeps it.
    app.send_keys("C-a C-k . x");
    let state = app.state();
    assert_eq!(state["prompts"][0]["message"], "Not a date");
    assert_eq!(date(&state)["selected"], today.as_str(), "where `.` put it");
    app.send_keys("DEL RET");
    let state = app.state();
    assert_eq!(state["prompts"], json!([]));
    assert_eq!(state["echo"], format!("Date: {today}"));
}
