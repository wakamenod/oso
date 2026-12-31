//! Tests of what counts as an emulator that listens where curl calls it.
//!
//! Must not depend on: `lsof`, whose words are written here; `tests/emulator.rs` has the real one.

use oso_platform::process::Carried;

use super::*;
use crate::emulator::tests::{TOKEN, found};

#[test]
fn only_its_own_process_on_the_address_that_is_called_gives_the_token() {
    let found = found();
    let pid = std::process::id();
    let of = |code, wrote: &str| Reached::of(&found, code, wrote).map(|its| its.token().to_owned());
    let listens = |at: &str| of(Some(0), &format!("p{pid}\nf9\nn{at}\n"));
    assert_eq!(listens("127.0.0.1:8554"), Ok(TOKEN.into()));
    assert_eq!(
        listens("[::1]:8554\nf10\nn127.0.0.1:8554"),
        Ok(TOKEN.into())
    );
    for at in [
        "[::1]:8554",
        "*:8554",
        "127.0.0.1:85540",
        "127.0.0.1:855",
        "127.0.0.11:8554",
        "192.0.2.1:8554",
        "",
    ] {
        assert_eq!(listens(at), Err(Unreached::Elsewhere), "{at}");
    }
    let here = "f9\nn127.0.0.1:8554\n";
    assert_eq!(of(Some(1), ""), Err(Unreached::Nowhere));
    for (code, wrote) in [
        (Some(0), String::new()),
        (Some(0), here.to_owned()),
        (Some(0), format!("p{}\n{here}", pid + 1)),
        (Some(0), format!("p{pid}\n{here}p{}\n{here}", pid + 1)),
        (Some(1), format!("p{pid}\n{here}")),
        (None, format!("p{pid}\n{here}")),
        (None, String::new()),
    ] {
        assert_eq!(of(code, &wrote), Err(Unreached::Unsure), "{code:?} {wrote}");
    }
}

#[test]
fn a_number_that_is_another_processs_by_now_gives_nothing() {
    let mut found = found();
    let before = found.process.started() - std::time::Duration::from_secs(5);
    found.process = Carried::new(std::process::id(), before);
    let wrote = format!("p{}\nf9\nn127.0.0.1:8554\n", std::process::id());
    let reached = Reached::of(&found, Some(0), &wrote);
    assert_eq!(reached.unwrap_err(), Unreached::Unsure);
}
