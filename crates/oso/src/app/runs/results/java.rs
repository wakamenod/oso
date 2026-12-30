//! Where a test of Java's or Kotlin's failed, by the calls that its tool writes below it (ADR 0361, step 7d).
//!
//! Must not depend on: which tool wrote them, the file system, threads or processes.
//!
//! - The first call in the test's own class counts: a test that fails in a helper is still that test.
//! - A class may have a name of its own in the output, by which no call is known. Then the first call in none of the
//!   libraries that tests are written with counts.

use regex::Regex;

use super::Failure;
use crate::app::runs::read::{JAVA_CALL, java_call};

const LIBRARIES: [&str; 9] = [
    "java.",
    "javax.",
    "jdk.",
    "junit.",
    "kotlin.",
    "org.assertj.",
    "org.hamcrest.",
    "org.junit.",
    "org.opentest4j.",
];

/// A failure whose words come.
#[derive(Debug)]
pub(super) struct Told {
    pub(super) failure: Failure,
    /// Whether its place is in the test's own class.
    own: bool,
}

impl Told {
    pub(super) fn new(failure: Failure) -> Self {
        let own = false;
        Self { failure, own }
    }
}

/// Reads the calls.
#[derive(Debug)]
pub(super) struct Calls(Option<Regex>);

impl Default for Calls {
    fn default() -> Self {
        Self(Regex::new(JAVA_CALL).ok())
    }
}

impl Calls {
    /// Takes the place that the call in `line` names if it is a better one than that of `told`. `is_own` says of a
    /// class, with its package and without those in it, whether it is the test's.
    pub(super) fn read(&self, line: &str, told: &mut Told, is_own: impl Fn(&str, &str) -> bool) {
        if told.own {
            return;
        }
        let call = (self.0.as_ref()).and_then(|call| call.captures(line));
        let Some(call) = call.as_ref().and_then(java_call) else {
            return;
        };
        let outer = call.class.split('$').next().unwrap_or_default();
        told.own = is_own(&told.failure.name, outer);
        let of_library = LIBRARIES.iter().any(|of| call.class.starts_with(of));
        if told.own || (told.failure.place.is_none() && !of_library) {
            told.failure.place = Some((call.path(), call.line, None));
        }
    }
}
