//! The searches oso asks for, on a thread of their own (ADR 0357, step 5), so that the picture, touch
//! and keys go on meanwhile.
//!
//! Must not depend on: how a search goes, or how the device is asked.
//!
//! - One search counts at a time, by its number. Whoever reads the channel says which, so one that
//!   nobody wants any more ends after its question under way, whatever else hangs.
//! - What was found stays, with its service, until oso leaves it or asks for another: the look
//!   before a tap needs it.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use oso_device::message::{NoElements, PART_PLACES, Part, Told};

use crate::search::{Fault, Found, Service, search, still};

/// Which search counts: its number and 1, or 0.
#[derive(Clone, Default)]
pub(crate) struct Current(Arc<AtomicU64>);

impl Current {
    pub(crate) fn is_now(&self, search: u32) {
        self.0.store(u64::from(search) + 1, Ordering::Release);
    }

    /// This one counts no more.
    pub(crate) fn leaves(&self, search: u32) {
        let its = u64::from(search) + 1;
        let _ = (self.0).compare_exchange(its, 0, Ordering::AcqRel, Ordering::Acquire);
    }

    /// None counts any more.
    pub(crate) fn ends(&self) {
        self.0.store(0, Ordering::Release);
    }

    fn is(&self, search: u32) -> bool {
        self.0.load(Ordering::Acquire) == u64::from(search) + 1
    }
}

pub(crate) enum Job {
    Search(u32, Result<Box<dyn Service>, NoElements>),
    Look { search: u32, at: u16 },
    Leave(u32),
}

/// Starts the thread. It tells oso by `tell`, and ends with the last sender. `held` is dropped as it
/// ends, also when it panics.
pub(crate) fn start(
    current: Current,
    tell: impl Fn(&Told) + Send + 'static,
    held: impl Send + 'static,
) -> io::Result<Sender<Job>> {
    let (send, jobs) = channel();
    std::thread::Builder::new().spawn(move || {
        let _held = held;
        run(&jobs, &current, &tell);
    })?;
    Ok(send)
}

fn run(jobs: &Receiver<Job>, current: &Current, tell: &impl Fn(&Told)) {
    let mut kept: Option<(u32, Box<dyn Service>, Found)> = None;
    for job in jobs {
        match job {
            Job::Search(number, service) => {
                kept = None;
                let stopped = || !current.is(number);
                let found = service.and_then(|mut service| {
                    let found = search(&mut *service, &stopped).map_err(why)?;
                    Ok((service, found))
                });
                if stopped() {
                    continue;
                }
                let told = |part| {
                    tell(&Told::Elements {
                        search: number,
                        part,
                    });
                };
                match found {
                    Ok((service, found)) => {
                        parts(&found).into_iter().for_each(told);
                        kept = Some((number, service, found));
                    }
                    Err(why) => told(Part::None(why)),
                }
            }
            Job::Look { search, at } => {
                let stopped = || !current.is(search);
                let its = kept.as_mut().filter(|(number, ..)| *number == search);
                // With nothing found there is no place to look at.
                let there = its.map_or(Ok(false), |(_, service, found)| {
                    still(&mut **service, found, at, &stopped)
                });
                if !stopped() {
                    let there = there.ok();
                    tell(&Told::Still { search, at, there });
                }
            }
            Job::Leave(search) => drop(kept.take_if(|(number, ..)| *number == search)),
        }
    }
}

fn why(fault: Fault) -> NoElements {
    match fault {
        Fault::Busy => NoElements::Busy,
        // Nobody is told of one that was stopped.
        Fault::Silent | Fault::Stopped => NoElements::Silent,
    }
}

/// What was found, as it goes to oso.
fn parts(found: &Found) -> Vec<Part> {
    let places = found.places();
    let mut parts: Vec<_> = (places.chunks(PART_PLACES))
        .map(|places| Part::More(places.to_vec()))
        .collect();
    let last = match parts.pop() {
        Some(Part::More(places)) => places,
        _ => Vec::new(),
    };
    parts.push(Part::Last {
        places: last,
        whole: found.whole,
        moved: found.moved,
    });
    parts
}
