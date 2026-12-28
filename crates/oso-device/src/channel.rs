//! The messages between oso and the device helper over a control stream's pair, with the
//! memory's descriptor (ADR 0357, step 2; ADR 0133).
//!
//! Must not depend on: `client`; it moves whole messages, and what they mean is the client's.
//!
//! - oso holds one end, and the helper the end it inherited as its descriptor 3.
//! - [`Asked::Memory`] comes with exactly one descriptor, and every other message with none. A
//!   message with any other number is an error, and what came is closed.
//! - A read takes only the bytes of one message, so nothing of a later one is lost.
//! - Before a message there may be a long time, as a still screen sends nothing. Once one has
//!   begun, its rest has [`MESSAGE_TIME`]. A read that ran out of time ends the channel's use, as
//!   part of a message may be lost.

use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::time::Instant;

use oso_platform::control::ControlStream;

use crate::limits::MESSAGE_TIME;
use crate::message::{self, Asked, Told};

/// One end of the helper's connection.
#[derive(Debug)]
pub struct Channel(ControlStream);

impl Channel {
    /// The channel over `stream`: one end of [`ControlStream::pair`], or the end the helper took
    /// with [`ControlStream::inherited`].
    ///
    /// # Errors
    ///
    /// If the stream takes no bound on its writes.
    pub fn new(stream: ControlStream) -> io::Result<Self> {
        // A peer that reads nothing more must not hold the writer for ever.
        stream.set_write_timeout(Some(MESSAGE_TIME))?;
        Ok(Self(stream))
    }

    /// The stream under it, to end it from another thread.
    pub fn stream(&self) -> &ControlStream {
        &self.0
    }

    /// Tells oso `told`.
    ///
    /// # Errors
    ///
    /// If oso has closed its end, or did not read for [`MESSAGE_TIME`].
    pub fn tell(&self, told: &Told) -> io::Result<()> {
        self.0.send_with_fds(&told.encode(), &[])
    }

    /// Gives the helper the memory of `len` bytes behind `memory`.
    ///
    /// # Errors
    ///
    /// If the helper has ended, or did not read for [`MESSAGE_TIME`].
    pub fn give_memory(&self, len: u32, memory: BorrowedFd<'_>) -> io::Result<()> {
        self.0
            .send_with_fds(&Asked::Memory { len }.encode(), &[memory])
    }

    /// Gives the helper `place` back.
    ///
    /// # Errors
    ///
    /// If the helper has ended, or did not read for [`MESSAGE_TIME`].
    pub fn free(&self, place: u8) -> io::Result<()> {
        self.0.send_with_fds(&Asked::Free { place }.encode(), &[])
    }

    /// Asks the helper for a touch or a press.
    ///
    /// # Errors
    ///
    /// If the helper has ended, or did not read for [`MESSAGE_TIME`]; and for the memory, which
    /// goes with [`Self::give_memory`].
    pub fn ask(&self, asked: Asked) -> io::Result<()> {
        if matches!(asked, Asked::Memory { .. }) {
            return Err(wrong_fds());
        }
        self.0.send_with_fds(&asked.encode(), &[])
    }

    /// The next thing the helper tells, waited for until `until`, or as long as it takes.
    ///
    /// # Errors
    ///
    /// `TimedOut` past its time, and else if the helper has ended or sent no message.
    pub fn told(&self, until: Option<Instant>) -> io::Result<Told> {
        match self.receive(until)? {
            (body, fds) if fds.is_empty() => Told::decode(&body).map_err(invalid),
            _ => Err(wrong_fds()),
        }
    }

    /// The next thing oso asks, with the memory's descriptor if it is [`Asked::Memory`], waited
    /// for as long as it takes.
    ///
    /// # Errors
    ///
    /// If oso has closed its end or sent no message, or the message came with a descriptor it
    /// must not have, or without the one it must.
    pub fn asked(&self) -> io::Result<(Asked, Option<OwnedFd>)> {
        let (body, mut fds) = self.receive(None)?;
        let asked = Asked::decode(&body).map_err(invalid)?;
        let wanted = usize::from(matches!(asked, Asked::Memory { .. }));
        if fds.len() != wanted {
            return Err(wrong_fds());
        }
        Ok((asked, fds.pop()))
    }

    /// The body of the next message, and every descriptor that came with its bytes.
    fn receive(&self, until: Option<Instant>) -> io::Result<(Vec<u8>, Vec<OwnedFd>)> {
        let mut fds = Vec::new();
        let mut head = [0u8; 4];
        let (first, rest) = head.split_at_mut(1);
        self.fill(first, &mut fds, until)?;
        let until = until.unwrap_or_else(|| Instant::now() + MESSAGE_TIME);
        self.fill(rest, &mut fds, Some(until))?;
        let mut body = vec![0u8; message::body_len(head).map_err(invalid)?];
        self.fill(&mut body, &mut fds, Some(until))?;
        Ok((body, fds))
    }

    /// Fills `buf` exactly by `until`, adding what descriptors come to `fds`.
    fn fill(
        &self,
        buf: &mut [u8],
        fds: &mut Vec<OwnedFd>,
        until: Option<Instant>,
    ) -> io::Result<()> {
        let mut filled = 0;
        while filled < buf.len() {
            let left = until.map(|until| until.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.0.set_read_timeout(left)?;
            match self.0.recv_with_fds(&mut buf[filled..], fds) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => filled += read,
                // A bounded read that ran out says either; the loop's next turn ends it.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted
                            | io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

fn invalid(error: message::Error) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("not a device message: {error:?}"),
    )
}

fn wrong_fds() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "a message with the wrong number of descriptors",
    )
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Write};
    use std::os::fd::AsFd;
    use std::time::{Duration, Instant};

    use oso_platform::control::ControlStream;

    use super::Channel;
    use crate::message::{Asked, Told};

    fn pair() -> (Channel, Channel) {
        let (oso, helper) = ControlStream::pair().unwrap();
        (Channel::new(oso).unwrap(), Channel::new(helper).unwrap())
    }

    fn soon() -> Option<Instant> {
        Some(Instant::now() + Duration::from_millis(50))
    }

    #[test]
    fn the_memory_brings_its_descriptor_and_nothing_else_does() {
        let (oso, helper) = pair();
        let (_reader, writer) = std::io::pipe().unwrap();
        oso.give_memory(12, writer.as_fd()).unwrap();
        oso.free(1).unwrap();
        let (asked, fd) = helper.asked().unwrap();
        assert_eq!((asked, fd.is_some()), (Asked::Memory { len: 12 }, true));
        let (asked, fd) = helper.asked().unwrap();
        assert_eq!((asked, fd.is_some()), (Asked::Free { place: 1 }, false));
        helper.tell(&Told::Off).unwrap();
        assert_eq!(oso.told(None).unwrap(), Told::Off);
    }

    #[test]
    fn a_descriptor_too_many_or_too_few_is_refused() {
        let (_reader, writer) = std::io::pipe().unwrap();
        let (oso, helper) = pair();
        let memory = Asked::Memory { len: 1 }.encode();
        oso.stream().send_with_fds(&memory, &[]).unwrap();
        assert!(helper.asked().is_err());
        let (oso, helper) = pair();
        let free = Asked::Free { place: 0 }.encode();
        (oso.stream().send_with_fds(&free, &[writer.as_fd()])).unwrap();
        assert!(helper.asked().is_err());
        (helper
            .stream()
            .send_with_fds(&Told::Off.encode(), &[writer.as_fd()]))
        .unwrap();
        assert!(oso.told(None).is_err());
    }

    #[test]
    fn a_wait_ends_at_its_time_also_in_the_middle_of_a_message() {
        let (oso, helper) = pair();
        assert_eq!(oso.told(soon()).unwrap_err().kind(), ErrorKind::TimedOut);
        let mut raw = helper.stream().try_clone().unwrap();
        raw.write_all(&[5, 0]).unwrap();
        assert_eq!(oso.told(soon()).unwrap_err().kind(), ErrorKind::TimedOut);
    }

    #[test]
    fn a_closed_end_or_a_bad_length_is_an_error_not_a_wait() {
        let (oso, helper) = pair();
        let mut raw = helper.stream().try_clone().unwrap();
        raw.write_all(&u32::MAX.to_le_bytes()).unwrap();
        assert_eq!(oso.told(None).unwrap_err().kind(), ErrorKind::InvalidData);
        drop((helper, raw));
        assert_eq!(oso.told(None).unwrap_err().kind(), ErrorKind::UnexpectedEof);
    }
}
