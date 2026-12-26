//! `M-.` goes on from an interface's method to its implementation (ADR 0365), on the UI thread:
//! the definition's places are looked at on a thread of their own (`look`), and when they are
//! an interface's method, the server is asked for its implementations, which are looked at too.
//! One is gone to, several are listed, and anything else goes to the definition, as `C-u M-.`
//! does.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server or a
//! file, and nothing here reads the file system.
//!
//! - The person's `M-.` only: an agent's goes to the definition.
//! - Only a definition in the server's root, and not in a library kept there, is gone on from.
//! - Nothing moves until it is decided, so there is one jump, and one step back. While it waits,
//!   a newer ask for places takes its place, and a person who moved on is not moved.
//! - The definition's look gets [`LOOK_WAIT`], and the whole [`WAIT`] from the definition's
//!   answer: past either, or when the server fails, the definition is gone to.

pub(in crate::app) mod look;
mod mocks;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::AskAt;
use oso_lsp::server::{AskContext, AskKind, Location};

use self::look::{Found, Snapshot, Spot};
use super::super::{App, UserEvent};
use super::asks::{Asker, Who};
use super::places::line_and_column;
use super::xrefs::rows::Home;
use crate::channel::Connection;

/// How long the definition waits for the look at it.
const LOOK_WAIT: Duration = Duration::from_millis(500);

/// How long the definition waits for the implementations and the look at them.
const WAIT: Duration = Duration::from_secs(2);

/// The most definitions looked at: a longer answer is listed as it is.
const DEFINITIONS_MAX: usize = 64;

/// The `M-.` under way, and the number of the look that is wanted, which stops an older one.
#[derive(Debug, Default)]
pub(super) struct Onward {
    going: Option<Going>,
    live: Arc<AtomicU64>,
    looks: u64,
}

/// An `M-.` that may go on.
#[derive(Debug)]
enum Going {
    /// The definition was asked for, by the ask of this serial.
    Asked(u64),
    /// The definition came.
    On(Box<On>),
}

/// An `M-.` whose definition came.
#[derive(Debug)]
struct On {
    index: usize,
    asked: BufferId,
    asker: Asker,
    definitions: Vec<Location>,
    step: Step,
    /// When the definition is gone to, whatever has come.
    due: Instant,
    /// When the definition came.
    came: Instant,
}

#[derive(Debug)]
enum Step {
    /// The look `0` at the definitions.
    Definitions(u64),
    /// The ask of this serial for the implementations.
    Asking(u64),
    /// The look `0` at these implementations.
    Implementations(u64, Vec<Location>),
}

/// Where `M-.` goes, once all that was found is judged.
#[derive(Debug, PartialEq, Eq)]
enum Way {
    /// To this implementation, the only one.
    One(usize),
    /// To a list of the implementations and the declarations, in this order.
    List(Vec<usize>),
    /// To the definition; `mocks` if there are implementations, all in tests or generated.
    Definition { mocks: bool },
}

/// Where to go among the places `found` judged: the first implementation if it is the only one,
/// and for several, a list with the declarations after them and the mocks last.
fn way(found: &[Found]) -> Way {
    let of = |which: Found| {
        (found.iter().enumerate())
            .filter(move |(_, found)| **found == which)
            .map(|(index, _)| index)
    };
    let mut real = of(Found::Real);
    match (real.next(), real.next()) {
        (None, _) => Way::Definition {
            mocks: found.contains(&Found::Mock),
        },
        (Some(one), None) => Way::One(one),
        _ => Way::List(
            of(Found::Real)
                .chain(of(Found::Declared))
                .chain(of(Found::Mock))
                .collect(),
        ),
    }
}

/// Whether a definition in the file at `path` may be gone on from: in the server's `root`, not
/// among a library's files there, in a language whose interfaces oso knows.
fn may_go_on(path: &Path, root: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let library = (relative.components()).any(|part| part.as_os_str() == "node_modules")
        || (relative.to_str()).is_some_and(|path| {
            [".d.ts", ".d.mts", ".d.cts"]
                .iter()
                .any(|end| path.ends_with(end))
        });
    !library && look::language_of(path).is_some()
}

/// Whether `a` and `b` are one place, however each is given.
fn same_place(a: &Location, b: &Location) -> bool {
    a.path == b.path && line_and_column(&a.target).0 == line_and_column(&b.target).0
}

impl App {
    /// `M-.`: asks for the definition at `at`, and for the person goes on from an interface's
    /// method.
    pub(super) fn find_definition(&mut self, at: AskAt, agent: Option<Connection>) {
        let before = self.servers.serial;
        self.lsp_ask(at, AskKind::Definition, agent);
        if agent.is_none() && self.servers.serial != before {
            self.servers.onward.going = Some(Going::Asked(self.servers.serial));
        }
    }

    /// Drops the `M-.` under way, as a newer ask for places takes its place.
    pub(super) fn stop_going_on(&mut self) {
        self.servers.onward.live.store(0, Ordering::Relaxed);
        if let Some(Going::On(on)) = self.servers.onward.going.take() {
            self.freer.free(on);
        }
    }

    /// Takes the answer of `asker`'s ask of `kind` of server `index` if it is of an `M-.` that
    /// goes on: `places`, none if the server failed. Gives them back if it is not.
    pub(super) fn went_on(
        &mut self,
        index: usize,
        (kind, asked, asker): (AskKind, BufferId, Asker),
        places: Vec<Location>,
    ) -> Option<Vec<Location>> {
        let serial = asker.serial();
        match &mut self.servers.onward.going {
            Some(Going::Asked(waits)) if *waits == serial && kind == AskKind::Definition => {
                self.servers.onward.going = None;
                if !self.worth_a_look(index, &places) {
                    return Some(places);
                }
                let now = Instant::now();
                let due = now + LOOK_WAIT;
                let Some(look) = self.look_at(index, &places, due) else {
                    return Some(places);
                };
                self.servers.onward.going = Some(Going::On(Box::new(On {
                    index,
                    asked,
                    asker,
                    definitions: places,
                    step: Step::Definitions(look),
                    due,
                    came: now,
                })));
                None
            }
            Some(Going::On(on)) if matches!(on.step, Step::Asking(waits) if waits == serial) => {
                let due = on.due;
                let look = if places.is_empty() {
                    None
                } else {
                    self.look_at(index, &places, due)
                };
                match (look, &mut self.servers.onward.going) {
                    (Some(look), Some(Going::On(on))) => {
                        on.step = Step::Implementations(look, places);
                    }
                    _ => {
                        self.freer.free(places);
                        self.go_to_the_definition(None);
                    }
                }
                None
            }
            _ => Some(places),
        }
    }

    /// Whether the failed ask of `kind` that `taken` made was an `M-.`'s for implementations,
    /// which goes to the definition then.
    pub(super) fn onward_failed(
        &mut self,
        index: usize,
        kind: AskKind,
        taken: Option<(BufferId, Asker)>,
    ) -> bool {
        taken.is_some_and(|(asked, asker)| {
            kind == AskKind::Implementation
                && (self.went_on(index, (kind, asked, asker), Vec::new())).is_none()
        })
    }

    /// The root of server `index`, as the places of its answers are spelled.
    fn server_root(&self, index: usize) -> Option<PathBuf> {
        (self.servers.running.get(index)).map(super::Running::root_read_back)
    }

    /// Whether some of the definitions `places` of server `index` may be an interface's method.
    fn worth_a_look(&self, index: usize, places: &[Location]) -> bool {
        let Some(root) = self.server_root(index) else {
            return false;
        };
        places.len() <= DEFINITIONS_MAX && places.iter().any(|place| may_go_on(&place.path, &root))
    }

    /// Starts a look at `places` of server `index`, worth something until `until`, and gives its
    /// number; `None` if no thread could start.
    fn look_at(&mut self, index: usize, places: &[Location], until: Instant) -> Option<u64> {
        let root = self.server_root(index)?;
        let spots = (places.iter().zip(self.open_places(index, places)))
            .map(|(place, opened)| {
                let path = place.path.clone();
                let held =
                    opened.and_then(|(buffer, offset)| Some((self.editor.buffer(buffer)?, offset)));
                if let Some((held, offset)) = held {
                    let secret = held.is_secret() || held.verdict().is_withheld();
                    let text = (!secret).then(|| held.text().clone());
                    return Spot::Open { path, text, offset };
                }
                let (at, encoding) = line_and_column(&place.target);
                Spot::File { path, at, encoding }
            })
            .collect();
        let mut snapshot = Snapshot {
            root,
            home: Home {
                spelled: super::super::home(),
                real: None,
            },
            spots,
            withheld: self.withheld_files(),
            until,
        };
        self.servers.onward.looks += 1;
        let number = self.servers.onward.looks;
        let live = Arc::clone(&self.servers.onward.live);
        live.store(number, Ordering::Relaxed);
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-onward".into())
            .stack_size(STACK)
            .spawn(move || {
                let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // Found here, as it reads the file system.
                    snapshot.home.real = crate::walk::real_home(snapshot.home.spelled.as_deref());
                    look::look(&snapshot, super::super::greps::leads, &|| {
                        live.load(Ordering::Relaxed) == number
                    })
                }));
                // Freed here, its texts and paths too.
                drop(snapshot);
                let found = looked.unwrap_or_else(|_| {
                    log::warn!("the look at a definition panicked");
                    None
                });
                waker.send(UserEvent::Looked(number, found));
            });
        if spawned.is_err() {
            log::warn!("the thread that looks at a definition could not start");
            return None;
        }
        Some(number)
    }

    /// The look `number` found what each of its places is, or nothing.
    pub(in crate::app) fn places_looked_at(&mut self, number: u64, found: Option<Vec<Found>>) {
        let Some(Going::On(on)) = &self.servers.onward.going else {
            return;
        };
        let implementations = match on.step {
            Step::Definitions(look) if look == number => false,
            Step::Implementations(look, _) if look == number => true,
            _ => return,
        };
        if !self.still_there(on.asked, &on.asker) {
            self.stop_going_on();
            return;
        }
        match found {
            None => self.go_to_the_definition(None),
            Some(found) if implementations => self.go_the_way(&found),
            Some(found) => self.definitions_looked(found),
        }
    }

    /// The definitions are `found`: with an interface's method among them, the others are its
    /// implementations, or the server is asked for them.
    fn definitions_looked(&mut self, found: Vec<Found>) {
        let Some(Going::On(mut on)) = self.servers.onward.going.take() else {
            return;
        };
        let root = self.server_root(on.index).unwrap_or_default();
        let declared = (found.iter().zip(&on.definitions))
            .any(|(found, place)| *found == Found::Declared && may_go_on(&place.path, &root));
        if !declared {
            self.servers.onward.going = Some(Going::On(on));
            self.go_to_the_definition(None);
            return;
        }
        if found.iter().any(|found| *found != Found::Declared) {
            on.step = Step::Implementations(0, on.definitions.clone());
            self.servers.onward.going = Some(Going::On(on));
            self.go_the_way(&found);
            return;
        }
        // At the call, which the server has open, and not at the definition, which it may not.
        let at = on.asker.at(on.asked);
        let ask = (at, AskKind::Implementation, AskContext::None);
        self.send_ask(on.index, ask, Who::Person);
        on.step = Step::Asking(self.servers.serial);
        on.due = on.came + WAIT;
        self.servers.onward.going = Some(Going::On(on));
    }

    /// The implementations are `found`: goes to the one, lists several, or goes to the
    /// definition.
    fn go_the_way(&mut self, found: &[Found]) {
        let order = match way(found) {
            Way::Definition { mocks } => {
                let why = "Implemented only in test or generated files";
                return self.go_to_the_definition(mocks.then_some(why));
            }
            Way::One(one) => vec![one],
            Way::List(order) => order,
        };
        let Some(Going::On(on)) = self.servers.onward.going.take() else {
            return;
        };
        self.servers.onward.live.store(0, Ordering::Relaxed);
        let On {
            index,
            asked,
            asker,
            definitions,
            step,
            ..
        } = *on;
        let Step::Implementations(_, mut places) = step else {
            return;
        };
        if let [one] = order[..] {
            // Said before the jump, as a list's or an agent's is.
            self.editor
                .echo("The one implementation; C-u M-. goes to its declaration");
            self.person_jump(index, &places[one]);
        } else {
            let mut order = order;
            // The interface's own method, unless the server named it too, before what follows
            // the implementations.
            let real = (order.iter())
                .filter(|&&at| found[at] == Found::Real)
                .count();
            for definition in &definitions {
                if !places.iter().any(|place| same_place(place, definition)) {
                    order.insert(real, places.len());
                    places.push(definition.clone());
                }
            }
            let listed: Vec<Location> = order.iter().map(|&at| places[at].clone()).collect();
            self.list_places(index, (AskKind::Implementation, asked, asker), &listed);
            self.freer.free(listed);
        }
        self.freer.free((definitions, places));
        self.request_redraw();
    }

    /// Goes to the definition of the `M-.` under way, or lists several, as `C-u M-.` does, and
    /// says `why` if there is more to say, while nothing moved since the ask.
    fn go_to_the_definition(&mut self, why: Option<&str>) {
        self.servers.onward.live.store(0, Ordering::Relaxed);
        let Some(Going::On(on)) = self.servers.onward.going.take() else {
            return;
        };
        if self.still_there(on.asked, &on.asker) {
            if let Some(why) = why {
                self.editor.echo(why);
            }
            let ask = (AskKind::Definition, on.asked, on.asker);
            self.go_to_answer(on.index, ask, &on.definitions);
            self.request_redraw();
        }
        self.freer.free(on);
    }

    /// Before the loop waits: an `M-.` whose time is up goes to the definition, and one whose
    /// person moved on goes nowhere.
    pub(in crate::app) fn going_on_if_due(&mut self) {
        let Some(Going::On(on)) = &self.servers.onward.going else {
            return;
        };
        if !self.still_there(on.asked, &on.asker) {
            self.stop_going_on();
        } else if Instant::now() >= on.due {
            let late = !matches!(on.step, Step::Definitions(_));
            self.go_to_the_definition(late.then_some("The implementations took too long"));
        }
    }

    /// When the `M-.` under way goes to the definition, for the loop's wake.
    pub(in crate::app) fn going_on_deadline(&self) -> Option<Instant> {
        match &self.servers.onward.going {
            Some(Going::On(on)) => Some(on.due),
            _ => None,
        }
    }
}

/// The look's stack, as the highlighting threads' (ADR 0111, as built).
const STACK: usize = 8 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_implementation_is_gone_to_and_the_mocks_do_not_count() {
        use Found::{Declared, Mock, Real};
        assert_eq!(way(&[Mock, Real, Declared, Mock]), Way::One(1));
        assert_eq!(way(&[Mock, Declared]), Way::Definition { mocks: true });
        assert_eq!(way(&[Declared]), Way::Definition { mocks: false });
        assert_eq!(way(&[]), Way::Definition { mocks: false });
    }

    #[test]
    fn several_are_listed_with_the_declarations_after_them_and_the_mocks_last() {
        use Found::{Declared, Mock, Real};
        let found = [Declared, Mock, Real, Declared, Real];
        assert_eq!(way(&found), Way::List(vec![2, 4, 0, 3, 1]));
    }

    #[test]
    fn a_definition_in_a_library_or_another_language_is_not_gone_on_from() {
        let root = Path::new("/w/p");
        let may = |path: &str| may_go_on(Path::new(path), root);
        assert!(may("/w/p/src/store.go"));
        assert!(may("/w/p/src/store.ts"));
        assert!(!may("/usr/lib/go/src/io/io.go"));
        assert!(!may("/w/pq/store.go"));
        assert!(!may("/w/p/node_modules/a/store.ts"));
        assert!(!may("/w/p/src/store.d.ts"));
        assert!(!may("/w/p/src/store.py"));
    }
}
