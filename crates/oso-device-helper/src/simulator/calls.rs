//! Asking an object of Apple's whether it has a call, and how one is made that `objc2` cannot check
//! (ADR 0357, step 2).
//!
//! Must not depend on: which calls a simulator's picture takes, or what they mean.
//!
//! - [`knows`] is asked before a private call's first use: its name and its type.
//! - A stand-in for an object of another process passes calls on, so its class has none of them. In a
//!   debug build `objc2` refuses such a call. The types here are what those calls are made with.

use std::ffi::CStr;

use block2::{Block, ManualBlockEncoding};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{ffi, msg_send};
use objc2_foundation::{NSArray, NSMethodSignature, NSUUID};

use crate::serve::NoScreen;

/// A class as what it is to the runtime, an object.
pub(super) fn class_object(class: &AnyClass) -> &AnyObject {
    let class: *const AnyClass = class;
    // SAFETY: a class is an object of the runtime's, and lives as long as the process.
    unsafe { &*class.cast::<AnyObject>() }
}

/// The type of a block that takes and gives nothing.
pub(super) struct Nothing;

// SAFETY: the string is the type of a block that gives `void` and takes only itself, at 0 of 8 bytes,
// as the compiler of Apple's writes it on every Mac oso runs on.
unsafe impl ManualBlockEncoding for Nothing {
    type Arguments = ();
    type Return = ();
    const ENCODING_CSTR: &'static CStr = c"v8@?0";
}

/// Whether `object`, one of `class`, has the call `name` with these `types`: what it gives, then
/// what it takes, as Apple's runtime writes them, the object and the name first.
pub(super) fn knows(
    object: &AnyObject,
    class: &str,
    name: Sel,
    types: &str,
) -> Result<(), NoScreen> {
    let missing = || {
        let name = name.name().to_string_lossy();
        NoScreen::Missing(format!("{class}.{name}"))
    };
    // SAFETY: every object of Apple's answers these two, `NSObject`'s and `NSProxy`'s own, with
    // these types. The second is asked only of one that has the call, as a stand-in may throw.
    let signature: Option<Retained<NSMethodSignature>> = unsafe {
        let has: Bool = msg_send![object, respondsToSelector: name];
        if !has.as_bool() {
            return Err(missing());
        }
        msg_send![object, methodSignatureForSelector: name]
    };
    let signature = signature.ok_or_else(missing)?;
    if types_of(&signature) == types {
        Ok(())
    } else {
        Err(missing())
    }
}

/// `objc_msgSend` as the crate has it: it must be called as what the method is.
pub(super) type Untyped = unsafe extern "C-unwind" fn();
type Gives = unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> *mut AnyObject;
pub(super) type Counts = unsafe extern "C-unwind" fn(*const AnyObject, Sel) -> u32;
pub(super) type Register = unsafe extern "C-unwind" fn(
    *const AnyObject,
    Sel,
    *const NSUUID,
    *const DispatchQueue,
    *const Block<dyn Fn()>,
    *const Block<dyn Fn()>,
    *const Block<dyn Fn()>,
);
pub(super) type Unregister = unsafe extern "C-unwind" fn(*const AnyObject, Sel, *const NSUUID);

/// What the call `name` of a stand-in gives.
///
/// # Safety
///
/// The object has the call, which takes nothing and gives an object, not a new one: `@@:`, as
/// [`knows`] tells.
pub(super) unsafe fn gives(object: &AnyObject, name: Sel) -> Option<Retained<AnyObject>> {
    // SAFETY: this is how a method of that type is called, which the caller made sure of.
    let given = unsafe {
        let send = std::mem::transmute::<Untyped, Gives>(ffi::objc_msgSend);
        send(object, name)
    };
    // SAFETY: what such a call gives is null or an object that lives until the pool ends.
    unsafe { Retained::retain(given) }
}

/// A call's types, without the names of classes and what a block takes: `@"NSString"` is `@`.
fn types_of(signature: &NSMethodSignature) -> String {
    let arguments = signature.numberOfArguments();
    let all = std::iter::once(signature.methodReturnType())
        .chain((0..arguments).map(|index| signature.getArgumentTypeAtIndex(index)));
    let mut types = String::new();
    for one in all {
        // SAFETY: the signature gives strings that end in a zero byte and live as long as it does.
        let one = unsafe { CStr::from_ptr(one.as_ptr()) }.to_string_lossy();
        types.push_str(&plain(&one));
    }
    types
}

fn plain(one: &str) -> String {
    let (mut plain, mut quoted, mut depth) = (String::new(), false, 0_u32);
    for letter in one.chars() {
        match letter {
            '"' => quoted = !quoted,
            '<' if plain.ends_with("@?") => depth += 1,
            '<' if depth > 0 => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if quoted || depth > 0 => {}
            letter => plain.push(letter),
        }
    }
    plain
}

/// What is in a list of Apple's, or nothing if it is no list.
pub(super) fn items(list: Option<Retained<AnyObject>>) -> Vec<Retained<AnyObject>> {
    (list.and_then(|list| list.downcast::<NSArray>().ok())).map_or(Vec::new(), |list| list.to_vec())
}

#[cfg(test)]
mod tests {
    use objc2::sel;
    use objc2_foundation::NSString;

    use super::{knows, plain};
    use crate::serve::NoScreen;

    #[test]
    fn a_calls_type_is_read_without_names() {
        assert_eq!(plain("@\"NSString\""), "@");
        assert_eq!(plain("@?<v@?@\"NSError\"@?<v@?>>"), "@?");
        assert_eq!(plain("{CGSize=dd}"), "{CGSize=dd}");
    }

    #[test]
    fn a_call_is_known_by_its_name_and_its_type() {
        let text = NSString::from_str("oso");
        assert_eq!(knows(&text, "NSString", sel!(length), "Q@:"), Ok(()));
        let missing = |name: &str| Err(NoScreen::Missing(format!("NSString.{name}")));
        assert_eq!(
            knows(&text, "NSString", sel!(length), "i@:"),
            missing("length")
        );
        assert_eq!(
            knows(&text, "NSString", sel!(osoNot), "Q@:"),
            missing("osoNot")
        );
    }
}
