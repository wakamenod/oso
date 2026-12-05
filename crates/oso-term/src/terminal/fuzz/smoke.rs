//! The fuzz target's smoke run in `just test`: 500 inputs of seed `0x5eed`, in blocks of
//! [`BLOCK`], each on a fresh terminal, so that each block is a test of its own and they run
//! side by side.
//!
//! Must not depend on: the thread or a PTY; it drives the engine directly.

use std::ops::Range;

use super::{BLOCK, Driver, input, scrollback};

/// Feeds the inputs of `iterations`, one block, to a fresh terminal.
fn block(iterations: Range<u64>) {
    let mut driver = Driver::new(scrollback(iterations.start));
    // The library oso links is the patched one: each terminal knows its count.
    assert!(driver.engine.plain_copies().0.is_some());
    for iteration in iterations {
        driver.run(input(0x5eed, iteration, true));
    }
    assert!(driver.engine.plain_copies().0.is_some());
}

#[test]
fn first_block() {
    block(0..BLOCK);
}

#[test]
fn second_block() {
    block(BLOCK..2 * BLOCK);
}

#[test]
fn last_block() {
    block(2 * BLOCK..500);
}
