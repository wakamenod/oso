//! A link's cut, over a socket pair: oso reads the end of the bridge's lines at once, and the
//! call waiting ends while oso still holds its end open.
//!
//! Must not depend on: a running oso; the test plays oso on the pair's other end.

use std::io::{BufRead, BufReader, Read};
use std::thread;
use std::time::Instant;

use oso_platform::control::ControlStream;
use serde_json::json;

use super::super::Link;
use super::{LOOK_AGAIN, SocketLink};

#[test]
fn a_cut_ends_the_call_and_oso_reads_the_end() {
    let (ours, oso) = ControlStream::pair().unwrap();
    let mut link = SocketLink::over(ours).unwrap();
    let close = link.closer().unwrap();
    let call = thread::spawn(move || link.call("ping", json!({})).map_err(|e| e.message()));
    let mut oso = BufReader::new(oso);
    let mut request = String::new();
    oso.read_line(&mut request).unwrap();
    assert!(request.contains("\"ping\""), "{request}");

    let cut = Instant::now();
    close();
    let mut rest = Vec::new();
    assert_eq!(oso.read_to_end(&mut rest).unwrap(), 0, "oso reads the end");
    let ended = call.join().unwrap();
    assert!(ended.is_err(), "{ended:?}");
    // At its read's next look, with oso's end still open.
    assert!(cut.elapsed() < LOOK_AGAIN * 4, "{:?}", cut.elapsed());
    drop(oso);
}
