//! The course of a session against an adapter that this test speaks for: the order of the start,
//! stops and their numbers, waits, and the end.
//!
//! Must not depend on: threads or processes; the time is made up.

use std::path::{PathBuf, absolute};

use serde_json::json;

use super::*;
use crate::answer::{Placed, Why};
use crate::ask::{Breakpoint, Expression};

const WAITS: Waits = Waits {
    initialize: Duration::from_secs(60),
    answer: Duration::from_secs(10),
    end: Duration::from_secs(5),
};

mod any;
mod conditional;
mod expressions;
mod first_threads;
mod halts;

/// A course, the time, and what it said: the requests sent and not answered, with their numbers.
struct Talk {
    course: Course,
    now: Instant,
    sent: Vec<(i64, String, Value)>,
    news: Vec<News>,
    closed: bool,
}

/// `path`, absolute on Windows too, where it gets a drive.
fn at(path: &str) -> PathBuf {
    absolute(path).unwrap()
}

fn lldb() -> Launch {
    Launch::lldb(&at("/p/prog"), &[], &at("/p")).unwrap()
}

impl Talk {
    fn new() -> Self {
        let now = Instant::now();
        let mut talk = Self {
            course: Course::new(lldb(), WAITS, now),
            now,
            sent: Vec::new(),
            news: Vec::new(),
            closed: false,
        };
        talk.hear();
        talk
    }

    fn hear(&mut self) {
        for one in self.course.take() {
            match one {
                Do::Send(body) => {
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    let command = body["command"].as_str().unwrap().to_owned();
                    let seq = body["seq"].as_i64().unwrap();
                    self.sent.push((seq, command, body["arguments"].clone()));
                }
                Do::Tell(news) => self.news.push(news),
                Do::Look => {}
                Do::Close => self.closed = true,
            }
        }
    }

    /// The commands sent and not answered yet.
    fn waits_for(&self) -> Vec<&str> {
        (self.sent.iter())
            .map(|(_, command, _)| command.as_str())
            .collect()
    }

    /// Takes the oldest `command` out of what was sent.
    fn sent(&mut self, command: &str) -> i64 {
        let at = self.sent.iter().position(|(_, sent, _)| sent == command);
        let at = at.unwrap_or_else(|| panic!("no {command} in {:?}", self.waits_for()));
        self.sent.remove(at).0
    }

    fn answer(&mut self, command: &str, body: Value) {
        let seq = self.sent(command);
        self.answer_to(seq, body);
    }

    fn answer_to(&mut self, seq: i64, body: Value) {
        self.say(json!({"type": "response", "request_seq": seq, "success": true, "body": body}));
    }

    fn refuse(&mut self, command: &str) {
        let seq = self.sent(command);
        self.say(
            json!({"type": "response", "request_seq": seq, "success": false, "message": "no"}),
        );
    }

    fn event(&mut self, name: &str, body: Value) {
        self.say(json!({"type": "event", "event": name, "body": body}));
    }

    fn say(&mut self, message: Value) {
        self.course.message(message, self.now);
        self.hear();
    }

    fn order(&mut self, stop: u64, order: Order) {
        self.course.order(stop, order, self.now);
        self.hear();
    }

    fn breakpoints(&mut self, path: &str, rows: &[u32]) {
        let points: Vec<_> = rows.iter().map(|row| (*row, "")).collect();
        self.conditions(path, &points);
    }

    /// Gives the breakpoints `points` of a file, each with the condition beside it if that is not empty.
    fn conditions(&mut self, path: &str, points: &[(u32, &str)]) {
        let points: Vec<_> = (points.iter())
            .map(|(row, condition)| Breakpoint {
                row: *row,
                condition: Expression::new(condition),
            })
            .collect();
        let file = FileBreakpoints::new(&at(path), &points).unwrap();
        self.course.breakpoints(file, self.now);
        self.hear();
    }

    fn later(&mut self, wait: Duration) {
        self.now += wait;
        self.course.tick(self.now);
        self.hear();
    }

    fn end(&mut self) {
        self.course.end(Over::Asked, self.now);
        self.hear();
    }

    /// Up to a running program.
    fn running() -> Self {
        let mut talk = Self::new();
        talk.answer(
            "initialize",
            json!({"supportsConfigurationDoneRequest": true}),
        );
        talk.answer("launch", Value::Null);
        talk.event("initialized", Value::Null);
        talk.answer("configurationDone", Value::Null);
        assert_eq!(*talk.course.state(), State::Running);
        talk.refuse("threads");
        talk
    }

    /// Up to the first stop.
    fn standing() -> Self {
        let mut talk = Self::running();
        talk.stop(7);
        talk
    }

    fn stop(&mut self, thread: i64) {
        self.event(
            "stopped",
            json!({"reason": "breakpoint", "threadId": thread}),
        );
    }

    fn number(&self) -> Option<u64> {
        match self.course.state() {
            State::Standing(stand) => Some(stand.number),
            _ => None,
        }
    }
}

/// The value of `n` in the call 1.
fn value(how: How) -> Order {
    let text = crate::ask::Expression::new("n").unwrap();
    Order::Evaluate {
        frame: 1,
        text,
        how,
    }
}

const MOVES: [Order; 4] = [
    Order::Continue { thread: 7 },
    Order::Next { thread: 7 },
    Order::StepIn { thread: 7 },
    Order::StepOut { thread: 7 },
];

#[test]
fn the_start_goes_in_order_whenever_launch_is_answered() {
    // Before the adapter takes breakpoints, after they are placed, or after the last request.
    for launched in 0..3 {
        let mut talk = Talk::new();
        talk.breakpoints("/p/a.c", &[3, 8]);
        assert_eq!(talk.waits_for(), ["initialize"]);
        talk.answer(
            "initialize",
            json!({"supportsConfigurationDoneRequest": true}),
        );
        assert_eq!(talk.waits_for(), ["launch"]);
        if launched == 0 {
            talk.answer("launch", Value::Null);
        }
        talk.event("initialized", Value::Null);
        assert_eq!(talk.waits_for().last(), Some(&"setBreakpoints"));
        talk.answer("setBreakpoints", json!({"breakpoints": []}));
        if launched == 1 {
            talk.answer("launch", Value::Null);
        }
        let last = talk.waits_for().split_off(talk.sent.len() - 2);
        assert_eq!(last, ["configurationDone", "threads"]);
        assert_eq!(*talk.course.state(), State::Starting);
        talk.answer("configurationDone", Value::Null);
        if launched == 2 {
            assert_eq!(*talk.course.state(), State::Starting);
            talk.answer("launch", Value::Null);
        }
        // The start does not wait for the threads.
        assert_eq!(*talk.course.state(), State::Running, "{launched}");
        assert_eq!(talk.waits_for(), ["threads"]);
    }
}

#[test]
fn an_adapter_may_take_breakpoints_early_and_wait_for_no_end_of_the_start() {
    let mut talk = Talk::new();
    talk.breakpoints("/p/a.c", &[3]);
    talk.event("initialized", Value::Null);
    assert_eq!(talk.waits_for(), ["initialize"]);
    talk.answer("initialize", Value::Null);
    talk.refuse("setBreakpoints");
    assert_eq!(*talk.course.state(), State::Starting);
    talk.answer("launch", Value::Null);
    assert_eq!(*talk.course.state(), State::Running);
    assert_eq!(talk.waits_for(), [""; 0], "no list is asked for");
    assert!(matches!(&talk.news[..], [News::Placed(_, Err(why))] if why == "no"));
}

#[test]
fn a_program_that_stops_before_the_start_is_through_stands() {
    let mut talk = Talk::new();
    talk.stop(7);
    assert_eq!(*talk.course.state(), State::Starting, "there is none yet");
    talk.answer(
        "initialize",
        json!({"supportsConfigurationDoneRequest": true}),
    );
    talk.event("initialized", Value::Null);
    talk.stop(7);
    talk.answer("configurationDone", Value::Null);
    talk.answer("launch", Value::Null);
    assert_eq!(talk.number(), Some(1));
}

#[test]
fn a_start_that_is_refused_is_over() {
    for refused in ["initialize", "launch", "configurationDone"] {
        let mut talk = Talk::new();
        for command in ["initialize", "launch", "configurationDone"] {
            if command == refused {
                talk.refuse(command);
                break;
            }
            talk.answer(command, json!({"supportsConfigurationDoneRequest": true}));
            talk.event("initialized", Value::Null);
        }
        assert_eq!(
            *talk.course.state(),
            State::Ending(Over::Failed("no".into())),
            "{refused}"
        );
        // One that never answered anything well is asked for nothing more.
        assert_eq!(talk.closed, refused == "initialize");
    }
}

#[test]
fn breakpoints_go_at_once_while_the_program_runs_and_each_file_s_last_are_kept() {
    let mut talk = Talk::new();
    talk.breakpoints("/p/a.c", &[3]);
    talk.breakpoints("/p/a.c", &[4]);
    talk.breakpoints("/p/b.c", &[1]);
    talk.breakpoints("/p/b.c", &[]);
    talk.breakpoints("/p/c.c", &[]);
    talk.answer("initialize", Value::Null);
    talk.event("initialized", Value::Null);
    let sent: Vec<&Value> = (talk.sent.iter())
        .filter(|(_, command, _)| command == "setBreakpoints")
        .map(|(.., arguments)| arguments)
        .collect();
    let only = json!({"source": {"path": at("/p/a.c")}, "breakpoints": [{"line": 5}]});
    assert_eq!(sent, [&only]);

    let mut talk = Talk::running();
    talk.breakpoints("/p/a.c", &[3]);
    talk.answer(
        "setBreakpoints",
        json!({"breakpoints": [{"id": 9, "verified": true, "line": 5}]}),
    );
    let [News::Placed(file, Ok(placed))] = &talk.news[..] else {
        panic!("{:?}", talk.news);
    };
    assert_eq!((file.points()[0].row, placed[0].row), (3, Some(4)));
    // Taking the last away is told too.
    talk.breakpoints("/p/a.c", &[]);
    assert_eq!(talk.waits_for(), ["setBreakpoints"]);
}

#[test]
fn files_past_the_bound_are_told() {
    let mut talk = Talk::new();
    for file in 0..=FILES_MAX {
        talk.breakpoints(&format!("/p/{file}.c"), &[1]);
    }
    assert!(matches!(&talk.news[..], [News::Placed(file, Err(_))]
        if file.path() == at(&format!("/p/{FILES_MAX}.c"))));
    // One that is known may still change.
    talk.breakpoints("/p/0.c", &[2]);
    assert_eq!(talk.news.len(), 1);
}

#[test]
fn a_question_belongs_to_its_stop() {
    let mut talk = Talk::standing();
    talk.order(1, Order::Frames { thread: 7, from: 0 });
    talk.order(2, Order::Threads);
    assert_eq!(talk.waits_for(), ["stackTrace"], "none for another stop");
    talk.order(1, Order::Continue { thread: 7 });
    talk.answer("stackTrace", json!({"stackFrames": []}));
    assert_eq!(talk.news, [], "the program went on");
    talk.order(1, Order::Threads);
    assert_eq!(talk.waits_for(), ["continue"], "nothing while it runs");
    talk.answer("continue", Value::Null);
    talk.stop(7);
    assert_eq!(talk.number(), Some(2));
    talk.order(2, Order::Threads);
    talk.answer("threads", json!({"threads": [{"id": 7, "name": "main"}]}));
    let threads = vec![crate::answer::Thread {
        id: 7,
        name: "main".into(),
    }];
    assert_eq!(
        talk.news,
        [News::Told(Told {
            stop: 2,
            order: Order::Threads,
            answer: Answer::Threads(threads)
        })]
    );
}

#[test]
fn an_answer_with_no_list_failed() {
    let mut talk = Talk::standing();
    for (order, command) in [
        (Order::Threads, "threads"),
        (Order::Frames { thread: 7, from: 0 }, "stackTrace"),
        (Order::Scopes { frame: 1 }, "scopes"),
        (Order::Variables { of: 1, from: 0 }, "variables"),
        (Order::Place { of: 1 }, "locations"),
    ] {
        talk.order(1, order.clone());
        talk.answer(command, Value::Null);
        let told = talk.news.pop();
        assert!(
            matches!(&told, Some(News::Told(told)) if told.order == order
                && matches!(told.answer, Answer::Failed(_))),
            "{told:?}"
        );
    }
}

#[test]
fn one_step_goes_at_a_time_and_a_refused_one_leaves_the_program_where_it_stood() {
    for order in MOVES {
        let mut talk = Talk::standing();
        talk.order(1, order.clone());
        talk.order(1, order.clone());
        assert_eq!(talk.sent.len(), 1, "{order:?}");
        assert_eq!(*talk.course.state(), State::Running);
        let command = talk.sent[0].1.clone();
        talk.refuse(&command);
        assert_eq!(talk.number(), Some(1), "{order:?}");
        assert!(matches!(&talk.news[..], [News::Told(told)]
            if told.answer == Answer::Failed("no".into())));
        // One that stops before its step is answered, or refused, stands at the new stop.
        talk.order(1, order.clone());
        talk.stop(7);
        talk.refuse(&command);
        assert_eq!(talk.number(), Some(2), "{order:?}");
    }
}

#[test]
fn another_thread_that_stops_or_goes_on_does_not_move_the_stop() {
    let mut talk = Talk::standing();
    talk.stop(8);
    talk.event(
        "continued",
        json!({"threadId": 8, "allThreadsContinued": false}),
    );
    assert_eq!(talk.number(), Some(1));
    talk.event(
        "continued",
        json!({"threadId": 7, "allThreadsContinued": false}),
    );
    assert_eq!(*talk.course.state(), State::Running);
}

#[test]
fn a_pause_names_the_last_thread_or_asks_for_one() {
    let mut talk = Talk::running();
    talk.order(0, Order::Pause);
    talk.order(0, Order::Pause);
    assert_eq!(talk.waits_for(), ["threads"], "one at a time");
    talk.answer("threads", json!({"threads": [{"id": 3}, {"id": 4}]}));
    let (_, command, arguments) = &talk.sent[0];
    assert_eq!(
        (command.as_str(), &arguments["threadId"]),
        ("pause", &json!(3))
    );
    talk.answer("pause", Value::Null);
    talk.stop(4);
    talk.order(1, Order::Pause);
    assert_eq!(talk.waits_for(), [""; 0], "it stands");
    talk.order(1, Order::Continue { thread: 4 });
    talk.order(1, Order::Pause);
    assert_eq!(talk.sent[1].2, json!({"threadId": 4}));
    talk.refuse("pause");
    assert!(matches!(&talk.news[..], [News::Told(told)] if told.order == Order::Pause));
}

#[test]
fn questions_are_bounded_and_wait_only_so_long() {
    let mut talk = Talk::standing();
    for of in 0..=ASKS_MAX as i64 {
        talk.order(1, Order::Variables { of, from: 0 });
    }
    assert_eq!((talk.sent.len(), talk.news.len()), (ASKS_MAX, 1));
    let late = talk.sent("variables");
    assert_eq!(talk.course.due(), Some(talk.now + WAITS.answer));
    talk.later(WAITS.answer);
    assert_eq!(talk.news.len(), ASKS_MAX + 1);
    talk.answer_to(late, json!({"variables": []}));
    assert_eq!(talk.news.len(), ASKS_MAX + 1, "too late");
    assert_eq!(talk.number(), Some(1), "the session goes on");
}

#[test]
fn only_what_a_program_can_make_long_has_no_limit() {
    let mut talk = Talk::new();
    talk.later(WAITS.initialize);
    assert!(talk.closed);
    let mut talk = Talk::new();
    talk.answer("initialize", Value::Null);
    talk.later(Duration::from_secs(3600));
    assert_eq!(*talk.course.state(), State::Starting);
    let mut talk = Talk::standing();
    talk.order(1, Order::Next { thread: 7 });
    talk.later(Duration::from_secs(3600));
    assert_eq!(*talk.course.state(), State::Running);
}

#[test]
fn the_end_asks_the_adapter_and_waits_only_so_long() {
    for answered in [true, false] {
        let mut talk = Talk::standing();
        talk.end();
        assert_eq!(talk.waits_for(), ["disconnect"]);
        assert_eq!(talk.sent[0].2["terminateDebuggee"], true);
        // Nothing takes it back.
        talk.stop(7);
        talk.event("continued", Value::Null);
        talk.breakpoints("/p/a.c", &[1]);
        talk.end();
        assert_eq!(talk.sent.len(), 1);
        assert_eq!(*talk.course.state(), State::Ending(Over::Asked));
        assert!(!talk.closed);
        if answered {
            talk.answer("disconnect", Value::Null);
        } else {
            talk.later(WAITS.end);
        }
        assert!(talk.closed);
        talk.course.gone();
        assert_eq!(*talk.course.state(), State::Ended(Over::Asked));
    }
}

#[test]
fn a_program_that_ends_gives_its_code_before_or_after() {
    let exited = |talk: &mut Talk| talk.event("exited", json!({"exitCode": 3}));
    let over = State::Ending(Over::Program(Some(3)));
    let mut talk = Talk::running();
    exited(&mut talk);
    assert_eq!(*talk.course.state(), State::Running);
    talk.event("terminated", Value::Null);
    assert_eq!(*talk.course.state(), over);
    let mut talk = Talk::running();
    talk.event("terminated", Value::Null);
    exited(&mut talk);
    assert_eq!(*talk.course.state(), over);
    // An adapter that never says that the debugging ended.
    let mut talk = Talk::running();
    exited(&mut talk);
    assert_eq!(talk.course.due(), Some(talk.now + WAITS.end));
    talk.later(WAITS.end);
    assert_eq!(*talk.course.state(), over);
}

#[test]
fn an_adapter_that_is_lost_or_out_of_step_ends_the_session() {
    let mut talk = Talk::standing();
    talk.course.lost("gone".into());
    talk.hear();
    assert!(talk.closed);
    assert_eq!(
        *talk.course.state(),
        State::Ending(Over::Failed("gone".into()))
    );
    let mut talk = Talk::standing();
    talk.say(json!({"type": "nothing"}));
    assert!(matches!(
        talk.course.state(),
        State::Ending(Over::Failed(_))
    ));
}

#[test]
fn an_adapter_s_request_is_refused_and_told() {
    let mut talk = Talk::running();
    let ask = json!({"type": "request", "seq": 12, "command": "runInTerminal"});
    talk.say(ask);
    assert_eq!(talk.news, [News::Refused("runInTerminal".into())]);
    assert_eq!(talk.waits_for(), ["runInTerminal"], "the refusal");
    assert_eq!(*talk.course.state(), State::Running);
}

#[test]
fn a_flood_ends_the_session_but_a_program_may_print() {
    let print = json!({"category": "stdout", "output": "x"});
    let mut talk = Talk::running();
    talk.later(FLOOD_WINDOW);
    for _ in 0..=FLOOD_MESSAGES_MAX {
        talk.event("output", print.clone());
    }
    assert_eq!(talk.news.len(), FLOOD_MESSAGES_MAX + 1);
    for _ in 0..FLOOD_MESSAGES_MAX {
        talk.event("module", Value::Null);
    }
    assert_eq!(*talk.course.state(), State::Running);
    talk.event("module", Value::Null);
    assert!(matches!(
        talk.course.state(),
        State::Ending(Over::Failed(_))
    ));
    // The same number over a longer time is none.
    let mut talk = Talk::running();
    for _ in 0..3 {
        talk.later(FLOOD_WINDOW);
        for _ in 0..FLOOD_MESSAGES_MAX {
            talk.event("module", Value::Null);
        }
    }
    assert_eq!(*talk.course.state(), State::Running);
}

#[test]
fn numbers_about_the_adapter_itself_are_not_told() {
    let mut talk = Talk::running();
    talk.event("output", json!({"category": "telemetry", "output": "x"}));
    talk.event("output", json!({"category": "stdout", "output": ""}));
    assert_eq!(talk.news, []);
    talk.event(
        "output",
        json!({"category": "stderr", "output": "\u{1b}[1m"}),
    );
    assert_eq!(
        talk.news,
        [News::Output(OutputKind::ProgramErrors, "\u{1b}[1m".into())]
    );
    talk.event("stopped", json!({"reason": "exception", "text": "a\nb"}));
    let State::Standing(stand) = talk.course.state() else {
        panic!("{:?}", talk.course.state());
    };
    assert_eq!(stand.stopped.why, Why::Exception);
    assert_eq!(stand.stopped.words.as_deref(), Some("a\\nb"));
}
