//! How far an update of oso's is, in the selected window's header beside the language server's state
//! (ADR 0212): `dist-9 ━━━━━─────── 42%` while a build downloads, and `⠹ dist-9 verifying 3/4`
//! where there is no share to show. The filled part and the mark that turns are green, the colour of
//! what runs (ADR 0326). The mark draws as `*Spaces*` draws it, as an image unless `[ui] marks =
//! "text"` (ADR 0355).
//!
//! Must not depend on: the updater or its threads; it draws what the app gives it.

use oso_render::{Face, Span};

use super::{AT_SEGMENTS, HEADER_SPANS, PER_SEGMENT, Segment, UPDATE, UPDATE_AT, blank};

/// The bar's cells.
const BAR_CELLS: usize = 12;
/// What runs: the bar's filled part, and the mark, as a working session's is.
const RUNS: Face = Face::SessionWorking;
/// The bar full, and empty with the blank after it, to take each part from.
const FULL: &str = "━━━━━━━━━━━━";
const EMPTY: &str = "──────────── ";

/// What a header says of an update, its texts made before the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(dead_code, reason = "only a build with the browser updates itself")
)]
pub(in crate::app) enum UpdateShown {
    /// `build ` downloads, `percent` of it here, which `says` writes.
    Downloads {
        build: String,
        percent: u8,
        says: String,
    },
    /// Something with no share to show goes on: its mark, then ` words`.
    Goes { mark: String, words: String },
    /// The same, and it may wait for the person.
    MayWait(String),
}

#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(dead_code, reason = "only a build with the browser updates itself")
)]
impl UpdateShown {
    /// `words` of what goes on, after its `mark`.
    pub(in crate::app) fn goes(mark: char, words: &str) -> Self {
        Self::Goes {
            mark: mark.to_string(),
            words: format!(" {words}"),
        }
    }

    /// It with a blank more after its mark, which is wider than its cell where it draws as an image.
    pub(in crate::app) fn with_image(mut self) -> Self {
        if let Self::Goes { words, .. } = &mut self {
            words.insert(0, ' ');
        }
        self
    }

    /// `build`, of which `received` of its `size` bytes are here.
    pub(in crate::app) fn downloads(build: &str, received: u64, size: u64) -> Self {
        let percent = received.min(size).saturating_mul(100) / size.max(1);
        let percent = u8::try_from(percent.min(100)).unwrap_or(100);
        Self::Downloads {
            build: format!("{build} "),
            percent,
            says: format!("{percent}%"),
        }
    }
}

/// Where a header has the mark that turns.
pub(super) const AT_UPDATE: usize = AT_SEGMENTS + UPDATE_AT * PER_SEGMENT;

/// Whether a header of `spans` has a mark that turns, not a build's name or a bar.
pub(super) fn turns(spans: &[Span<'_>; HEADER_SPANS]) -> bool {
    is_mark(&spans[AT_UPDATE])
}

/// Whether `span`, the first of an update, is the mark of what goes on: that alone is one character.
pub(in crate::app::draw::tiled) fn is_mark(span: &Span<'_>) -> bool {
    span.text.chars().count() == 1
}

/// An update's segment of a header's right group, empty while there is none.
pub(super) fn segment(update: Option<&UpdateShown>, plain: Face) -> Segment<'_> {
    let mut spans = blank(plain);
    let span = |text, face| Span { text, face };
    match update {
        Some(UpdateShown::Downloads {
            build,
            percent,
            says,
        }) => {
            // Full only once all of it is here.
            let full = usize::from(*percent) * BAR_CELLS / 100 * '━'.len_utf8();
            spans = [
                span(&build[..], Face::Prompt),
                span(&FULL[..full], RUNS),
                span(&EMPTY[full..], Face::Prompt),
                span(&says[..], plain),
            ];
        }
        Some(UpdateShown::Goes { mark, words }) => {
            spans[0] = span(&mark[..], RUNS);
            spans[1] = span(&words[..], Face::Prompt);
        }
        Some(UpdateShown::MayWait(words)) => spans[0] = span(&words[..], Face::Warning),
        None => {}
    }
    Segment {
        spans,
        rank: UPDATE,
    }
}

/// Takes the bar out of an update's `segment`, whose percent says the same.
pub(super) fn drop_bar(segment: &mut Segment<'_>) {
    if segment.spans[3].text.is_empty() {
        return;
    }
    segment.spans[1].text = "";
    segment.spans[2].text = "";
}

/// What a modeline says of an update, after all else, so that it moves nothing: its gap, what
/// it is, and its percent. Its mark is as quiet as its words: the green is for a header's ground.
pub(in crate::app::draw::tiled) fn in_modeline(
    update: Option<&UpdateShown>,
    plain: Face,
) -> [Span<'_>; 3] {
    let mut segment = segment(update, plain);
    drop_bar(&mut segment);
    let [mut what, words, _, percent] = segment.spans;
    let rest = if words.text.is_empty() {
        percent
    } else {
        what.face = words.face;
        words
    };
    let gap = if what.text.is_empty() { "" } else { "  " };
    let gap = Span {
        text: gap,
        face: plain,
    };
    [gap, what, rest]
}

#[cfg(test)]
mod tests;
