//! Tests of the names read for the float `claude` opens (ADR 0333): only the transcript where the
//! session's directory's slug says, by rank, never through a link, at most so many, and read
//! again only once changed; on transcripts written to a scratch directory.
//!
//! Must not depend on: `app` or `dispatch`; or on the person's own transcripts.

use std::path::{Path, PathBuf};

use super::{Cache, MAX_TITLED, titles};
use crate::sessions::history::slug_of;
use crate::sessions::identity::SessionId;

/// A directory of its own under the system's temporary one, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("oso-titles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Writes `lines` as the transcript of `id`, whose session ran in `directory`.
    fn transcript(&self, directory: &Path, id: &SessionId, lines: &[&str]) -> PathBuf {
        let dir = self.0.join(slug_of(directory));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{id}.jsonl"));
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(n: u8) -> SessionId {
    SessionId::from_random([n; 16])
}

const USER: &str = r#"{"type":"user","message":{"role":"user","content":"hi"},"cwd":"/p/w"}"#;
const AI: &str = r#"{"type":"ai-title","aiTitle":"Speed up the chart","sessionId":"x"}"#;
const CUSTOM: &str = r#"{"type":"custom-title","customTitle":"chart work","sessionId":"x"}"#;

fn read(projects: &Path, wanted: &[(SessionId, &Path)], cache: &mut Cache) -> Vec<Option<String>> {
    let wanted = (wanted.iter())
        .map(|(id, dir)| (id.clone(), dir.to_path_buf()))
        .collect();
    (titles(projects, wanted, cache).into_iter())
        .map(|(_, title)| title)
        .collect()
}

#[test]
fn the_name_the_person_gave_comes_before_claude_s_and_none_is_none() {
    let scratch = Scratch::new("rank");
    let dir = Path::new("/p/w");
    scratch.transcript(dir, &id(1), &[USER, AI, CUSTOM]);
    scratch.transcript(dir, &id(2), &[USER, AI]);
    scratch.transcript(dir, &id(3), &[USER]);
    let mut cache = Cache::default();
    let wanted = [(id(1), dir), (id(2), dir), (id(3), dir), (id(4), dir)];
    assert_eq!(
        read(&scratch.0, &wanted, &mut cache),
        [
            Some("chart work".into()),
            Some("Speed up the chart".into()),
            None,
            None
        ]
    );
}

#[test]
fn only_the_slug_s_directory_is_looked_in() {
    let scratch = Scratch::new("slug");
    // The transcript sits under another project's slug: not looked for there.
    scratch.transcript(Path::new("/p/other"), &id(1), &[USER, AI]);
    let mut cache = Cache::default();
    assert_eq!(
        read(&scratch.0, &[(id(1), Path::new("/p/w"))], &mut cache),
        [None]
    );
}

#[test]
fn a_link_is_never_read() {
    let scratch = Scratch::new("link");
    let dir = Path::new("/p/w");
    let real = scratch.transcript(Path::new("/p/elsewhere"), &id(9), &[USER, AI]);
    let link = scratch
        .0
        .join(slug_of(dir))
        .join(format!("{}.jsonl", id(1)));
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut cache = Cache::default();
    assert_eq!(read(&scratch.0, &[(id(1), dir)], &mut cache), [None]);
}

#[test]
fn a_name_is_read_again_only_once_its_transcript_changed() {
    let scratch = Scratch::new("cache");
    let dir = Path::new("/p/w");
    let path = scratch.transcript(dir, &id(1), &[USER, AI]);
    let mut cache = Cache::default();
    assert_eq!(
        read(&scratch.0, &[(id(1), dir)], &mut cache),
        [Some("Speed up the chart".into())]
    );
    // The cache answers while the length and time are the same: a planted entry shows so.
    let (len, changed, mut kept) = cache.read.remove(&path).unwrap();
    kept.title = Some("from the cache".into());
    cache.read.insert(path.clone(), (len, changed, kept));
    assert_eq!(
        read(&scratch.0, &[(id(1), dir)], &mut cache),
        [Some("from the cache".into())]
    );
    // Renamed since: read again.
    scratch.transcript(dir, &id(1), &[USER, AI, CUSTOM]);
    assert_eq!(
        read(&scratch.0, &[(id(1), dir)], &mut cache),
        [Some("chart work".into())]
    );
}

#[test]
fn at_most_so_many_are_read_in_one_ask() {
    let scratch = Scratch::new("many");
    let dir = Path::new("/p/w");
    let ids: Vec<SessionId> = (0..=u8::try_from(MAX_TITLED).unwrap()).map(id).collect();
    for one in &ids {
        scratch.transcript(dir, one, &[USER, AI]);
    }
    let wanted: Vec<(SessionId, &Path)> = ids.iter().map(|one| (one.clone(), dir)).collect();
    let mut cache = Cache::default();
    let read = read(&scratch.0, &wanted, &mut cache);
    assert_eq!(read.len(), MAX_TITLED);
    assert!(read.iter().all(Option::is_some));
}
