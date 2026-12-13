//! Keys and clicks the dev socket posts to the app's own event queue (ADR 0206, B3a and B3b),
//! which AppKit then sends as it sends the person's: through the app's `sendEvent:`, so that the
//! keys oso takes first, a child view and its input method see them as they would real ones.
//! An event goes to this process's queue only, never to the system's; only a small set of keys
//! can be made, so that no system chord (quitting, hiding, switching apps) is ever built, and a
//! click is the left button's, with no modifier, inside the window's drawable area.
//!
//! Must not depend on: the view, the delegates or the run loop's hooks.

use objc2_app_kit::NSView;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::{NSPoint, NSString};

use super::handles::Window;
use crate::window::{Held, PostedKey};

/// Letters Command must not come with: quitting, closing, hiding and minimizing.
const SYSTEM_LETTERS: [char; 4] = ['q', 'w', 'h', 'm'];

/// A key as AppKit's event carries it.
#[derive(Debug, PartialEq, Eq)]
struct Made {
    code: u16,
    flags: NSEventModifierFlags,
    text: String,
    bare: String,
}

impl Window {
    /// Posts `key`, pressed then released, at the end of the app's event queue. `false` if it
    /// is not one this layer makes, or AppKit made no event.
    pub fn post_key(&self, key: PostedKey) -> bool {
        let Some(made) = make(key) else {
            return false;
        };
        let Some((window, _, _)) = self.state.window.get() else {
            return false;
        };
        let app = NSApplication::sharedApplication(self.state.mtm);
        let time = uptime();
        let number = window.windowNumber();
        let text = NSString::from_str(&made.text);
        let bare = NSString::from_str(&made.bare);
        for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind,
                NSPoint::ZERO,
                made.flags,
                time,
                number,
                None,
                &text,
                &bare,
                false,
                made.code,
            );
            let Some(event) = event else {
                return false;
            };
            app.postEvent_atStart(&event, false);
        }
        true
    }
}

impl Window {
    /// Posts a left click, pressed then released, at `x`, `y`, physical pixels from the top
    /// left of the window's drawable area. `false` outside it, on the title bar or its buttons,
    /// or if AppKit made no event.
    pub fn post_click(&self, x: u32, y: u32) -> bool {
        let Some((window, oso, _)) = self.state.window.get() else {
            return false;
        };
        let scale = self.state.scale_factor();
        let view: &NSView = oso;
        let bounds = view.bounds();
        let (x, y) = (f64::from(x) / scale, f64::from(y) / scale);
        if x >= bounds.size.width || y >= bounds.size.height {
            return false;
        }
        // oso's view counts from its top left; the window's from its bottom left.
        let at = view.convertPoint_toView(NSPoint::new(x, y), None);
        // Never on the title bar or its buttons: only where the window lays out its content.
        let content = window.contentLayoutRect();
        let inside = at.x >= content.origin.x
            && at.y >= content.origin.y
            && at.x < content.origin.x + content.size.width
            && at.y < content.origin.y + content.size.height;
        if !inside {
            return false;
        }
        let app = NSApplication::sharedApplication(self.state.mtm);
        let time = uptime();
        let number = window.windowNumber();
        for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                at,
                NSEventModifierFlags::empty(),
                time,
                number,
                None,
                0,
                1,
                1.0,
            );
            let Some(event) = event else {
                return false;
            };
            app.postEvent_atStart(&event, false);
        }
        true
    }
}

/// The event for `key`, or `None` for one this layer does not make.
fn make(key: PostedKey) -> Option<Made> {
    let plain = |code, text: &str| Made {
        code,
        flags: NSEventModifierFlags::empty(),
        text: text.to_owned(),
        bare: text.to_owned(),
    };
    match key {
        PostedKey::Eisu => Some(plain(0x66, "")),
        PostedKey::Kana => Some(plain(0x68, "")),
        PostedKey::Backspace => Some(plain(0x33, "\u{7f}")),
        PostedKey::Escape => Some(plain(0x35, "\u{1b}")),
        // Command comes with letters only.
        PostedKey::Return(held) if held.contains(Held::LOGO) => None,
        PostedKey::Return(held) => {
            let flags = flags(held, false)?;
            Some(Made {
                flags,
                ..plain(0x24, "\r")
            })
        }
        PostedKey::Char(c, held) => character(c, held),
    }
}

/// A printable key: a letter, a digit, a space, or one of `&-.,/`, which sit where they do on
/// both the US and the Japanese layouts.
fn character(c: char, held: Held) -> Option<Made> {
    let (code, shifted) = key_code(c)?;
    let letter = c.is_ascii_alphabetic();
    let command = held.contains(Held::LOGO);
    if command && (!letter || SYSTEM_LETTERS.contains(&c.to_ascii_lowercase())) {
        return None;
    }
    let shift = shifted || held.contains(Held::SHIFT);
    let flags = flags(held, shift)?;
    let control = held.contains(Held::CONTROL);
    let text = if control && letter {
        // A letter with Control types its control character, as AppKit's event has it.
        let code = u8::try_from(c.to_ascii_lowercase()).ok()? & 0x1f;
        char::from(code).to_string()
    } else {
        c.to_string()
    };
    Some(Made {
        code,
        flags,
        text,
        bare: c.to_string(),
    })
}

/// The flags for `held`, Shift added if `shift`. `None` with Option, with Command and Shift,
/// or with Command and Control.
fn flags(held: Held, shift: bool) -> Option<NSEventModifierFlags> {
    let command = held.contains(Held::LOGO);
    let control = held.contains(Held::CONTROL);
    let shift = shift || held.contains(Held::SHIFT);
    if held.contains(Held::ALT) || (command && (shift || control)) {
        return None;
    }
    let mut flags = NSEventModifierFlags::empty();
    for (on, flag) in [
        (command, NSEventModifierFlags::Command),
        (control, NSEventModifierFlags::Control),
        (shift, NSEventModifierFlags::Shift),
    ] {
        if on {
            flags |= flag;
        }
    }
    Some(flags)
}

/// The ANSI key code of `c`, and whether it takes Shift.
fn key_code(c: char) -> Option<(u16, bool)> {
    const LETTERS: [u16; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F,
        0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u16; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    let byte = u8::try_from(c).ok()?;
    match c {
        'a'..='z' => Some((LETTERS[usize::from(byte - b'a')], false)),
        'A'..='Z' => Some((LETTERS[usize::from(byte - b'A')], true)),
        '0'..='9' => Some((DIGITS[usize::from(byte - b'0')], false)),
        ' ' => Some((0x31, false)),
        '&' => Some((0x16, true)),
        '-' => Some((0x1B, false)),
        '.' => Some((0x2F, false)),
        ',' => Some((0x2B, false)),
        '/' => Some((0x2C, false)),
        _ => None,
    }
}

/// Seconds since the system started, as AppKit's events count their time.
fn uptime() -> f64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: a clock every macOS has, written into a `timespec` that lives over the call.
    if unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &raw mut now) } != 0 {
        return 0.0;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds of uptime need no more than a double's precision"
    )]
    let seconds = now.tv_sec as f64 + now.tv_nsec as f64 / 1e9;
    seconds
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSEventModifierFlags;

    use super::make;
    use crate::window::{Held, PostedKey};

    #[test]
    fn control_and_command_letters_are_made_and_system_chords_are_not() {
        let c_x = make(PostedKey::Char('x', Held::CONTROL)).unwrap();
        assert_eq!(
            (c_x.code, c_x.text.as_str(), c_x.bare.as_str()),
            (0x07, "\u{18}", "x")
        );
        assert_eq!(c_x.flags, NSEventModifierFlags::Control);
        let m_x = make(PostedKey::Char('x', Held::LOGO)).unwrap();
        assert_eq!(m_x.flags, NSEventModifierFlags::Command);
        let upper = make(PostedKey::Char('F', Held::NONE)).unwrap();
        assert_eq!(upper.flags, NSEventModifierFlags::Shift);
        let and = make(PostedKey::Char('&', Held::NONE)).unwrap();
        assert_eq!((and.code, and.flags), (0x16, NSEventModifierFlags::Shift));
        for refused in [
            PostedKey::Char('q', Held::LOGO),
            PostedKey::Char('W', Held::LOGO),
            PostedKey::Char('h', Held::LOGO),
            PostedKey::Char('m', Held::LOGO),
            PostedKey::Char('1', Held::LOGO),
            PostedKey::Char(' ', Held::LOGO),
            PostedKey::Char('x', Held::LOGO | Held::SHIFT),
            PostedKey::Char('x', Held::LOGO | Held::CONTROL),
            PostedKey::Char('x', Held::ALT),
            PostedKey::Char('\t', Held::NONE),
            PostedKey::Char('あ', Held::NONE),
            PostedKey::Char('@', Held::NONE),
            PostedKey::Return(Held::LOGO),
        ] {
            assert_eq!(make(refused), None, "{refused:?}");
        }
        assert_eq!(make(PostedKey::Kana).unwrap().code, 0x68);
        assert_eq!(make(PostedKey::Eisu).unwrap().code, 0x66);
        let escape = make(PostedKey::Escape).unwrap();
        assert_eq!(
            (escape.code, escape.flags, escape.text.as_str()),
            (0x35, NSEventModifierFlags::empty(), "\u{1b}")
        );
    }
}
