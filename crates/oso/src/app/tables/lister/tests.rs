//! Tests of which list is still wanted, and that what is not stops (ADR 0384, step 7).
//!
//! Must not depend on: the rest of the app.

use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::csv::Separator;
use oso_core::editor::Editor;

use super::*;

/// Far longer than any of it takes.
const LONG: Duration = Duration::from_secs(60);

/// An editor with the tables `texts`, each asked to be sorted by its first column: the lists and what the editor asks of
/// the host.
fn sorted<const N: usize>(texts: [&str; N]) -> (Editor, [(BufferId, ListAsk); N]) {
    let mut editor = Editor::default();
    let asks = texts.map(|text| {
        let mut table = Buffer::from_text("a.csv", text);
        assert!(table.set_mode(Mode::Csv) && table.choose_separator(Some(Separator::Comma)));
        let table = editor.add_buffer(table);
        editor.show(table);
        editor.sort_rows().unwrap();
        let (list, ask) = editor.take_list_asks().pop().unwrap();
        (list, ask.unwrap())
    });
    (editor, asks)
}

/// The text of `list` once the editor took `answer` in.
fn shown(editor: &mut Editor, answer: Answer) -> String {
    let list = answer.list;
    editor.rows_listed(list, answer.rows);
    editor.buffer(list).unwrap().text().to_string()
}

fn channel() -> (Sender<Answer>, Receiver<Answer>) {
    mpsc::channel()
}

fn to(answers: &Sender<Answer>) -> impl FnOnce(Answer) + Send + 'static {
    let answers = answers.clone();
    move |answer| answers.send(answer).unwrap()
}

/// Work that goes on until it is told to stop, and says when it began.
fn until_stopped(
    began: &Sender<()>,
) -> impl FnOnce(&dyn Fn() -> bool) -> Result<TableRows, NotListed> + Send + 'static {
    let began = began.clone();
    move |stop| {
        began.send(()).unwrap();
        while !stop() {
            thread::yield_now();
        }
        Err(NotListed::Stopped)
    }
}

#[test]
fn a_list_is_made_and_taken_once() {
    let (mut editor, [(list, ask)]) = sorted(["n\n2\n1\n"]);
    let mut lister = Lister::default();
    let (send, answers) = channel();
    lister.ask(list, ask, to(&send)).unwrap();
    let answer = lister.take(answers.recv_timeout(LONG).unwrap()).unwrap();
    assert!(lister.jobs.is_empty());
    assert_eq!(shown(&mut editor, answer), "n\n1\n2\n");
}

/// A new order stops the old one, whose answer comes and is not taken; another list's goes on.
#[test]
fn asking_anew_drops_what_was_asked_before() {
    let (mut editor, [(list, ask), (other, others)]) = sorted(["n\n2\n1\n", "n\n4\n3\n"]);
    let mut lister = Lister::default();
    let ((send, answers), (began, begins)) = (channel(), mpsc::channel());
    lister
        .ask_work(list, until_stopped(&began), to(&send))
        .unwrap();
    begins.recv_timeout(LONG).unwrap();
    lister.ask(other, others, to(&send)).unwrap();
    lister.ask(list, ask, to(&send)).unwrap();
    let mut taken = [(); 3].map(|()| lister.take(answers.recv_timeout(LONG).unwrap()));
    assert!(taken[0].is_none());
    let mut next = |at: usize| shown(&mut editor, taken[at].take().unwrap());
    assert_eq!([next(1), next(2)], ["n\n3\n4\n", "n\n1\n2\n"]);
}

/// A killed buffer's work stops, and what had been finished by then is not taken.
#[test]
fn what_comes_after_the_buffer_is_gone_is_not_taken() {
    let (_, [(list, ask), (other, _)]) = sorted(["n\n2\n1\n", "n\n4\n3\n"]);
    let mut lister = Lister::default();
    let ((send, answers), (began, begins)) = (channel(), mpsc::channel());
    lister.ask(list, ask, to(&send)).unwrap();
    let finished = answers.recv_timeout(LONG).unwrap();
    assert!(finished.rows.is_ok());
    lister.drop_of(list);
    assert!(lister.take(finished).is_none());
    lister
        .ask_work(other, until_stopped(&began), to(&send))
        .unwrap();
    begins.recv_timeout(LONG).unwrap();
    lister.drop_of(other);
    let stopped = answers.recv_timeout(LONG).unwrap();
    assert_eq!(stopped.rows.as_ref().unwrap_err(), &NotListed::Stopped);
    assert!(lister.take(stopped).is_none());
}

/// However fast one asks, one works at a time, and those dropped before their turn do not begin.
#[test]
fn one_works_at_a_time() {
    let (_, [(list, _)]) = sorted(["n\n1\n"]);
    let mut lister = Lister::default();
    let ((send, answers), (began, begins)) = (channel(), mpsc::channel());
    let (at_once, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    for asked in 0..20 {
        let (at_once, most) = (Arc::clone(&at_once), Arc::clone(&most));
        let work = until_stopped(&began);
        let counted = move |stop: &dyn Fn() -> bool| {
            most.fetch_max(at_once.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            let rows = work(stop);
            at_once.fetch_sub(1, Ordering::SeqCst);
            rows
        };
        lister.ask_work(list, counted, to(&send)).unwrap();
        if asked == 0 {
            begins.recv_timeout(LONG).unwrap();
        }
    }
    begins.recv_timeout(LONG).unwrap();
    drop(lister);
    for _ in 0..20 {
        answers.recv_timeout(LONG).unwrap();
    }
    assert_eq!(most.load(Ordering::SeqCst), 1);
}
