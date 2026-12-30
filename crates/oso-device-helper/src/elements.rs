//! The searches oso asks for, on a thread of their own (ADR 0357, step 5), so that the picture, touch
//! and keys go on meanwhile, the looks of an agent's (step 7), and the look before its act and its text (step 8).
//!
//! Must not depend on: how a search goes, or how the device is asked.
//!
//! - One search counts at a time, by its number. Whoever reads the channel says which, so one that
//!   nobody wants any more ends after its question under way, whatever else hangs.
//! - What was found stays, with its service, until oso leaves it or asks for another: the look
//!   before a tap needs it.
//! - The person comes first. Their search or their look ends an agent's look, which never changes what
//!   theirs found. The question it leaves is waited for, so that theirs finds a free service.
//! - What an agent's look found stays too, until oso leaves it or an agent looks again. The person's
//!   search ends only the look before an act, so that oso asks again.
//! - A text of an agent's ends with anything the person does on the device, and when oso says so. What
//!   came of its keys before the last part goes with the look.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use oso_device::message::{
    Asked, Keys, MAX_KEYS, NamesPart, NoElements, PART_PLACES, Part, TextOver, Told, Typed,
};

use crate::search::{
    Fault, Found, Hand, Kept, Service, Stops, names, search, still, still_named, types,
};

/// How long the person's search waits for the question an agent's look left.
const SETTLES: Duration = Duration::from_millis(500);

/// Which search, which look of an agent's, which look before its act and which text of its count, as the
/// channel's reader hears it.
#[derive(Clone, Default)]
pub(crate) struct Counts {
    search: Current,
    look: Current,
    act: Current,
    /// The text is still wanted.
    text: Current,
    /// The person did nothing on the device since it began.
    alone: Current,
}

impl Counts {
    pub(crate) fn hears(&self, asked: Asked) {
        match asked {
            Asked::Elements { search } => {
                self.person_looks();
                self.search.is_now(search);
            }
            Asked::Still { .. } => self.person_looks(),
            Asked::Leave { search } => self.search.leaves(search),
            Asked::Names { look } => {
                self.act.ends();
                self.look.is_now(look);
            }
            Asked::LeaveNames { look } => {
                self.act.leaves(look);
                self.look.leaves(look);
            }
            Asked::NameStill { look, .. } => self.act.is_now(look),
            Asked::Touch { .. } | Asked::Press(_) | Asked::Key(_) => self.person_acts(),
            Asked::Type { look, .. } => {
                self.alone.is_now(look);
                self.text.is_now(look);
            }
            Asked::StopTyping { look, person } => {
                if person {
                    self.alone.leaves(look);
                }
                self.text.leaves(look);
            }
            _ => {}
        }
    }

    /// None of an agent's counts any more.
    fn person_looks(&self) {
        self.look.ends();
        self.act.ends();
        self.person_acts();
    }

    /// Nor does a text.
    fn person_acts(&self) {
        self.alone.ends();
        self.text.ends();
    }

    /// None counts any more.
    pub(crate) fn ends(&self) {
        self.search.ends();
        self.person_looks();
    }
}

/// The one that counts: its number and 1, or 0.
#[derive(Clone, Default)]
struct Current(Arc<AtomicU64>);

impl Current {
    fn is_now(&self, search: u32) {
        self.0.store(u64::from(search) + 1, Ordering::Release);
    }

    /// This one counts no more.
    fn leaves(&self, search: u32) {
        let its = u64::from(search) + 1;
        let _ = (self.0).compare_exchange(its, 0, Ordering::AcqRel, Ordering::Acquire);
    }

    fn ends(&self) {
        self.0.store(0, Ordering::Release);
    }

    fn is(&self, search: u32) -> bool {
        self.0.load(Ordering::Acquire) == u64::from(search) + 1
    }
}

pub(crate) enum Job {
    Search(u32, Result<Box<dyn Service>, NoElements>),
    Look {
        search: u32,
        at: u16,
    },
    Leave(u32),
    Names(u32, Result<Box<dyn Service>, NoElements>),
    /// Before an agent's act on the thing `at` of its look.
    NameLook {
        look: u32,
        at: u16,
    },
    LeaveNames(u32),
    /// More keys for the thing `at` of an agent's look, which are typed with the `last`.
    Type {
        look: u32,
        at: u16,
        last: bool,
        keys: Keys,
    },
}

/// Starts the thread, for the search and the look that count. It tells oso by `tell`, and ends with
/// the last sender. A text goes to the device by `hand`. `held` is dropped as it ends, also when it
/// panics.
pub(crate) fn start(
    counts: Counts,
    tell: impl Fn(&Told) + Send + 'static,
    mut hand: impl Hand + Send + 'static,
    held: impl Send + 'static,
) -> io::Result<Sender<Job>> {
    let (send, jobs) = channel();
    std::thread::Builder::new().spawn(move || {
        let _held = held;
        run(&jobs, &counts, &tell, &mut hand);
    })?;
    Ok(send)
}

fn run(jobs: &Receiver<Job>, counts: &Counts, tell: &impl Fn(&Told), hand: &mut dyn Hand) {
    let mut kept: Option<(u32, Box<dyn Service>, Found)> = None;
    let mut named: Option<Named> = None;
    let mut text = Text::default();
    for job in jobs {
        match job {
            Job::Search(number, service) => {
                kept = None;
                let stopped = || !counts.search.is(number);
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
                let stopped = || !counts.search.is(search);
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
            Job::Names(look, service) => {
                drop(named.take());
                let (parts, found) = look_for_names(service, &|| !counts.look.is(look));
                named = found.map(|(service, kept)| Named {
                    look,
                    service,
                    kept,
                });
                for part in parts {
                    tell(&Told::Names { look, part });
                }
            }
            Job::NameLook { look, at } => {
                let stopped = || !counts.act.is(look);
                let its = named.as_mut().filter(|its| its.look == look);
                let there = its.map_or(Ok(false), |its| its.is_there(at, &stopped)).ok();
                tell(&Told::NameStill { look, at, there });
            }
            Job::LeaveNames(look) => drop(named.take_if(|its| its.look == look)),
            Job::Type {
                look,
                at,
                last,
                keys,
            } => {
                text.takes(look, &keys);
                if last {
                    let keys = std::mem::take(&mut text).keys;
                    let its = named.as_mut().filter(|its| its.look == look);
                    let how =
                        its.map_or(TextOver::NoFocus, |its| its.types(at, &keys, counts, hand));
                    tell(&Told::TextOver { look, how });
                }
            }
        }
    }
}

/// What an agent's look found, and who is asked about it.
struct Named {
    look: u32,
    service: Box<dyn Service>,
    kept: Kept,
}

impl Named {
    /// Whether its thing `at` is still there.
    fn is_there(&mut self, at: u16, stopped: &dyn Fn() -> bool) -> Result<bool, Fault> {
        let there = still_named(&mut *self.service, &self.kept, at, stopped);
        if stopped() {
            self.service.settles(self.service.now() + SETTLES);
            return Err(Fault::Stopped);
        }
        there
    }

    /// Types `keys` into its thing `at`, while they are wanted.
    fn types(&mut self, at: u16, keys: &[Typed], counts: &Counts, hand: &mut dyn Hand) -> TextOver {
        let stops = Stops {
            person: &|| !counts.alone.is(self.look),
            text: &|| !counts.text.is(self.look),
        };
        types(&mut *self.service, hand, (&self.kept, at), keys, stops)
    }
}

/// The parts of a text that came so far, for a thing of this look.
#[derive(Default)]
struct Text {
    look: u32,
    keys: Vec<Typed>,
}

impl Text {
    fn takes(&mut self, look: u32, keys: &Keys) {
        if self.look != look {
            *self = Self {
                look,
                keys: Vec::new(),
            };
        }
        let room = MAX_KEYS.saturating_sub(self.keys.len());
        self.keys.extend(keys.all().iter().take(room));
    }
}

/// Who was asked in a look, and what of it is kept.
type Looked = (Box<dyn Service>, Kept);

/// What a look tells, also one that is `stopped`: oso knows whether it still wants that. And what of it
/// is kept, with its service.
fn look_for_names(
    service: Result<Box<dyn Service>, NoElements>,
    stopped: &dyn Fn() -> bool,
) -> (Vec<NamesPart>, Option<Looked>) {
    let mut service = match service {
        Ok(service) => service,
        Err(why) => return (vec![NamesPart::None(why)], None),
    };
    match names(&mut *service, stopped) {
        _ if stopped() => {
            service.settles(service.now() + SETTLES);
            (vec![NamesPart::Stopped], None)
        }
        Ok(found) => {
            let (whole, moved) = (found.whole, found.moved);
            let all = found.all.into_iter().map(NamesPart::One);
            let all = all.chain([NamesPart::Last { whole, moved }]).collect();
            (all, Some((service, found.kept)))
        }
        Err(fault) => (vec![NamesPart::None(why(fault))], None),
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
