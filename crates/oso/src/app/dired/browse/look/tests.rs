//! Tests of `W`'s look at a listed file, on scratch directories.
//!
//! Must not depend on: the browser or a window; this is the look alone.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::checked;

struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let path = base.join(format!("osobrowse-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn look(directory: &Path, name: &str) -> Result<String, String> {
    let identity = oso_platform::file_meta::Directory::open(directory)
        .and_then(|opened| opened.identity())
        .unwrap();
    checked(directory, identity, &OsString::from(name))
}

#[test]
fn an_html_file_opens_at_its_real_place() {
    let scratch = Scratch::new("real");
    let dir = &scratch.0;
    fs::write(dir.join("a b.html"), "<p>x</p>").unwrap();
    fs::create_dir(dir.join("pages")).unwrap();
    fs::write(dir.join("pages/real.htm"), "").unwrap();
    symlink("pages/real.htm", dir.join("link.txt")).unwrap();
    let expected = |path: &str| format!("file://{}/{path}", dir.display()).replace(' ', "%20");
    assert_eq!(look(dir, "a b.html"), Ok(expected("a b.html")));
    // A link opens where it leads, judged by the name there.
    assert_eq!(look(dir, "link.txt"), Ok(expected("pages/real.htm")));
}

#[test]
fn anything_but_a_regular_html_file_is_refused() {
    let scratch = Scratch::new("refused");
    let dir = &scratch.0;
    fs::write(dir.join("notes.txt"), "").unwrap();
    fs::write(dir.join("noext"), "").unwrap();
    fs::write(dir.join("page.html"), "").unwrap();
    symlink("page.html", dir.join("named.html.lnk")).unwrap();
    symlink("nowhere.html", dir.join("dangling.html")).unwrap();
    fs::create_dir(dir.join("dir.html")).unwrap();
    assert_eq!(look(dir, "notes.txt"), Err("W opens an HTML file".into()));
    assert_eq!(look(dir, "noext"), Err("W opens an HTML file".into()));
    assert_eq!(
        look(dir, "dir.html"),
        Err("W opens a regular file only".into())
    );
    assert!(look(dir, "dangling.html").is_err());
    assert!(look(dir, "named.html.lnk").is_ok(), "judged where it leads");
}

#[test]
fn a_secret_on_the_way_or_a_changed_directory_is_refused() {
    let scratch = Scratch::new("secret");
    let dir = &scratch.0;
    fs::create_dir(dir.join(".ssh")).unwrap();
    fs::write(dir.join(".ssh/keys.html"), "").unwrap();
    fs::write(dir.join("ok.html"), "").unwrap();
    symlink(".ssh/keys.html", dir.join("innocent.html")).unwrap();
    assert_eq!(
        look(dir, "innocent.html"),
        Err("W opens no file that may hold secrets".into())
    );
    let changed = checked(dir, Some((0, 0)), &OsString::from("ok.html"));
    assert!(changed.unwrap_err().contains("changed since it was listed"));
}
