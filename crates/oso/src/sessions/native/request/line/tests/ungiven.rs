//! The line of a request whose input oso was not given whole (ADR 0341, step 6.7).
//!
//! Must not depend on: the app.

use super::*;

#[test]
fn a_request_that_may_only_be_denied_offers_no_allow() {
    let block = Block::ungiven("shell", crate::sessions::driver::event::call::Kind::Run);
    let all = (Reading::new(&block), block);
    for (point, keys) in [
        (Point::Line, "[n] N"),
        (Point::Composer, "[C-c d] C-c D"),
        (Point::Elsewhere, "[C-c C-j]"),
    ] {
        let said = line(&all.1, &all.0, Says { point, ..HERE }, 80);
        assert_eq!(lit(&said), keys, "{}", said.shown.text);
        assert!(!said.shown.text.contains("allow"), "{}", said.shown.text);
    }
}
