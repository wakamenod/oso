//! What is put into a session's message for an image oso kept: Claude Code's `@` reference, or its path in
//! words on opencode, which opens no picture over a size (ADR 0341, step 6.9).
//!
//! Must not depend on: `app`, or the disk: the file's length came with it.

use super::Kept;
use crate::sessions::driver::Driver;

/// The most bytes of a picture opencode's `read` tool opens: 2.6.7 says so itself, of one over it (measured).
const OPENCODE_OPENS: u64 = 20 << 20;

impl Kept {
    /// What is put into a session on `driver` for it, or why nothing is, in words for the echo area: on
    /// opencode the path after a word, which no command and no mention starts with.
    pub fn put_into(&self, driver: Driver) -> Result<String, String> {
        match driver {
            Driver::Claude => Ok(self.reference.clone()),
            Driver::Opencode if self.bytes > OPENCODE_OPENS => Err(format!(
                "The image on the clipboard is over {} MiB, which opencode does not open; nothing is put in",
                OPENCODE_OPENS >> 20
            )),
            Driver::Opencode => Ok(format!(" image {} ", self.path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// On opencode the path goes after a word, so that it starts no command, and never as a mention; one over
    /// what its tool opens is refused, and Claude Code's is not.
    #[test]
    fn an_image_goes_to_opencode_as_its_path_in_words_up_to_what_it_opens() {
        let kept = |bytes| Kept {
            path: PathBuf::from("/c/a.png"),
            reference: " @/c/a.png ".to_owned(),
            converted: false,
            bytes,
        };
        let most = 20 * 1024 * 1024;
        assert_eq!(
            kept(most).put_into(Driver::Opencode).unwrap(),
            " image /c/a.png "
        );
        let why = kept(most + 1).put_into(Driver::Opencode).unwrap_err();
        assert!(why.contains("over 20 MiB"), "{why}");
        assert_eq!(
            kept(most + 1).put_into(Driver::Claude).unwrap(),
            " @/c/a.png "
        );
    }
}
