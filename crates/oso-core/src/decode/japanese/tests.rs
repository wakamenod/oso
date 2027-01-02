//! Tests of files in Shift_JIS and EUC-JP (ADR 0384, step 8): what is taken for which, however a file is split, and
//! what is not.
//!
//! Must not depend on: `rope` or `display_map`.

use proptest::prelude::*;

use super::*;
use crate::decode::{Decoder, FileInfo, GUESS_BYTES};

const SALES: &str =
    "日付,店舗,備考\r\n2026-10-01,渋谷店,贈答用\r\n2026-10-02,横浜駅前店,雨のため来客少なめ。\r\n";
const PROSE: &str = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。";

fn bytes(text: &str, encoding: Encoding) -> Vec<u8> {
    let encoder = match encoding {
        Encoding::Utf8 => return text.as_bytes().to_vec(),
        Encoding::ShiftJis => SHIFT_JIS,
        Encoding::EucJp => EUC_JP,
    };
    let (bytes, _, lost) = encoder.encode(text);
    assert!(!lost, "{text}");
    bytes.into_owned()
}

/// What `bytes` are read as, in pieces that end at `splits`, in `encoding` or as they say.
fn read(bytes: &[u8], splits: &[usize], encoding: Option<Encoding>) -> (Decoded, FileInfo) {
    let mut decoder = Decoder::of(encoding);
    let (mut whole, mut piece) = (Decoded::default(), Decoded::default());
    let mut take = |piece: &mut Decoded| {
        whole.text.truncate(whole.text.len() - piece.taken_back);
        assert!(
            whole
                .invalid
                .last()
                .is_none_or(|last| last.0 < whole.text.len())
        );
        let base = whole.text.len();
        whole.text.push_str(&piece.text);
        let invalid = piece.invalid.iter().map(|&(at, byte)| (base + at, byte));
        whole.invalid.extend(invalid);
        piece.clear();
    };
    let mut from = 0;
    for &split in splits {
        let split = split.clamp(from, bytes.len());
        decoder.decode(&bytes[from..split], &mut piece);
        take(&mut piece);
        from = split;
    }
    decoder.decode(&bytes[from..], &mut piece);
    take(&mut piece);
    decoder.finish(&mut piece);
    take(&mut piece);
    (whole, decoder.info())
}

fn guessed(bytes: &[u8]) -> (String, Encoding) {
    let (out, info) = read(bytes, &[], None);
    (out.text, info.encoding)
}

#[test]
fn japanese_text_is_read_in_what_it_is_in() {
    for text in [SALES, PROSE, "氏名\n", "a,b\n1,テスト\n", "コーヒー"] {
        for encoding in Encoding::ALL {
            // Kanji alone are in EUC-JP as Korean is in its own.
            if encoding == Encoding::EucJp && text == "氏名\n" {
                assert_eq!(guessed(&bytes(text, encoding)).1, Encoding::Utf8);
                continue;
            }
            let read = guessed(&bytes(text, encoding));
            assert_eq!(read, (text.to_owned(), encoding), "{encoding:?}");
        }
    }
    let (_, info) = read(&bytes(SALES, Encoding::ShiftJis), &[], None);
    assert_eq!(info.line_ending, crate::decode::LineEnding::Crlf);
}

/// Half-width katakana among the rest, as old files have them, and characters that Windows alone writes.
#[test]
fn what_old_files_of_windows_hold_is_read() {
    for text in ["ｶﾌﾞｼｷｶﾞｲｼｬ 株式会社 御中\n", "①渋谷店 ㈱山田製茶 髙橋 様\n"]
    {
        assert_eq!(
            guessed(&bytes(text, Encoding::ShiftJis)),
            (text.to_owned(), Encoding::ShiftJis)
        );
    }
}

#[test]
fn what_is_not_surely_japanese_stays_utf_8_with_its_bytes() {
    let cases: [(&str, &[u8]); 9] = [
        ("Latin-1", b"Caf\xe9 \xe0 No\xebl, \xe9t\xe9, na\xefve, \xc0 bient\xf4t\n"),
        ("German", b"\xdcbung gro\xdfer V\xf6gel, M\xe4rz, K\xf6ln\n"),
        ("quotes of Windows", b"don\x92t, it\x92s, \x93Hello\x94 and \x93Bye\x94, we\x92re\n"),
        ("Russian", b"\xcf\xf0\xe8\xe2\xe5\xf2 \xec\xe8\xf0, \xea\xe0\xea \xe4\xe5\xeb\xe0 \xf1\xe5\xe3\xee\xe4\xed\xff\n"),
        ("Korean", b"\xb4\xeb\xc7\xd1\xb9\xce\xb1\xb9 \xbc\xad\xbf\xef \xb0\xa1\xb3\xaa\xb4\xd9\n"),
        ("Chinese", b"\xd6\xd0\xb9\xfa \xb1\xb1\xbe\xa9 \xc4\xe3\xba\xc3\n"),
        ("noise", b"\xff\xfe\xfd\xfc\xfb\xfa\x80\x81\n"),
        ("one lone byte", b"a\xe9"),
        ("a start of a character", b"ab\xe3\x81"),
    ];
    for (what, bytes) in cases {
        let (out, info) = read(bytes, &[], None);
        assert_eq!(info.encoding, Encoding::Utf8, "{what}: {}", out.text);
        assert_eq!(
            (out, info),
            read(bytes, &[], Some(Encoding::Utf8)),
            "{what}"
        );
    }
}

/// A file in UTF-8 with a fault is not read as another, wherever the fault is.
#[test]
fn a_fault_in_utf_8_leaves_it_utf_8() {
    for at in [0, 3, 30, PROSE.len()] {
        let mut file = PROSE.as_bytes().to_vec();
        file.insert(at, 0x93);
        let (out, info) = read(&file, &[], None);
        assert_eq!(info.encoding, Encoding::Utf8);
        assert_eq!(out.invalid, [(at, 0x93)]);
    }
    // Past what is looked at, whatever follows.
    let mut file = PROSE.repeat(GUESS_BYTES / PROSE.len() + 1).into_bytes();
    let start = file.len();
    file.extend(bytes(&PROSE.repeat(40), Encoding::ShiftJis));
    let (out, info) = read(&file, &[], None);
    assert_eq!((info.encoding, out.invalid[0].0), (Encoding::Utf8, start));
}

/// A byte that is wrong in Shift_JIS or EUC-JP is kept as one, one that a piece ends in too.
#[test]
fn a_wrong_byte_is_kept() {
    for (encoding, wrong) in [(Encoding::ShiftJis, 0x85), (Encoding::EucJp, 0xb0)] {
        let text = PROSE.repeat(8);
        let mut file = bytes(&text, encoding);
        let start = file.len();
        file.extend([wrong, b' ', b'a']);
        for split in [start, start + 1, start + 2] {
            let (out, info) = read(&file, &[split], None);
            assert_eq!(
                (info.encoding, out.text),
                (encoding, format!("{text}\u{fffd} a"))
            );
            assert_eq!(out.invalid, [(text.len(), wrong)], "{encoding:?} {split}");
        }
    }
}

/// Half-width katakana that happen to be UTF-8 are shown as that until the rest says better.
#[test]
fn what_was_read_too_soon_is_taken_back() {
    let text = format!("a,ﾃｩﾃｩ{PROSE}");
    let file = bytes(&text, Encoding::ShiftJis);
    let mut decoder = Decoder::of(None);
    let mut piece = Decoded::default();
    decoder.decode(&file[..6], &mut piece);
    assert_eq!(piece.text, "a,éé");
    piece.clear();
    decoder.decode(&file[6..], &mut piece);
    decoder.finish(&mut piece);
    assert_eq!((piece.taken_back, &*piece.text), (4, &text[2..]));
}

#[test]
fn a_chosen_encoding_counts_whatever_the_bytes_say() {
    let korean = b"\xb4\xeb\xc7\xd1";
    let (out, info) = read(korean, &[1, 3], Some(Encoding::EucJp));
    assert_eq!((info.encoding, out.invalid.len()), (Encoding::EucJp, 0));
    assert_eq!(out.text.chars().count(), 2);
    let (out, info) = read(
        &bytes(PROSE, Encoding::EucJp),
        &[],
        Some(Encoding::ShiftJis),
    );
    assert_eq!(info.encoding, Encoding::ShiftJis);
    assert_ne!(out.text, PROSE);
    let marked = [crate::decode::BOM, PROSE.as_bytes()].concat();
    assert!(read(&marked, &[2], None).1.bom);
}

/// A binary file is no text, whatever bytes follow.
#[test]
fn a_binary_file_is_not_guessed() {
    let file = [b"\0\0".as_slice(), &bytes(PROSE, Encoding::ShiftJis)].concat();
    let (_, info) = read(&file, &[], None);
    assert!(info.binary && info.encoding == Encoding::Utf8);
}

#[test]
fn encodings_have_names() {
    for encoding in Encoding::ALL {
        assert_eq!(Encoding::named(encoding.name()), Some(encoding));
        let small = encoding.name().to_lowercase();
        assert_eq!(Encoding::named(&small), Some(encoding));
    }
    assert_eq!(Encoding::named("latin-1"), None);
}

proptest! {
    /// However a file is split, it is read alike; and one in UTF-8 as such.
    #[test]
    fn the_pieces_make_no_difference(
        text in "([a-z,\n]|[あ-ん]|[ァ-ヶ]|[一二三日月木本店品名]|[ｱ-ﾜ]){0,60}",
        encoding in prop::sample::select(Encoding::ALL.to_vec()),
        noise in prop::collection::vec((0usize..200, any::<u8>()), 0..3),
        splits in prop::collection::vec(0usize..200, 0..6),
    ) {
        let mut file = bytes(&text, encoding);
        for (at, byte) in noise.iter().copied() {
            file.insert(at.min(file.len()), byte);
        }
        let mut splits = splits;
        splits.sort_unstable();
        let whole = read(&file, &[], None);
        prop_assert_eq!(&read(&file, &splits, None), &whole);
        let each: Vec<usize> = (0..file.len()).collect();
        prop_assert_eq!(&read(&file, &each, None), &whole);
        for chosen in Encoding::ALL {
            prop_assert_eq!(read(&file, &splits, Some(chosen)), read(&file, &[], Some(chosen)));
        }
        if noise.is_empty() && encoding == Encoding::Utf8 {
            prop_assert_eq!((whole.0.text, whole.1.encoding), (text, Encoding::Utf8));
        }
    }

    /// Any bytes at all, in any pieces.
    #[test]
    fn any_bytes_are_read_alike_in_any_pieces(
        file in prop::collection::vec(prop_oneof![any::<u8>(), 0x80u8..=0xff, 0x20u8..0x7f], 0..80),
        splits in prop::collection::vec(0usize..80, 0..6),
    ) {
        let mut splits = splits;
        splits.sort_unstable();
        let whole = read(&file, &[], None);
        prop_assert_eq!(read(&file, &splits, None), whole);
    }
}
