//! Saving a picture oso shows, such as a device's (ADR 0357) or a preview's (ADR 0360), to a new
//! file.
//!
//! Must not depend on: `app`, winit or the GPU; the caller runs it off the UI thread.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::Path;

/// Writes `picture` to a new file at `path`, never over one there nor through a link; one not
/// written whole goes.
pub(crate) fn save_new(mut picture: impl Read, path: &Path) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let copied = std::io::copy(&mut picture, &mut file);
    if let Err(e) = copied {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, File};

    use super::save_new;
    use crate::saver::tests::Scratch;

    #[test]
    fn a_picture_goes_to_a_new_file_only_and_never_through_a_link() {
        let dir = Scratch::new("picture");
        let at = |name: &str| dir.path().join(name);
        fs::write(at("from.png"), "picture").unwrap();
        let from = || File::open(at("from.png")).unwrap();
        save_new(from(), &at("to.png")).unwrap();
        assert_eq!(fs::read_to_string(at("to.png")).unwrap(), "picture");
        fs::write(at("there.png"), "mine").unwrap();
        assert!(save_new(from(), &at("there.png")).is_err());
        assert_eq!(fs::read_to_string(at("there.png")).unwrap(), "mine");
        std::os::unix::fs::symlink(at("elsewhere"), at("link.png")).unwrap();
        assert!(save_new(from(), &at("link.png")).is_err());
        assert!(!at("elsewhere").exists());
    }
}
