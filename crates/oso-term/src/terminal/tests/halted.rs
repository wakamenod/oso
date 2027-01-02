//! A terminal whose program is halted for a debugger, which `SIGCONT` plays here (ADR 0371).
//!
//! Must not depend on: a debugger.

use oso_platform::process::start_time;

use super::super::HeldNumber;
use super::*;
use crate::event::End;

fn halted(start: Start) -> (Seen, HeldNumber) {
    let (tx, woken) = mpsc::channel();
    let wake = Box::new(move || {
        let _ = tx.send(());
    });
    let (terminal, held) = Terminal::start_halted(start, wake).expect("start");
    (Seen::of(terminal, woken), held)
}

/// Sends the process `number`, a child of this one, `signal` by the shell.
fn sends(signal: &str, number: u32) {
    let mut sent = Seen::start(sh(&format!("kill -{signal} {number}")));
    sent.until(|seen| {
        seen.events
            .iter()
            .any(|event| matches!(event, Event::Ended(_)))
    });
}

fn is_over(seen: &Seen) -> bool {
    (seen.events.iter()).any(|event| matches!(event, Event::Ended(End::Exited(_))))
}

fn is_gone(number: u32, began: std::time::SystemTime) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while start_time(number).ok().flatten() == Some(began) {
        assert!(Instant::now() < deadline, "{number} is there");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn it_runs_nothing_until_a_debugger_sets_it_going() {
    let (mut seen, held) = halted(sh("echo ready; read line; echo got $line; read line"));
    let number = seen.terminal.wait_started(Duration::from_secs(10)).unwrap();
    // What is typed meanwhile waits for it.
    seen.terminal.send(b"early\r".to_vec()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    seen.take();
    assert!(
        !seen.screen.iter().any(|row| row.contains("ready")),
        "{:?}",
        seen.screen
    );
    drop(held);
    sends("CONT", number);
    seen.until(|seen| seen.screen.iter().any(|row| row.contains("got early")));
    seen.terminal.send(b"\r".to_vec()).unwrap();
    seen.until(is_over);
}

#[test]
fn the_number_of_one_that_ended_is_held_until_it_is_let_go() {
    let (mut seen, held) = halted(sh("echo ready"));
    let number = seen.terminal.wait_started(Duration::from_secs(10)).unwrap();
    sends("KILL", number);
    std::thread::sleep(Duration::from_millis(500));
    seen.take();
    assert!(!is_over(&seen), "its end was asked for: {:?}", seen.events);
    assert_eq!(seen.terminal.pid(), Some(number));
    drop(held);
    seen.until(is_over);
    assert_eq!(seen.terminal.pid(), None);
}

#[test]
fn a_held_one_ends_with_its_terminal() {
    // One that is deaf to a hang-up would be so only once it ran.
    let (seen, held) = halted(sh("trap '' HUP TERM; sleep 600"));
    let number = seen.terminal.wait_started(Duration::from_secs(10)).unwrap();
    let began = start_time(number).unwrap().unwrap();
    drop(seen);
    drop(held);
    is_gone(number, began);
}

#[test]
fn one_that_does_not_start_is_told() {
    let nowhere = Start {
        cwd: Some("/nowhere/at/all".into()),
        ..sh("echo ready")
    };
    let (mut seen, _held) = halted(nowhere);
    assert_eq!(seen.terminal.wait_started(Duration::from_secs(10)), None);
    seen.until(|seen| {
        (seen.events.iter()).any(|event| matches!(event, Event::Ended(End::Failed(_))))
    });
}
