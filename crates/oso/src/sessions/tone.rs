//! The sounds for what waits, computed (ADR 0358): short phrases of soft drops, each as a WAV file's
//! bytes in memory, and which one plays next.
//!
//! Must not depend on: `app`, `dispatch` or `config`; this is pure, and plays nothing.
//!
//! - A phrase takes 2 s and starts and ends in silence, so that it never clicks.
//! - All are equally loud, by the ear's own weighting of their pitches, so that none stands out as they
//!   come at random.

use std::f64::consts::TAU;

/// Samples a second.
const RATE: u32 = 44_100;

/// What a drop's share is of: with it, each phrase is as loud at a volume of 0.2 as the tone the
/// author found right.
const PEAK: f64 = 0.7;

/// What a drop has died away to at its end, of 1, and how long it takes from there to silence.
const FLOOR: f64 = 0.0001 / 0.2;
const RELEASE: f64 = 0.02;

/// One drop: a sine that rises and dies away.
struct Note {
    hertz: f64,
    /// When it starts, how long it rises and how long it dies away, in seconds.
    start: f64,
    rise: f64,
    fall: f64,
    /// Its loudest, of [`PEAK`].
    share: f64,
}

const fn note(hertz: f64, start: f64, rise: f64, fall: f64, share: f64) -> Note {
    Note {
        hertz,
        start,
        rise,
        fall,
        share,
    }
}

/// A sound, by its name in the settings.
pub struct Phrase {
    pub name: &'static str,
    notes: &'static [Note],
}

/// The sounds oso has, at most 16.
pub const PHRASES: &[Phrase] = &[
    // Two drops, two higher ones that answer, and one to settle.
    Phrase {
        name: "pairs",
        notes: &[
            note(523.25, 0.0, 0.025, 0.18, 0.53),
            note(659.26, 0.13, 0.025, 0.34, 0.66),
            note(587.33, 0.58, 0.025, 0.18, 0.53),
            note(783.99, 0.71, 0.025, 0.34, 0.63),
            note(659.26, 1.14, 0.03, 0.85, 0.66),
        ],
    },
    // Two that ask, a breath, and three that answer.
    Phrase {
        name: "answer",
        notes: &[
            note(659.26, 0.0, 0.025, 0.35, 0.53),
            note(987.77, 0.2, 0.025, 0.62, 0.6),
            note(880.0, 0.92, 0.025, 0.35, 0.53),
            note(659.26, 1.12, 0.025, 0.4, 0.57),
            note(783.99, 1.34, 0.03, 0.65, 0.6),
        ],
    },
    // Four low ones that rise slowly.
    Phrase {
        name: "calm",
        notes: &[
            note(440.0, 0.0, 0.06, 0.55, 0.81),
            note(523.25, 0.36, 0.06, 0.55, 0.81),
            note(392.0, 0.74, 0.06, 0.6, 0.9),
            note(349.23, 1.1, 0.07, 0.85, 0.9),
        ],
    },
    // Four that sway back to a low one.
    Phrase {
        name: "cradle",
        notes: &[
            note(440.0, 0.0, 0.04, 0.5, 0.61),
            note(587.33, 0.31, 0.04, 0.5, 0.65),
            note(440.0, 0.62, 0.04, 0.5, 0.58),
            note(523.25, 0.95, 0.05, 0.98, 0.72),
        ],
    },
    // A long one, then three down.
    Phrase {
        name: "sigh",
        notes: &[
            note(659.26, 0.0, 0.05, 0.7, 0.67),
            note(587.33, 0.5, 0.04, 0.42, 0.57),
            note(493.88, 0.75, 0.04, 0.5, 0.57),
            note(392.0, 1.05, 0.06, 0.87, 0.63),
        ],
    },
    // Five that swell and return.
    Phrase {
        name: "window",
        notes: &[
            note(349.23, 0.0, 0.04, 0.5, 0.64),
            note(440.0, 0.25, 0.04, 0.5, 0.64),
            note(587.33, 0.5, 0.04, 0.62, 0.76),
            note(523.25, 0.88, 0.04, 0.5, 0.64),
            note(440.0, 1.18, 0.05, 0.75, 0.68),
        ],
    },
];

/// Which of [`PHRASES`] may play, a bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chosen(u16);

impl Chosen {
    /// Every one of them.
    pub fn all() -> Self {
        (0..PHRASES.len()).fold(Self::default(), Self::with)
    }

    /// The one called `name`.
    pub fn named(name: &str) -> Option<Self> {
        let at = PHRASES.iter().position(|phrase| phrase.name == name)?;
        Some(Self::default().with(at))
    }

    fn with(self, at: usize) -> Self {
        Self(self.0 | 1 << at)
    }

    pub fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The place in [`PHRASES`] of the next to play, by a `random` number: not `last`, unless it is the
    /// only one chosen.
    pub fn pick(self, last: Option<usize>, random: u64) -> Option<usize> {
        let chosen: Vec<usize> = (0..PHRASES.len())
            .filter(|at| self.0 & 1 << at != 0)
            .collect();
        let others: Vec<usize> = (chosen.iter().copied())
            .filter(|at| Some(*at) != last)
            .collect();
        let from = if others.is_empty() { chosen } else { others };
        let count = u64::try_from(from.len()).ok().filter(|count| *count > 0)?;
        from.get(usize::try_from(random % count).ok()?).copied()
    }
}

impl Note {
    fn end(&self) -> f64 {
        self.start + self.rise + self.fall + RELEASE
    }

    /// Its sample at `at` seconds of the sound.
    fn at(&self, at: f64) -> f64 {
        let t = at - self.start;
        let peak = PEAK * self.share;
        let loud = if t < 0.0 {
            0.0
        } else if t < self.rise {
            peak * t / self.rise
        } else if t < self.rise + self.fall {
            peak * (FLOOR / peak).powf((t - self.rise) / self.fall)
        } else {
            FLOOR * (1.0 - (t - self.rise - self.fall) / RELEASE).max(0.0)
        };
        loud * (TAU * self.hertz * t).sin()
    }
}

/// The samples of `notes`, from -1 to 1.
fn samples(notes: &[Note]) -> Vec<f64> {
    let end = notes.iter().map(Note::end).fold(0.0, f64::max);
    let mut samples = Vec::new();
    for n in 0u32.. {
        let at = f64::from(n) / f64::from(RATE);
        samples.push(notes.iter().map(|drop| drop.at(at)).sum());
        if at >= end {
            break;
        }
    }
    samples
}

/// `phrase` as a WAV file: one channel of 16 bits.
pub fn wav(phrase: &Phrase) -> Vec<u8> {
    const BYTES: u16 = 2;
    let samples = samples(phrase.notes);
    let data = u32::try_from(samples.len()).unwrap_or(0) * u32::from(BYTES);
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    // PCM, one channel.
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * u32::from(BYTES)).to_le_bytes());
    wav.extend(BYTES.to_le_bytes());
    wav.extend((BYTES * 8).to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    for sample in samples {
        #[expect(clippy::cast_possible_truncation, reason = "clamped to 16 bits")]
        let sample = (sample.clamp(-1.0, 1.0) * f64::from(i16::MAX)).round() as i16;
        wav.extend(sample.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::f64::consts::TAU;

    use super::{Chosen, Note, PEAK, PHRASES, RATE, samples, wav};

    #[test]
    fn each_starts_and_ends_in_silence_and_never_clips_or_steps() {
        for phrase in PHRASES {
            let (name, samples) = (phrase.name, samples(phrase.notes));
            assert_eq!(samples.first(), Some(&0.0), "{name}");
            assert!(samples.last().unwrap().abs() < 1e-9, "{name}");
            assert!(samples.iter().all(|s| s.abs() < PEAK), "{name}");
            // No step between two samples that its notes together do not make.
            let slopes = phrase.notes.iter().map(|note| note.share * note.hertz);
            let steepest = PEAK * TAU * slopes.sum::<f64>() / f64::from(RATE) * 1.1;
            assert!(
                samples.windows(2).all(|w| (w[1] - w[0]).abs() < steepest),
                "{name}"
            );
        }
    }

    /// How much of a pitch the ear hears, by the A weighting, 1 at 1000 Hz.
    fn heard(hertz: f64) -> f64 {
        let f = hertz * hertz;
        let near = ((f + 107.7_f64.powi(2)) * (f + 737.9_f64.powi(2))).sqrt();
        let part = 12194_f64.powi(2) * f * f;
        1.2589 * part / ((f + 20.6_f64.powi(2)) * near * (f + 12194_f64.powi(2)))
    }

    /// The loudest eighth of a second of `notes`, in decibels.
    fn loudness(notes: &[Note]) -> f64 {
        let energy: Vec<f64> = (0..f64::from(RATE) as usize * 2)
            .map(|n| {
                let at = n as f64 / f64::from(RATE);
                (notes.iter())
                    .map(|note| (note.at(at) * heard(note.hertz)).powi(2))
                    .sum()
            })
            .collect();
        let span = RATE as usize / 8;
        let loudest = (energy.chunks(span / 8).map(|c| c.iter().sum::<f64>()))
            .collect::<Vec<_>>()
            .windows(8)
            .map(|w| w.iter().sum::<f64>())
            .fold(0.0, f64::max);
        10.0 * (loudest / span as f64).log10()
    }

    #[test]
    fn all_are_as_loud_as_the_tone_the_author_found_right() {
        // Its two drops, at the same volume.
        let right = loudness(&[
            super::note(523.0, 0.0, 0.025, 0.16, 0.8),
            super::note(659.0, 0.13, 0.025, 0.26, 1.0),
        ]);
        for phrase in PHRASES {
            let loud = loudness(phrase.notes);
            assert!(
                (loud - right).abs() < 0.5,
                "{}: {loud}, {right}",
                phrase.name
            );
        }
    }

    #[test]
    fn each_is_a_wav_file_of_two_seconds() {
        for phrase in PHRASES {
            let wav = wav(phrase);
            let word = |at: usize| u32::from_le_bytes(wav[at..at + 4].try_into().unwrap());
            assert_eq!((&wav[..4], &wav[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
            assert_eq!(word(4) as usize, wav.len() - 8);
            assert_eq!(&wav[36..40], b"data");
            assert_eq!(word(40) as usize, wav.len() - 44);
            assert_eq!(word(24), RATE);
            let seconds = f64::from(word(40)) / f64::from(word(28));
            assert!((1.8..2.2).contains(&seconds), "{}: {seconds}", phrase.name);
        }
    }

    #[test]
    fn the_names_are_their_own_and_none_is_a_word_of_the_settings() {
        let names: HashSet<_> = PHRASES.iter().map(|phrase| phrase.name).collect();
        assert_eq!(names.len(), PHRASES.len());
        assert!(!names.contains("all") && !names.contains("none"));
        assert!(PHRASES.len() <= 16, "a bit for each");
    }

    #[test]
    fn the_next_is_any_of_the_chosen_but_the_last() {
        let of = |name| Chosen::named(name).unwrap();
        let (first, second, third) = (PHRASES[0].name, PHRASES[1].name, PHRASES[2].name);
        assert_eq!(Chosen::default().pick(None, 7), None);
        assert_eq!(Chosen::named("no such"), None);
        assert_eq!(of(second).pick(Some(1), 7), Some(1), "the only one again");
        let three = of(first).and(of(second)).and(of(third));
        let next = |last| {
            (0..12)
                .map(|n| three.pick(last, n).unwrap())
                .collect::<HashSet<_>>()
        };
        assert_eq!(next(None), HashSet::from([0, 1, 2]));
        assert_eq!(next(Some(1)), HashSet::from([0, 2]));
        assert_eq!(next(Some(9)), HashSet::from([0, 1, 2]), "chosen no more");
        let all: HashSet<_> = (0..64)
            .filter_map(|n| Chosen::all().pick(None, n))
            .collect();
        assert_eq!(all.len(), PHRASES.len());
    }
}
