//! Whether an emulator's own process listens where curl would call it (ADR 0380): what `lsof` says of that
//! one process and port, and the only way to the token.
//!
//! Must not depend on: how `lsof` or curl is run; what it wrote is given.
//!
//! - An emulator whose port is taken on 127.0.0.1 opens its interface on `[::1]` alone, and its file says
//!   nothing of it. A call to 127.0.0.1 would then reach whoever has the port there.
//! - Only the line for 127.0.0.1 and the port counts. Anything else is a no: no answer, another address, all
//!   addresses, or an end of `lsof` that is not its usual one.
//! - [`Reached`] is made here alone, and gives the token. So no call can be made without the look before it.
//!   Between that and curl's connection lie some milliseconds, in which the emulator could end.

use super::Found;

/// Why an emulator may not be called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::emulator) enum Unreached {
    /// Its process listens at the port on no address.
    Nowhere,
    /// It does, but not on 127.0.0.1.
    Elsewhere,
    /// `lsof` did not say.
    Unsure,
}

/// An emulator whose own process listened on 127.0.0.1 at its port just now.
#[derive(Debug)]
pub(in crate::emulator) struct Reached<'a>(&'a Found);

impl<'a> Reached<'a> {
    /// What `lsof -Fn` is asked for `found`: its process and its port, and the two together.
    pub(in crate::emulator) fn asks(found: &Found) -> [String; 7] {
        [
            "-nP".into(),
            "-a".into(),
            "-p".into(),
            found.process.id().to_string(),
            format!("-iTCP:{}", found.port),
            "-sTCP:LISTEN".into(),
            "-Fn".into(),
        ]
    }

    /// `found`, if `lsof` ended with `code` and `wrote` that it listens there, and it still is the process
    /// that it was.
    pub(in crate::emulator) fn of(
        found: &'a Found,
        code: Option<i32>,
        wrote: &str,
    ) -> Result<Self, Unreached> {
        match code {
            // It found none, and has nothing to say.
            Some(1) if wrote.is_empty() => return Err(Unreached::Nowhere),
            Some(0) => {}
            _ => return Err(Unreached::Unsure),
        }
        let its = format!("p{}", found.process.id());
        let mut processes = wrote.lines().filter(|line| line.starts_with('p'));
        if processes.next() != Some(&its) || processes.next().is_some() {
            return Err(Unreached::Unsure);
        }
        let here = format!("n127.0.0.1:{}", found.port);
        if !wrote.lines().any(|line| line == here) {
            return Err(Unreached::Elsewhere);
        }
        // Its number may be another's by now.
        match found.process.runs() {
            Ok(true) => Ok(Self(found)),
            _ => Err(Unreached::Unsure),
        }
    }

    pub(in crate::emulator) fn port(&self) -> u16 {
        self.0.port
    }

    /// The token itself, for the one line of curl's configuration that has it.
    pub(in crate::emulator) fn token(&self) -> &str {
        &self.0.token.0
    }
}

#[cfg(test)]
mod tests;
