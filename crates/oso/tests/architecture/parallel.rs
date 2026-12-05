//! One pass over many items on all of the machine's cores. Most checks lex
//! every Rust file in the repository, which in an unoptimized test build takes
//! seconds on one core, so each check makes its pass over the files here. A
//! cache shared between tests would need a `static`, which the checks ban.
//!
//! Must not depend on: the file system or the other checks; it knows nothing
//! of files or rules.

use std::num::NonZero;
use std::panic;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// `f` applied to each of `items`, on as many threads as the machine has
/// cores, with the results in the items' order whatever the order of the work.
/// Each thread takes the next item when it is free, so a few large files do
/// not hold up one thread's share. A panic in `f` reaches the caller as it was.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(items.len());
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return done;
            };
            done.push((index, f(item)));
        }
    };
    let mut results: Vec<(usize, R)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_else(|e| panic::resume_unwind(e)))
            .collect()
    });
    results.sort_unstable_by_key(|&(index, _)| index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::map;

    #[test]
    fn the_results_keep_the_items_order() {
        let items: Vec<usize> = (0..1000).collect();
        let squares = map(&items, |n| n * n);
        assert_eq!(squares, items.iter().map(|n| n * n).collect::<Vec<_>>());
        assert_eq!(map(&[] as &[u8], |n| *n), Vec::<u8>::new());
    }

    #[test]
    #[should_panic(expected = "item 7")]
    fn a_panic_keeps_its_message() {
        let items: Vec<usize> = (0..10).collect();
        map(&items, |&n| assert!(n != 7, "item {n}"));
    }
}
