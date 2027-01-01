//! What commands ask of the host for a device pane (ADR 0357, step 1), what the host notes of the
//! devices for the commands and the headers: each one's buffer and label, those oso turned on, and
//! whether one is waited for; which device has the person's keys (step 4); and which are lent to an
//! agent, with `*Device log*` (step 7).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host runs `simctl` and draws the picture.
//!
//! - A device's buffer is internal, read-only and of [`Mode::Device`]. Agents never read it: what
//!   a device shows is the person's.
//! - It is killed as a person's buffer is. The host asks about a device it turned on once its
//!   buffer is gone.
//! - While hint letters are asked for or shown on a device (step 5), every key typed there is theirs, and
//!   goes to the host as one for the device does. While what is typed may be text for a field, the device
//!   counts as having the keys.
//! - While a device has the keys, or an agent types on it (step 8), its buffer counts as one that may hold
//!   secrets, whether or not a password is typed. Only the window it was handed them in gives them, and nothing carries it.

use std::fmt;

use super::Editor;
use super::agent::MAX_AGENT_LOG;
use super::messages::Keep;
use crate::buffer::{Buffer, BufferId, Mode, Verdict};
use crate::key::KeyPress;
use crate::window::WindowId;

/// What a device's note begins with, and its header says beside the selected text, while a still is
/// its picture: one that moves no more would look as one that does (ADR 0314, as amended).
pub const DEVICE_STILL: &str = "still";
/// What the header of a device says at its right while what is typed goes to it.
pub const DEVICE_KEYS: &str = "live · keys: device";
/// What it says while a device that can have them does not.
pub const OSO_KEYS: &str = "live · keys: oso";
/// What it says while its screen is searched for what can be pressed.
pub const DEVICE_LOOKING: &str = "live · looking";

/// All that [`before`] gives but nothing, as a lent page's header has the last: none begins with one after it.
pub(super) const BEFORE: [&str; 8] = [
    "lent to act  half open  ",
    "lent to act  closed  ",
    "lent to act  ",
    "lent  half open  ",
    "lent  closed  ",
    "half open  ",
    "closed  ",
    "lent  ",
];

/// What a device's header says before its name, with the blanks after it, which no cut takes: that it is lent, and
/// for what (step 8), and how it is folded (ADR 0380, step 10).
fn before(lent: Option<DeviceLent>, folded: Option<DeviceFolded>) -> &'static str {
    match (lent, folded) {
        (None, None) => "",
        (None, Some(DeviceFolded::Closed)) => "closed  ",
        (None, Some(DeviceFolded::Half)) => "half open  ",
        (Some(DeviceLent::Look), None) => "lent  ",
        (Some(DeviceLent::Look), Some(DeviceFolded::Closed)) => "lent  closed  ",
        (Some(DeviceLent::Look), Some(DeviceFolded::Half)) => "lent  half open  ",
        (Some(DeviceLent::Act), None) => "lent to act  ",
        (Some(DeviceLent::Act), Some(DeviceFolded::Closed)) => "lent to act  closed  ",
        (Some(DeviceLent::Act), Some(DeviceFolded::Half)) => "lent to act  half open  ",
    }
}

/// How a device that folds stands, if not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceFolded {
    Closed,
    Half,
}

/// What a device is lent to an agent for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceLent {
    /// It sees what the device shows.
    Look,
    /// It acts on the device too.
    Act,
}

/// The person's answer to an agent that asks for a device (ADR 0382).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAnswer {
    /// Show the device and lend it, for this.
    Lend(DeviceLent),
    /// Ask about another device.
    Another,
    Refuse,
}

/// The loans of devices, and what ended them.
const DEVICE_LOG: &str = "*Device log*";

/// What a command asks of the host for a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceRequest {
    /// List the simulators in a prompt.
    Open,
    /// Show the one whose row that prompt gave, turning it on if it is off.
    Choose(String),
    /// Take a new still of the device `buffer` shows.
    Refresh(BufferId),
    /// Press the home button of the device `buffer` shows.
    Home(BufferId),
    /// Press the lock button of the device `buffer` shows.
    Lock(BufferId),
    /// Presses its Back button, which Android devices have.
    Back(BufferId),
    /// Shows the apps used last, by its Recents button, which Android devices have.
    Recents(BufferId),
    /// Turn the device `buffer` shows on its side, or upright again.
    Rotate(BufferId),
    /// Close the device `buffer` shows, or open it if it is closed, or set it `half` open.
    Fold { buffer: BufferId, half: bool },
    /// Take a still of the device `buffer` shows, and write it to the new file at `path`.
    SavePicture { buffer: BufferId, path: String },
    /// Ask whether to shut the device `buffer` shows down.
    ShutDown(BufferId),
    /// The `y` of the host's question: shut down the device it named.
    ConfirmShutDown,
    /// The `y` of the question at an exit: shut down every device oso turned on, as oso goes.
    ShutDownAtExit,
    /// `C-g`: wait for no boot any more, which goes on.
    StopWaiting,
    /// Give the device `buffer` shows in the selected window the person's keys, if it takes any.
    HandOver(BufferId),
    /// Put letters on what can be pressed on the device `buffer` shows in the selected window.
    Hints(BufferId),
    /// Press `key` on the device `buffer` shows, if it has the person's keys; the hint letters' if they
    /// are asked for or show.
    Key { buffer: BufferId, key: TypedKey },
    /// Paste into the device `buffer` shows, as its own Command-V does.
    Paste { buffer: BufferId, paste: Paste },
    /// Lend the device `buffer` shows to an agent, after a question, or end its loan.
    Lend(BufferId),
    /// End the loan of the device `buffer` shows.
    EndLoan(BufferId),
    /// Ask whether to lend to the agent whose row the host's prompt gave.
    LendTo(String),
    /// The answer to the host's question: lend the device it named to the agent it named, for this.
    ConfirmLend(DeviceLent),
    /// The answer to an agent's question for a device.
    AnswerAsk(DeviceAnswer),
    /// Ask about the device whose row the list gave that this question's `d` opened.
    AskAbout(String),
}

/// A key for a device. Printed for debugging it says not which.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TypedKey(pub KeyPress);

impl fmt::Debug for TypedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TypedKey(..)")
    }
}

/// A kill for a device's pasteboard. Printed for debugging it says nothing of the text.
#[derive(Clone, PartialEq, Eq)]
pub struct Paste {
    pub text: String,
    /// It counts as secret, and stays on the device's pasteboard as any other.
    pub secret: bool,
}

impl fmt::Debug for Paste {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Paste(..)")
    }
}

/// What a device's header says of it.
#[derive(Debug)]
struct Label {
    /// What [`before`] gives, and then its name and system.
    says: String,
    before: &'static str,
    lent: Option<DeviceLent>,
    folded: Option<DeviceFolded>,
}

impl Label {
    fn is(&mut self, lent: Option<DeviceLent>, folded: Option<DeviceFolded>) {
        let before = before(lent, folded);
        self.says.replace_range(..self.before.len(), before);
        (self.before, self.lent, self.folded) = (before, lent, folded);
    }
}

/// What the editor knows of the devices.
#[derive(Debug, Default)]
pub(super) struct Devices {
    requests: Vec<DeviceRequest>,
    /// Each device's buffer and what its header says of it.
    labels: Vec<(BufferId, Label)>,
    /// The names of those oso turned on and may shut down.
    turned_on: Vec<String>,
    waits: bool,
    /// `*Device log*`, once something was logged there.
    log: Option<BufferId>,
    /// The window and the buffer of the device that has the person's keys.
    keys: Option<(WindowId, BufferId)>,
    /// The window and the buffer of the device whose hint letters read the keys.
    hints: Option<(WindowId, BufferId)>,
    /// The next key goes to it whatever it is.
    quoted: bool,
    /// The device an agent types on.
    agents: Option<BufferId>,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_device(&mut self, request: DeviceRequest) {
        self.devices.requests.push(request);
    }

    /// What commands asked of the host for devices, oldest first.
    pub fn take_device_requests(&mut self) -> Vec<DeviceRequest> {
        std::mem::take(&mut self.devices.requests)
    }

    /// Adds the buffer `name` of a device, whose header calls it `label`: internal, read-only and
    /// withheld from agents. Shown in no window yet.
    pub fn add_device(&mut self, name: impl Into<String>, label: impl Into<String>) -> BufferId {
        let id = self.add_internal_buffer(name, Mode::Device);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        let there: Vec<BufferId> = self.buffers.iter().map(|(id, _)| *id).collect();
        self.devices.labels.retain(|(of, _)| there.contains(of));
        let label = label.into();
        let label = Label {
            says: label,
            before: "",
            lent: None,
            folded: None,
        };
        self.devices.labels.push((id, label));
        id
    }

    /// What the header of `buffer` calls its device.
    pub(super) fn device_label(&self, buffer: BufferId) -> Option<&str> {
        (self.devices.labels.iter())
            .find(|(id, _)| *id == buffer)
            .map(|(_, label)| label.says.as_str())
    }

    /// Notes whether the device `buffer` shows is lent to an agent, and for what, which its header
    /// says.
    pub fn set_device_lent(&mut self, buffer: BufferId, lent: Option<DeviceLent>) {
        let label = (self.devices.labels.iter_mut()).find(|(id, _)| *id == buffer);
        if let Some((_, label)) = label {
            label.is(lent, label.folded);
        }
    }

    /// Notes how the device `buffer` shows is folded, which its header says; `None` for one that is open or does not
    /// fold. Whether that is new.
    pub fn set_device_folded(&mut self, buffer: BufferId, folded: Option<DeviceFolded>) -> bool {
        let label = (self.devices.labels.iter_mut()).find(|(id, _)| *id == buffer);
        let label = label.filter(|(_, label)| label.folded != folded);
        if let Some((_, label)) = label {
            label.is(label.lent, folded);
            return true;
        }
        false
    }

    /// What the header of `buffer` says before a device's name that no cut takes, or nothing.
    pub(super) fn device_lent(&self, buffer: BufferId) -> &'static str {
        (self.devices.labels.iter())
            .find(|(id, _)| *id == buffer)
            .map_or("", |(_, label)| label.before)
    }

    /// Adds a row to `*Device log*`, which is made the first time, withheld from agents. It keeps as
    /// many rows as `*Agent*`. `row` is one line, which the host builds: never what a device showed.
    pub fn device_log(&mut self, row: &str) {
        let id = match self.devices.log {
            Some(id) if self.buffer(id).is_some() => id,
            _ => {
                let mut buffer = Buffer::internal(DEVICE_LOG);
                buffer.withhold_from_agents();
                let id = self.add_buffer(buffer);
                self.devices.log = Some(id);
                id
            }
        };
        let row = row.replace(char::is_control, " ");
        self.add_row(id, &row, Keep::Rows(MAX_AGENT_LOG));
    }

    /// The buffer `*Device log*`, once something was logged there.
    pub(super) fn device_log_buffer(&self) -> Option<BufferId> {
        self.devices.log
    }

    /// Notes the names of the devices oso turned on, which an exit asks about.
    pub fn set_devices_turned_on(&mut self, names: Vec<String>) {
        self.devices.turned_on = names;
    }

    /// The names of the devices oso turned on and may shut down.
    pub fn devices_turned_on(&self) -> &[String] {
        &self.devices.turned_on
    }

    /// Notes whether a device's boot is waited for, which `C-g` ends.
    pub fn set_device_waits(&mut self, waits: bool) {
        self.devices.waits = waits;
    }

    /// Gives the device the selected window shows the person's keys: its buffer counts as one that
    /// may hold secrets from now on. Whether there is one.
    pub fn give_device_keys(&mut self) -> bool {
        self.take_device_keys_back();
        let (window, buffer) = self.tiled();
        if !is_device(buffer) {
            return false;
        }
        let (window, id) = (window.id(), window.buffer());
        (self.devices.keys, self.devices.quoted) = (Some((window, id)), false);
        self.count_device(id);
        self.note_secret_shown();
        true
    }

    /// The hint letters of the device the selected window shows read the keys from now on. While they
    /// may be `text` for a field, its buffer counts as one that has the person's keys. Whether there is
    /// such a device.
    pub fn hint_device(&mut self, text: bool) -> bool {
        self.take_device_keys_back();
        let (window, buffer) = self.tiled();
        if !is_device(buffer) {
            return false;
        }
        let on = (window.id(), window.buffer());
        if text {
            self.give_device_keys();
        }
        self.devices.hints = Some(on);
        true
    }

    /// The keys are oso's again, and no hint letters read them. Whether a device had them, or its
    /// letters.
    pub fn take_device_keys_back(&mut self) -> bool {
        let hinted = self.devices.hints.take().is_some();
        let Some((_, id)) = self.devices.keys.take() else {
            return hinted;
        };
        self.count_device(id);
        true
    }

    /// Notes whether an agent types on the device `buffer` shows: it counts as one that may hold secrets
    /// meanwhile.
    pub fn set_device_typed_by_agent(&mut self, buffer: BufferId, types: bool) {
        let before = std::mem::replace(&mut self.devices.agents, types.then_some(buffer));
        for id in before.into_iter().chain([buffer]) {
            self.count_device(id);
        }
        self.note_secret_shown();
    }

    /// Counts the device's buffer `id` as one that may hold secrets while something is typed there.
    fn count_device(&mut self, id: BufferId) {
        let typed =
            self.devices.keys.is_some_and(|(_, its)| its == id) || self.devices.agents == Some(id);
        if let Some(buffer) = self.buffer_mut(id)
            && is_device(buffer)
        {
            buffer.set_device_keys(typed);
        }
    }

    /// The device's buffer that has the person's keys, also while a prompt or a float of oso's
    /// reads them. A window left, or one that shows another buffer, gives them no more.
    pub fn device_with_keys(&self) -> Option<BufferId> {
        self.device_in(self.devices.keys?)
    }

    /// The device's buffer whose hint letters read the keys, as [`Self::device_with_keys`] says of the
    /// device's own.
    pub fn device_hinted(&self) -> Option<BufferId> {
        self.device_in(self.devices.hints?)
    }

    /// The device's buffer the person types at: it has the keys, or its hint letters read them.
    pub fn device_typed_at(&self) -> Option<BufferId> {
        self.device_with_keys().or_else(|| self.device_hinted())
    }

    /// `id`, if the selected tiled window is `window` and still shows it.
    fn device_in(&self, (window, id): (WindowId, BufferId)) -> Option<BufferId> {
        let tiled = self.tiled().0;
        (tiled.id() == window && tiled.buffer() == id && self.buffer(id).is_some()).then_some(id)
    }

    /// The device's buffer that gets the next key, or whose hint letters do, unless something else of
    /// oso's reads it: none while a prompt or a float is open.
    pub fn device_reads_keys(&self) -> Option<BufferId> {
        let id = self.device_typed_at()?;
        let selected = self.current().0;
        (self.prompts.is_empty() && selected.id() == self.tiled().0.id()).then_some(id)
    }

    /// Sends the next key to the device that has the keys, one of oso's own among them, or not.
    pub fn quote_device_key(&mut self, quoted: bool) {
        self.devices.quoted = quoted;
    }

    /// Whether the next key goes to the device that has the keys whatever it is.
    pub fn device_key_quoted(&self) -> bool {
        self.devices.quoted && self.device_with_keys().is_some()
    }

    /// Takes the keys back from a device whose window was left or shows something else. Whether it
    /// did.
    pub fn settle_device_keys(&mut self) -> bool {
        self.device_typed_at().is_none() && self.take_device_keys_back()
    }

    /// Whether any window shows a buffer that may hold secrets for another reason than that a
    /// device has the person's keys (ADR 0357, step 4).
    pub fn shows_secret_but_a_devices(&self) -> bool {
        self.windows.iter().any(|window| {
            let buffer = self.shown(window);
            buffer.is_secret() && buffer.verdict() != Verdict::DeviceKeys
        })
    }

    /// Whether a device's boot is waited for.
    pub fn device_waits(&self) -> bool {
        self.devices.waits
    }
}

/// Whether `buffer` shows a device.
pub(super) fn is_device(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::Device
}

/// Whether `buffer` shows a device that what is typed goes to.
pub(super) fn keys_of(buffer: &Buffer) -> bool {
    is_device(buffer) && buffer.mode_note() == DEVICE_KEYS
}

/// [`DEVICE_STILL`] for a device `buffer` shows by a still, or nothing.
pub(super) fn still_of(buffer: &Buffer) -> &'static str {
    if is_device(buffer) && buffer.mode_note().starts_with(DEVICE_STILL) {
        DEVICE_STILL
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BEFORE, DEVICE_KEYS, DEVICE_LOG, DEVICE_STILL, DeviceFolded, DeviceLent, DeviceRequest,
        MAX_AGENT_LOG, OSO_KEYS, Paste, TypedKey,
    };
    use std::str::FromStr;

    use crate::buffer::Mode;
    use crate::editor::{Editor, Status};

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let asked = [DeviceRequest::Open, DeviceRequest::Refresh(buffer)];
        for request in asked.clone() {
            editor.request_device(request);
        }
        assert_eq!(editor.take_device_requests(), asked);
        assert!(editor.take_device_requests().is_empty());
    }

    #[test]
    fn a_devices_buffer_is_kept_from_agents_and_goes_as_a_persons_does() {
        let mut editor = Editor::default();
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17 · iOS 26.5");
        let buffer = editor.buffer(id).unwrap();
        assert_eq!(buffer.mode(), Mode::Device);
        assert!(buffer.withheld_from_agents() && buffer.read_only().is_some());
        editor.kill_by_person(id, false).unwrap();
        assert!(editor.buffer(id).is_none());
    }

    /// An editor whose one window shows a device that has the keys.
    fn typing() -> (Editor, crate::buffer::BufferId) {
        let mut editor = Editor::default();
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17 · iOS 26.5");
        editor.show(id);
        assert!(editor.give_device_keys());
        (editor, id)
    }

    #[test]
    fn a_device_with_the_keys_counts_as_secret_until_they_go_back() {
        let (mut editor, id) = typing();
        assert_eq!(editor.device_reads_keys(), Some(id));
        assert!(editor.shows_secret() && !editor.shows_secret_but_a_devices());
        let verdict = editor.buffer(id).unwrap().verdict();
        assert!(!verdict.may_be_copied(), "no emergency copy holds it");
        assert!(editor.take_device_keys_back());
        assert!(!editor.shows_secret());
        assert_eq!(editor.device_with_keys(), None);
        assert!(!editor.take_device_keys_back(), "once");
    }

    #[test]
    fn a_device_an_agent_types_on_counts_as_secret_meanwhile_also_past_the_persons_keys() {
        let (mut editor, id) = typing();
        editor.set_device_typed_by_agent(id, true);
        assert!(editor.take_device_keys_back());
        assert!(editor.shows_secret() && !editor.shows_secret_but_a_devices());
        assert_eq!(editor.device_with_keys(), None, "they are the agent's");
        editor.set_device_typed_by_agent(id, false);
        assert!(!editor.shows_secret());
        // The person's outlast an agent's too.
        assert!(editor.give_device_keys());
        editor.set_device_typed_by_agent(id, true);
        editor.set_device_typed_by_agent(id, false);
        assert!(editor.shows_secret());
        // No other buffer counts.
        let mut editor = Editor::default();
        let scratch = editor.window().buffer();
        editor.set_device_typed_by_agent(scratch, true);
        assert!(!editor.shows_secret());
    }

    #[test]
    fn only_a_devices_window_gives_its_keys() {
        let mut editor = Editor::default();
        assert!(!editor.give_device_keys());
        assert!(!editor.shows_secret());
    }

    #[test]
    fn hint_letters_read_the_keys_and_count_as_secret_while_text_may_be_typed() {
        let mut editor = Editor::default();
        assert!(!editor.hint_device(true), "no device");
        assert!(!editor.shows_secret());
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17 · iOS 26.5");
        editor.show(id);
        for text in [true, false, true] {
            assert!(editor.hint_device(text));
            assert_eq!(editor.shows_secret(), text);
            assert_eq!(editor.device_with_keys(), text.then_some(id));
            let at = (editor.device_hinted(), editor.device_reads_keys());
            assert_eq!(at, (Some(id), Some(id)));
            assert!(!editor.settle_device_keys(), "nothing changed");
        }
        // Handed over, they are the device's own.
        assert!(editor.give_device_keys());
        assert_eq!(editor.device_hinted(), None);
        editor.hint_device(false);
        assert!(editor.take_device_keys_back());
        assert_eq!(editor.device_typed_at(), None);
        // Another buffer, and a keyboard macro, end them too.
        editor.hint_device(false);
        let other = editor.add_internal_buffer("*other*", Mode::Fundamental);
        editor.show(other);
        assert!(editor.settle_device_keys() && !editor.settle_device_keys());
        editor.show(id);
        editor.hint_device(true);
        editor.macro_start().unwrap();
        assert_eq!(editor.device_typed_at(), None);
        assert!(!editor.shows_secret());
    }

    #[test]
    fn a_window_that_shows_another_buffer_or_a_buffer_killed_gives_them_no_more() {
        let (mut editor, id) = typing();
        assert!(!editor.settle_device_keys(), "nothing changed");
        let other = editor.add_internal_buffer("*other*", Mode::Fundamental);
        editor.show(other);
        assert_eq!(editor.device_with_keys(), None);
        assert!(editor.settle_device_keys());
        editor.show(id);
        assert!(!editor.shows_secret() && editor.device_with_keys().is_none());
        assert!(editor.give_device_keys());
        editor.kill_by_person(id, false).unwrap();
        assert!(editor.settle_device_keys());
    }

    #[test]
    fn a_prompt_reads_the_keys_and_the_device_has_them_again_after_it() {
        let (mut editor, id) = typing();
        editor.ask("Really?", "ignore").unwrap();
        assert_eq!(editor.device_reads_keys(), None);
        assert_eq!(editor.device_with_keys(), Some(id));
        assert!(!editor.settle_device_keys());
        editor.quit();
        assert_eq!(editor.device_reads_keys(), Some(id));
    }

    #[test]
    fn a_keyboard_macro_that_starts_takes_the_keys_back_first() {
        let (mut editor, _) = typing();
        editor.macro_start().unwrap();
        assert!(editor.macro_recording());
        assert_eq!(editor.device_with_keys(), None);
        let key = crate::key::KeyPress::from_str("a").unwrap();
        editor.macro_record([crate::editor::MacroEvent::Key(key)]);
        editor.macro_end().unwrap();
        assert!(editor.give_device_keys());
        editor.macro_call(Some(1)).unwrap();
        assert!(editor.macro_replaying());
        assert_eq!(editor.device_with_keys(), None);
    }

    #[test]
    fn a_paste_printed_for_debugging_says_nothing_of_its_text() {
        let paste = Paste {
            text: "hunter2".into(),
            secret: true,
        };
        let buffer = Editor::default().window().buffer();
        let shown = format!("{:?}", DeviceRequest::Paste { buffer, paste });
        assert!(
            shown.contains("Paste(..)") && !shown.contains("hunter2"),
            "{shown}"
        );
        let key = TypedKey(crate::key::KeyPress::from_str("C-q").unwrap());
        let shown = format!("{:?}", DeviceRequest::Key { buffer, key });
        assert!(
            shown.contains("TypedKey(..)") && !shown.contains('q'),
            "{shown}"
        );
    }

    #[test]
    fn dictation_is_refused_in_a_device_whoever_has_the_keys() {
        let (mut editor, _) = typing();
        let why = "Dictation cannot type here: the buffer is read-only";
        assert_eq!(editor.dictation_target().err(), Some(why));
        editor.take_device_keys_back();
        assert_eq!(editor.dictation_target().err(), Some(why));
    }

    #[test]
    fn the_next_key_is_the_devices_whatever_it_is_only_while_it_has_the_keys() {
        let (mut editor, _) = typing();
        editor.quote_device_key(true);
        assert!(editor.device_key_quoted());
        editor.take_device_keys_back();
        assert!(!editor.device_key_quoted());
        // Handed over again, nothing is left of it.
        editor.give_device_keys();
        assert!(!editor.device_key_quoted());
    }

    #[test]
    fn its_header_says_the_device_and_its_state() {
        let mut editor = Editor::default();
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17 · iOS 26.5");
        editor.set_mode_note(id, "still 14:26:05".to_owned());
        editor.show(id);
        let mut status = Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert_eq!(status.name_parts(), ("--", "device  iPhone 17 · iOS 26.5"));
        assert_eq!(status.state, "still 14:26:05");
        assert_eq!(status.still, DEVICE_STILL);
        for note in [OSO_KEYS, DEVICE_KEYS, "booting", "off", "failed", "gone"] {
            editor.set_mode_note(id, note.to_owned());
            editor.status_into(editor.window().id(), &mut status);
            assert_eq!(status.device_keys, note == DEVICE_KEYS);
            assert_eq!((status.still, status.state.as_str()), ("", note));
        }
    }

    #[test]
    fn its_header_says_that_it_is_lent_before_its_name() {
        let mut editor = Editor::default();
        // A device may be called what the header says of one that is lent.
        for name in ["iPhone 17", "lentil", "lent  a"] {
            let id = editor.add_device("*device*", name);
            editor.show(id);
            let said = |editor: &Editor| {
                let mut status = Status::default();
                editor.status_into(editor.window().id(), &mut status);
                status.name_parts().1.to_owned()
            };
            for (lent, says) in [
                (Some(DeviceLent::Look), "lent  "),
                (Some(DeviceLent::Act), "lent to act  "),
                (None, ""),
            ] {
                for _ in 0..2 {
                    editor.set_device_lent(id, lent);
                    assert_eq!(said(&editor), format!("device  {says}{name}"));
                }
            }
        }
    }

    #[test]
    fn its_header_says_how_it_is_folded_before_its_name_and_after_that_it_is_lent() {
        let mut editor = Editor::default();
        let id = editor.add_device("*device: a*", "Fold · Android 16");
        let says = |editor: &Editor| editor.device_label(id).unwrap().to_owned();
        let all = [
            (None, ""),
            (Some(DeviceLent::Look), "lent  "),
            (Some(DeviceLent::Act), "lent to act  "),
        ];
        for (lent, is_lent) in all {
            editor.set_device_lent(id, lent);
            for (folded, is_folded) in [
                (Some(DeviceFolded::Closed), "closed  "),
                (Some(DeviceFolded::Half), "half open  "),
                (None, ""),
            ] {
                assert!(editor.set_device_folded(id, folded));
                assert!(!editor.set_device_folded(id, folded), "nothing new");
                let wanted = format!("{is_lent}{is_folded}Fold · Android 16");
                assert_eq!(says(&editor), wanted);
                let before = editor.device_lent(id);
                assert_eq!(before, format!("{is_lent}{is_folded}"));
                // A narrow header looks for it there, the longer one first.
                let found = BEFORE.into_iter().find(|one| wanted.starts_with(one));
                assert_eq!(found.unwrap_or_default(), before);
            }
        }
    }

    #[test]
    fn a_narrow_header_cuts_the_devices_name_and_never_that_it_is_lent() {
        let mut editor = Editor::default();
        let id = editor.add_device("*device*", "iPhone 17 Pro Max · iOS 26.5");
        editor.show(id);
        for (lent, wide, narrow) in [
            (DeviceLent::Look, "device  lent  iPhone", "lent  iPh"),
            (
                DeviceLent::Act,
                "device  lent to act  iPhone",
                "lent to act",
            ),
        ] {
            editor.set_device_lent(id, Some(lent));
            for columns in [80, 45, 40, 30, 24, 20] {
                editor.set_frame_size(crate::frame::FrameSize { rows: 20, columns });
                let mut status = Status::default();
                editor.status_into(editor.window().id(), &mut status);
                let name = status.name_parts().1;
                let starts = if columns == 80 { wide } else { narrow };
                assert!(name.starts_with(starts), "{columns}: {name}");
            }
        }
    }

    #[test]
    fn the_device_log_is_one_row_each_and_withheld_from_agents() {
        let mut editor = Editor::default();
        editor.device_log("+00:01  iPhone 17\u{7}\nlent to session a");
        let id = editor.buffer_named(DEVICE_LOG).unwrap();
        editor.device_log("+00:02  iPhone 17  the loan ended");
        assert_eq!(editor.buffer_named(DEVICE_LOG), Some(id));
        let buffer = editor.buffer(id).unwrap();
        assert!(buffer.withheld_from_agents() && buffer.read_only().is_some());
        assert!(editor.listed(id, buffer));
        assert_eq!(
            buffer.text().to_string(),
            "+00:01  iPhone 17  lent to session a\n+00:02  iPhone 17  the loan ended\n"
        );
        for row in 0..MAX_AGENT_LOG {
            editor.device_log(&row.to_string());
        }
        let text = editor.buffer(id).unwrap().text().to_string();
        assert_eq!(text.lines().count(), MAX_AGENT_LOG);
        assert!(text.starts_with("0\n"));
    }

    #[test]
    fn a_buffer_of_no_device_is_never_a_still() {
        let mut editor = Editor::default();
        let id = editor.window().buffer();
        editor.set_mode_note(id, "still 14:26:05".to_owned());
        let mut status = Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert_eq!(status.still, "");
    }
}
