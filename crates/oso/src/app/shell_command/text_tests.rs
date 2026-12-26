//! Tests of how a shell command's output is shown and its end said (ADR 0261).
//!
//! Must not depend on: the editor, threads or processes.

use super::{
    Decoder, End, MAX_LINE, async_end_line, async_end_said, exit_said, holds_handover, no_output,
    one_line,
};

#[test]
fn output_is_cleaned_as_the_git_log_cleans_it() {
    let mut decoder = Decoder::default();
    let mut out = decoder.feed(b"\x1b[31mred\x1b[0m\r\n10%\r50%\r100%\nbell\x07 tab\t\n");
    out.push_str(&decoder.finish());
    assert_eq!(out, "red\n100%\nbell tab\t\n");
}

#[test]
fn a_character_split_between_reads_is_joined_and_bad_bytes_replaced() {
    let mut decoder = Decoder::default();
    let euro = "€".as_bytes();
    let mut out = decoder.feed(&euro[..1]);
    out.push_str(&decoder.feed(&euro[1..]));
    out.push_str(&decoder.feed(b"\xff\n"));
    assert_eq!(out, "€\u{fffd}\n");
}

#[test]
fn the_last_line_not_ended_is_given_at_the_end() {
    let mut decoder = Decoder::default();
    assert_eq!(decoder.feed(b"no newline"), "");
    assert_eq!(decoder.finish(), "no newline\n");
    assert_eq!(decoder.finish(), "");
}

#[test]
fn a_very_long_line_is_broken() {
    let mut decoder = Decoder::default();
    let mut out = String::new();
    let piece = vec![b'x'; 8192];
    for _ in 0..20 {
        out.push_str(&decoder.feed(&piece));
    }
    out.push_str(&decoder.feed(b"\n"));
    out.push_str(&decoder.finish());
    assert_eq!(out.len() - out.matches('\n').count(), 20 * 8192);
    assert!(out.split('\n').all(|line| line.len() <= MAX_LINE));
    assert!(out.matches('\n').count() >= 3);
}

#[test]
fn what_m_bang_says_of_no_output_one_line_and_a_failure() {
    assert_eq!(
        no_output(&End::Code(0)).unwrap(),
        "(Shell command succeeded with no output)"
    );
    assert_eq!(
        no_output(&End::Code(2)).unwrap(),
        "(Shell command failed with code 2 and no output)"
    );
    assert_eq!(
        no_output(&End::Signal("SIGTERM".into())).unwrap(),
        "(Shell command killed by signal SIGTERM)"
    );
    assert_eq!(one_line("/w/oso\n"), Some("/w/oso"));
    assert_eq!(one_line("a\nb\n"), None);
    assert_eq!(one_line(&"x".repeat(1025)), None);
    assert_eq!(exit_said(&End::Code(0)), "");
    assert_eq!(exit_said(&End::Code(1)), "  (exit 1)");
}

#[test]
fn what_m_and_says_as_it_ends() {
    assert_eq!(async_end_line(&End::Code(0)), "Process finished\n");
    assert_eq!(
        async_end_line(&End::Code(3)),
        "Process exited abnormally with code 3\n"
    );
    assert_eq!(
        async_end_said("make all", &End::Code(0)),
        "make all: finished."
    );
    let long = "y".repeat(80);
    let said = async_end_said(&long, &End::Code(1));
    assert_eq!(
        said,
        format!("{}…: exited abnormally with code 1.", "y".repeat(60))
    );
}

#[test]
fn a_handover_s_refusal_names_the_keys_that_stop_each_kind() {
    assert_eq!(
        holds_handover("*Async Shell Command*", ""),
        "cannot hand over: a shell command runs in *Async Shell Command*; C-c C-c or C-x k there \
         stops it"
    );
    assert_eq!(
        holds_handover("", "*run: shop*"),
        "cannot hand over: a run goes on in *run: shop*; C-c C-k or C-x k there stops it"
    );
    assert_eq!(
        holds_handover("*A*", "*run: b*"),
        "cannot hand over: a shell command runs in *A*; C-c C-c or C-x k there stops it, and a run \
         goes on in *run: b*; C-c C-k or C-x k there stops it"
    );
}
