//! A build's processes, and their end (ADR 0360, step 6): Xcode's build service, its compilers and
//! `ibtoold` each lead a process group of their own, so ending the build's own group leaves them.
//!
//! Must not depend on: the editor, or what the processes run. It waits for nothing: who runs the
//! build asks it again and again, and reaps the build itself.
//!
//! - **Known by descent alone,** never by a name, as the person's own Xcode runs the same programs.
//!   While the build runs, its children and theirs are looked for every [`LOOK`], and each is kept
//!   with when it started ([`Carried::children`]).
//! - One whose parent ended between two looks was never seen. It is left, and nothing is guessed.
//! - **The build is asked to stop first,** then what still runs, each alone. [`Carried`] proves each
//!   once more just before a signal: a number that is another process's by now gets none.

use std::collections::HashSet;
use std::io;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::{Carried, Signal};

/// How often the processes are looked for while the build runs.
const LOOK: Duration = Duration::from_millis(250);
/// How long the build itself has to end what it started, after `SIGINT`.
const ASKED: Duration = Duration::from_secs(1);
/// How long what still runs has between `SIGTERM` and `SIGKILL`.
const GRACE: Duration = Duration::from_secs(5);
/// How long one that got `SIGKILL` is waited for.
const LAST: Duration = Duration::from_secs(1);
/// The most processes known at once.
const MAX_KNOWN: usize = 1000;

/// A build's processes: the one oso started, and what descends from it.
pub(super) struct Family {
    build: Carried,
    /// The others that ran as they were last looked at.
    others: Vec<Carried>,
    looked: Option<Instant>,
    /// Since when it is ended.
    ending: Option<Instant>,
    /// Which got `SIGTERM`, and which `SIGKILL`.
    asked: HashSet<(u32, SystemTime)>,
    killed: HashSet<(u32, SystemTime)>,
}

impl Family {
    /// That of `build`, which oso just started and has not reaped.
    pub(super) fn of(build: Carried) -> Self {
        Self {
            build,
            others: Vec::new(),
            looked: None,
            ending: None,
            asked: HashSet::new(),
            killed: HashSet::new(),
        }
    }

    /// Looks for new ones, if it is time to: while it is ended, each time.
    pub(super) fn look(&mut self, now: Instant) {
        let early = |at: Instant| now.duration_since(at) < LOOK;
        if self.ending.is_some() || !self.looked.is_some_and(early) {
            self.looked = Some(now);
            self.look_now();
        }
    }

    fn look_now(&mut self) {
        let before = std::mem::take(&mut self.others);
        let mut known: HashSet<u32> = before.iter().map(Carried::id).collect();
        known.insert(self.build.id());
        // Each is followed too, the new ones after the others.
        let mut next: Vec<Carried> = vec![self.build];
        next.extend(before);
        let mut at = 0;
        while let Some(&one) = next.get(at) {
            at += 1;
            match one.children() {
                Ok(children) => {
                    for child in children {
                        if next.len() < MAX_KNOWN && known.insert(child.id()) {
                            next.push(child);
                        }
                    }
                }
                // Its number may be a new one's, found below another.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    known.remove(&one.id());
                    continue;
                }
                Err(e) => log::debug!("the children of a build's process are not listed: {e}"),
            }
            if one != self.build {
                self.others.push(one);
            }
        }
    }

    /// Begins to end it: `SIGINT` to the build alone.
    pub(super) fn end(&mut self, now: Instant) {
        if self.ending.is_none() {
            self.look_now();
            self.ending = Some(now);
            let _ = self.build.signal(Signal::Interrupt);
        }
    }

    /// Begins to end what a build that ended by itself left: at once, as there is nobody to ask first.
    pub(super) fn end_rest(&mut self, now: Instant) {
        self.ending
            .get_or_insert(now.checked_sub(ASKED).unwrap_or(now));
    }

    /// Goes on ending it, and says whether nothing of it runs any more, or no signal is left to send.
    pub(super) fn ended(&mut self, now: Instant) -> bool {
        let Some(since) = self.ending else {
            return false;
        };
        self.look(now);
        let runs: Vec<Carried> = self.running();
        if runs.is_empty() {
            return true;
        }
        let passed = now.duration_since(since);
        for one in &runs {
            let its = (one.id(), one.started());
            if passed >= ASKED && self.asked.insert(its) {
                let _ = one.signal(Signal::Terminate);
            }
            if passed >= ASKED + GRACE && self.killed.insert(its) {
                let _ = one.signal(Signal::Kill);
            }
        }
        if passed >= ASKED + GRACE + LAST {
            log::warn!("{} processes of a preview's build did not end", runs.len());
            return true;
        }
        false
    }

    /// Asks all of it to end at oso's exit, waiting for nothing.
    pub(super) fn leave(&mut self) {
        self.look_now();
        let _ = self.build.signal(Signal::Interrupt);
        for one in self.running() {
            let _ = one.signal(Signal::Terminate);
        }
    }

    /// Those of it that run now.
    fn running(&self) -> Vec<Carried> {
        (std::iter::once(&self.build).chain(&self.others))
            .filter(|one| one.runs().unwrap_or(false))
            .copied()
            .collect()
    }
}

#[cfg(test)]
mod tests;
