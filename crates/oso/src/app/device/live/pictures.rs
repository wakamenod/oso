//! A device's live picture as the frames' thread reads it (ADR 0357, step 2), and the helper beside
//! oso that gives it.
//!
//! Must not depend on: a window, or what is done with a picture.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use oso_device::client::{Elements, Frame, Handed, Live, Lives, Names, State, Typing};
use oso_device::message::{Button, Finger, Point, Typed};
use oso_platform::process::Executable;

use super::elements::Look;
use super::{DeviceId, Ended, Order};

/// The helper's name, beside oso.
const HELPER: &str = "oso-device-helper";

/// Who looks at a frame: its version, its size, the bytes of a row, and its rows.
pub(super) type See<'a> = dyn FnMut(u64, (u32, u32), u32, &[u8]) + 'a;

/// A device's live picture, as the thread reads it: [`Live`], or a test's.
pub(super) trait Pictures {
    fn state(&self) -> State;
    /// Gives the newest frame to `look`.
    fn newest(&self, look: &mut See<'_>);
    fn hands(&self) -> Option<bool>;
    /// It shows within this size.
    fn fit(&self, size: (u32, u32));
    fn touch(&self, finger: Finger, at: Point);
    fn press(&self, button: Button);
    fn key(&self, key: Typed);
    /// How many keys the helper that runs is not done with.
    fn keys_wait(&self) -> u64;
    fn forget_keys(&self);
    fn find_elements(&self) -> Option<u32>;
    fn elements(&self, search: u32) -> Option<Elements>;
    fn look_at(&self, search: u32, at: u16) -> bool;
    fn look(&self, search: u32) -> Option<Look>;
    fn leave_elements(&self, search: u32);
    fn find_names(&self) -> Option<u32>;
    fn names(&self, look: u32) -> Option<Names>;
    fn look_at_name(&self, look: u32, at: u16) -> bool;
    fn name_look(&self, look: u32) -> Option<Look>;
    fn leave_names(&self, look: u32);
    fn type_into(&self, look: u32, at: u16, keys: &[Typed]) -> bool;
    fn typing(&self, look: u32) -> Option<Typing>;
    fn stop_typing(&self, look: u32, person: bool);
    fn ask_handed(&self) -> Option<u32>;
    fn handed(&self, number: u32) -> Handed;
}

impl Pictures for Live {
    fn state(&self) -> State {
        self.state()
    }

    fn newest(&self, look: &mut See<'_>) {
        if let Some(frame) = self.newest() {
            let frame: &Frame = &frame;
            let layout = frame.layout();
            let size = (layout.width(), layout.height());
            look(frame.version(), size, layout.stride(), frame.pixels());
        }
    }

    fn hands(&self) -> Option<bool> {
        self.hands()
    }

    fn fit(&self, (width, height): (u32, u32)) {
        self.fit(width, height);
    }

    // One that is not sent finds a helper that ended, which is told of itself.
    fn touch(&self, finger: Finger, at: Point) {
        self.touch(finger, at);
    }

    fn press(&self, button: Button) {
        self.press(button);
    }

    fn key(&self, key: Typed) {
        self.key(key);
    }

    fn keys_wait(&self) -> u64 {
        self.keys_wait()
    }

    fn forget_keys(&self) {
        self.forget_keys();
    }

    fn find_elements(&self) -> Option<u32> {
        self.find_elements()
    }

    fn elements(&self, search: u32) -> Option<Elements> {
        self.elements(search)
    }

    fn look_at(&self, search: u32, at: u16) -> bool {
        self.look_at(search, at)
    }

    fn look(&self, search: u32) -> Option<Look> {
        self.look(search)
    }

    fn leave_elements(&self, search: u32) {
        self.leave_elements(search);
    }

    fn find_names(&self) -> Option<u32> {
        self.find_names()
    }

    fn names(&self, look: u32) -> Option<Names> {
        self.names(look)
    }

    fn look_at_name(&self, look: u32, at: u16) -> bool {
        self.look_at_name(look, at)
    }

    fn name_look(&self, look: u32) -> Option<Look> {
        self.name_look(look)
    }

    fn leave_names(&self, look: u32) {
        self.leave_names(look);
    }

    fn type_into(&self, look: u32, at: u16, keys: &[Typed]) -> bool {
        self.type_into(look, at, keys)
    }

    fn typing(&self, look: u32) -> Option<Typing> {
        self.typing(look)
    }

    fn stop_typing(&self, look: u32, person: bool) {
        self.stop_typing(look, person);
    }

    fn ask_handed(&self) -> Option<u32> {
        self.ask_handed()
    }

    fn handed(&self, number: u32) -> Handed {
        self.handed(number)
    }
}

/// Starts a device's helper, or says why there is none: for a window, or for a [`Whose::Look`].
pub(super) type Start = Box<dyn FnMut(&DeviceId, Whose) -> Result<Box<dyn Pictures>, Ended>>;

/// Who wants a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whose {
    Window,
    /// A look gets a window's picture, if there is one. Of an emulator it always gets one of its own: a
    /// window's has the window's size, and may be from before the device was turned.
    Look,
}

/// Starts the helpers with the program beside oso, whose news go to `news`.
pub(super) fn helpers<I: Send + 'static>(news: Sender<Order<I>>) -> Start {
    let mut lives: Option<Lives> = None;
    Box::new(move |id, whose| {
        let lives = match &mut lives {
            Some(lives) => lives,
            none => {
                let news = news.clone();
                none.insert(Lives::new(helper().ok_or(Ended::NoHelper)?, move |_| {
                    let _ = news.send(Order::Look);
                }))
            }
        };
        Ok(Box::new(match id {
            DeviceId::Simulator(udid) => {
                let xcode: OsString = (crate::app::servers::developer_dir())
                    .ok_or(Ended::NoXcode)?
                    .into();
                lives.live(udid.as_str(), &xcode)
            }
            DeviceId::Emulator(avd) => match whose {
                Whose::Window => lives.emulator(avd.as_str()),
                Whose::Look => lives.watch_emulator(avd.as_str()),
            },
        }))
    })
}

/// The helper beside oso's executable, where links lead.
pub(in crate::app::device) fn helper() -> Option<Executable> {
    let path = match dev_helper() {
        Some(path) => path,
        None => (std::env::current_exe().ok()?.canonicalize().ok()?).with_file_name(HELPER),
    };
    path.is_file()
        .then(|| Executable::absolute(path).ok())
        .flatten()
}

/// A dev build's end-to-end flow's stand-in helper, at the path `OSO_DEV_DEVICE_HELPER` names.
#[cfg(feature = "dev")]
fn dev_helper() -> Option<PathBuf> {
    std::env::var_os("OSO_DEV_DEVICE_HELPER").map(PathBuf::from)
}

#[cfg(not(feature = "dev"))]
fn dev_helper() -> Option<PathBuf> {
    None
}
