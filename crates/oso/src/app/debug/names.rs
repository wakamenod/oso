//! The name of a call as a person reads it (ADR 0371).
//!
//! Must not depend on: the editor's state, a debugger or the disk.
//!
//! - rustc ends the name of a function in a hash, and writes signs that a linker may not take as `$LT$`
//!   or `$u7b$`. LLDB tells such names as they are.
//! - This is for what is shown alone: two functions may read alike here, so whoever tells calls apart
//!   keeps the name as the debugger told it.

use std::borrow::Cow;

/// `name` without rustc's hash and with its signs, such as `shop::main::{{closure}}`. A name without such a
/// hash is no such name, and stays as it is.
pub(super) fn readable(name: &str) -> Cow<'_, str> {
    const OPTIMISED: &str = " [opt]";
    let (whole, end) = match name.strip_suffix(OPTIMISED) {
        Some(whole) => (whole, OPTIMISED),
        None => (name, ""),
    };
    let is_hash = |hash: &str| {
        hash.len() == 16 && (hash.bytes()).all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    match whole.rsplit_once("::h") {
        Some((path, hash)) if !path.is_empty() && is_hash(hash) => {
            let parts: Vec<String> = path.split("::").map(with_signs).collect();
            Cow::Owned(parts.join("::") + end)
        }
        _ => Cow::Borrowed(name),
    }
}

/// A part of a path with its signs. What is not known stays as it is.
fn with_signs(part: &str) -> String {
    // rustc puts it before a part that would begin with a sign.
    let mut rest = if part.starts_with("_$") {
        &part[1..]
    } else {
        part
    };
    let mut all = String::with_capacity(rest.len());
    while let Some(next) = rest.chars().next() {
        let after = &rest[next.len_utf8()..];
        let sign = (next == '$')
            .then(|| after.split_once('$'))
            .flatten()
            .and_then(|(code, after)| Some((sign(code)?, after)));
        if let Some((sign, after)) = sign {
            all.push(sign);
            rest = after;
        } else if let Some(after) = rest.strip_prefix("..") {
            all += "::";
            rest = after;
        } else {
            all.push(next);
            rest = after;
        }
    }
    all
}

/// The sign that `code` stands for, if it is one that a row can show.
fn sign(code: &str) -> Option<char> {
    Some(match code {
        "SP" => '@',
        "BP" => '*',
        "RF" => '&',
        "LT" => '<',
        "GT" => '>',
        "LP" => '(',
        "RP" => ')',
        "C" => ',',
        _ => {
            let number = u32::from_str_radix(code.strip_prefix('u')?, 16).ok()?;
            let sign = char::from_u32(number)?;
            return (sign == ' ' || sign.is_ascii_graphic() || sign.is_alphanumeric())
                .then_some(sign);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "h73e36946bc72b308";

    #[test]
    fn rustc_s_hash_and_its_ways_to_write_signs_are_not_shown() {
        let told = [
            ("shop::main", "shop::main"),
            (
                "std::rt::lang_start::_$u7b$$u7b$closure$u7d$$u7d$",
                "std::rt::lang_start::{{closure}}",
            ),
            (
                "_$LT$shop..Cart$u20$as$u20$core..fmt..Display$GT$::fmt",
                "<shop::Cart as core::fmt::Display>::fmt",
            ),
            (
                "core::ptr::drop_in_place$LT$$LP$$RF$str$C$$BP$u8$RP$$GT$",
                "core::ptr::drop_in_place<(&str,*u8)>",
            ),
            ("shop::a.b", "shop::a.b"),
        ];
        for (path, wanted) in told {
            assert_eq!(readable(&format!("{path}::{HASH}")), wanted);
            let optimised = format!("{path}::{HASH} [opt]");
            assert_eq!(readable(&optimised), format!("{wanted} [opt]"));
        }
    }

    #[test]
    fn a_name_without_such_a_hash_stays_as_it_is() {
        let names = [
            "",
            "main",
            "shop::h73e36946bc72b30",
            "shop::h73e36946bc72b3080",
            "shop::h73E36946BC72B308",
            "shop::hxyzxyzxyzxyzxyz1",
            "::h73e36946bc72b308",
            "h73e36946bc72b308",
            "a$LT$b..c",
            "std::rt::lang_start_internal::{closure#0} [opt]",
            "shop::h73e36946bc72b308::more",
            "price_of(int)",
        ];
        for name in names {
            assert_eq!(readable(name), name);
        }
    }

    #[test]
    fn what_is_no_sign_or_none_that_shows_stays_as_it_is() {
        for part in [
            "$",
            "a$b",
            "$XX$",
            "$u$",
            "$u202e$",
            "$ua$",
            "$u0$",
            "$ud800$",
            "$u110000$",
            "_x",
            "$ué$",
        ] {
            assert_eq!(
                readable(&format!("p::{part}::{HASH}")),
                format!("p::{part}")
            );
        }
        assert_eq!(readable(&format!("p::$x$LT$::{HASH}")), "p::$x<");
        assert_eq!(readable(&format!("p::caf$ue9$::{HASH}")), "p::café");
    }
}
