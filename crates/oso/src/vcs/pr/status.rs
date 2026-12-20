//! A pull request's state by its number, as `gh pr view N --json` [`STATUS_FIELDS`] gives it,
//! for a space's pull requests (ADR 0243): whether it is open, a draft, merged or closed, and
//! when it was made and ended, and of a merged one its base, head and merge commit, which tell
//! whether it landed (ADR 0275); and an open one's review and checks ([`CHECKS_FIELDS`]).
//!
//! Must not depend on: `app`, `dispatch`, processes or the file system; a pure reader of what
//! `gh` wrote. Its title is anyone's words (ADR 0127, Q13), kept as text.

use serde_json::Value;

use super::{Counts, Review, counts_of, cross_of, review_of, seconds, text};

/// The fields of `gh pr view --json` a space's pull request is read again with.
pub(crate) const STATUS_FIELDS: &str = "number,state,isDraft,title,headRefName,isCrossRepository,createdAt,mergedAt,closedAt,\
    baseRefName,headRefOid,mergeCommit";
/// The most bytes of one answer read.
pub(crate) const MAX_STATUS: usize = 64 * 1024;

/// Where a pull request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PullState {
    Open,
    Draft,
    Merged,
    Closed,
}

impl PullState {
    /// Its word in the record and on a row.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Draft => "draft",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }

    /// The state [`Self::word`] names.
    pub(crate) fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "open" => Self::Open,
            "draft" => Self::Draft,
            "merged" => Self::Merged,
            "closed" => Self::Closed,
            _ => return None,
        })
    }

    /// Whether it may still change: open or a draft.
    pub(crate) fn is_open(self) -> bool {
        matches!(self, Self::Open | Self::Draft)
    }
}

/// A pull request's state as `gh` read it by number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PullStatus {
    pub(crate) number: u64,
    pub(crate) state: PullState,
    pub(crate) title: String,
    /// Its head branch.
    pub(crate) branch: String,
    /// Whether its head is in another repository, a fork's.
    pub(crate) cross: bool,
    /// When it was made, in seconds since 1970.
    pub(crate) created: Option<u64>,
    /// When it was merged or closed, in seconds since 1970.
    pub(crate) ended: Option<u64>,
    /// The branch it is into, if `gh` gave a plain one.
    pub(crate) base: Option<String>,
    /// Its head commit and, merged, the commit its merge made, if `gh` gave full ids.
    pub(crate) head: Option<String>,
    pub(crate) merge: Option<String>,
}

/// The pull request in `gh pr view --json` [`STATUS_FIELDS`]'s answer; `None` for an answer of
/// another shape.
pub(crate) fn read_status(json: &[u8]) -> Option<PullStatus> {
    let value = serde_json::from_slice::<Value>(json).ok()?;
    let at = |field: &str| value.get(field).and_then(Value::as_str).and_then(seconds);
    let draft = value.get("isDraft").and_then(Value::as_bool) == Some(true);
    let state = match value.get("state")?.as_str()? {
        "OPEN" if draft => PullState::Draft,
        "OPEN" => PullState::Open,
        "MERGED" => PullState::Merged,
        "CLOSED" => PullState::Closed,
        _ => return None,
    };
    let ended = match state {
        PullState::Merged => at("mergedAt"),
        PullState::Closed => at("closedAt"),
        PullState::Open | PullState::Draft => None,
    };
    Some(PullStatus {
        number: value.get("number")?.as_u64()?,
        state,
        title: text(value.get("title")?)?,
        branch: text(value.get("headRefName")?)?,
        cross: cross_of(&value),
        created: at("createdAt"),
        ended,
        base: (value.get("baseRefName").and_then(text))
            .filter(|base| crate::git::plain_branch(base)),
        head: value.get("headRefOid").and_then(oid),
        merge: (value.get("mergeCommit"))
            .and_then(|commit| commit.get("oid"))
            .and_then(oid),
    })
}

/// The fields of `gh pr view --json` an open pull request's review and checks are read with.
pub(crate) const CHECKS_FIELDS: &str = "number,isDraft,reviewDecision,statusCheckRollup";

/// An open pull request's review and checks as `gh` read them by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PullChecks {
    pub(crate) number: u64,
    pub(crate) draft: bool,
    pub(crate) review: Option<Review>,
    pub(crate) counts: Counts,
}

/// The review and checks in `gh pr view --json` [`CHECKS_FIELDS`]'s answer; `None` for an answer
/// of another shape.
pub(crate) fn read_checks(json: &[u8]) -> Option<PullChecks> {
    let value = serde_json::from_slice::<Value>(json).ok()?;
    Some(PullChecks {
        number: value.get("number")?.as_u64()?,
        draft: value.get("isDraft")?.as_bool()?,
        review: review_of(value.get("reviewDecision")),
        counts: counts_of(value.get("statusCheckRollup")),
    })
}

/// A full commit id, as `gh` writes one.
pub(super) fn oid(value: &Value) -> Option<String> {
    let id = value.as_str()?;
    (id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::{Counts, Review};
    use super::{PullState, read_checks, read_status};

    #[test]
    fn an_open_one_s_review_and_checks_are_read() {
        let answer =
            br#"{"number":7,"isDraft":false,"reviewDecision":"APPROVED","statusCheckRollup":[
            {"status":"COMPLETED","conclusion":"SUCCESS"},{"status":"IN_PROGRESS"}]}"#;
        let read = read_checks(answer).unwrap();
        assert_eq!((read.number, read.draft), (7, false));
        assert_eq!(read.review, Some(Review::Approved));
        let counts = Counts {
            pass: 1,
            fail: 0,
            pending: 1,
        };
        assert_eq!(read.counts, counts);
        assert_eq!(read_checks(b"[]"), None);
        assert_eq!(read_checks(br#"{"isDraft":false}"#), None);
    }

    #[test]
    fn reads_each_state() {
        let answer = |state: &str, draft: bool| {
            format!(
                r#"{{"number":12,"state":"{state}","isDraft":{draft},"title":"Fix","headRefName":"fix",
                "isCrossRepository":false,"createdAt":"2026-12-06T10:00:00Z",
                "mergedAt":"2026-12-06T11:00:00Z","closedAt":"2026-12-06T11:00:00Z"}}"#
            )
        };
        let read = |state: &str, draft: bool| read_status(answer(state, draft).as_bytes()).unwrap();
        assert_eq!(read("OPEN", false).state, PullState::Open);
        assert_eq!(read("OPEN", true).state, PullState::Draft);
        assert_eq!(read("OPEN", false).ended, None);
        let merged = read("MERGED", false);
        assert_eq!(merged.state, PullState::Merged);
        assert_eq!(merged.created, Some(1_796_551_200));
        assert_eq!(merged.ended, Some(1_796_554_800));
        assert_eq!(read("CLOSED", false).state, PullState::Closed);
        assert_eq!(merged.branch, "fix");
        assert!(!merged.cross);
        assert_eq!((merged.base, merged.head, merged.merge), (None, None, None));
    }

    #[test]
    fn a_merged_one_gives_its_base_head_and_merge_commit() {
        let head = "a".repeat(40);
        let merge = "b".repeat(40);
        let answer = format!(
            r#"{{"number":3,"state":"MERGED","isDraft":false,"title":"x","headRefName":"b",
            "baseRefName":"develop","headRefOid":"{head}","mergeCommit":{{"oid":"{merge}"}}}}"#
        );
        let read = read_status(answer.as_bytes()).unwrap();
        assert_eq!(read.base.as_deref(), Some("develop"));
        assert_eq!((read.head, read.merge), (Some(head), Some(merge)));
        let odd = r#"{"number":3,"state":"MERGED","title":"x","headRefName":"b",
            "baseRefName":"-x","headRefOid":"abc","mergeCommit":null}"#;
        let read = read_status(odd.as_bytes()).unwrap();
        assert_eq!((read.base, read.head, read.merge), (None, None, None));
    }

    #[test]
    fn another_shape_is_none() {
        assert_eq!(read_status(b"[]"), None);
        assert_eq!(read_status(b"{\"number\":1}"), None);
        let unknown = br#"{"number":1,"state":"LOCKED","title":"x","headRefName":"b"}"#;
        assert_eq!(read_status(unknown), None);
        let missing_dates = br#"{"number":1,"state":"MERGED","title":"x","headRefName":"b"}"#;
        let read = read_status(missing_dates).unwrap();
        assert_eq!((read.created, read.ended), (None, None));
    }

    #[test]
    fn words_go_both_ways() {
        for state in [
            PullState::Open,
            PullState::Draft,
            PullState::Merged,
            PullState::Closed,
        ] {
            assert_eq!(PullState::from_word(state.word()), Some(state));
        }
        assert_eq!(PullState::from_word("OPEN"), None);
    }
}
