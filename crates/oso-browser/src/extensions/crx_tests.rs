//! The tests of verifying a CRX3 package, on packages made for them, and its header parser's
//! fuzz target.
//!
//! Must not depend on: the network or the state directory; the packages are the tests' own.

use std::path::Path;

use oso_platform::signature::KeyKind;
use proptest::prelude::*;

use super::{Publishers, id_of, parse, verify};
use crate::extensions::testing::{PACKAGE, PUBLISHER, Scratch, TEST};

const ID: &str = TEST.id;

fn verified(bytes: &[u8], id: &str, publishers: &[[u8; 32]]) -> Result<u64, String> {
    let scratch = Scratch::new("crx");
    let path = scratch.path().join("p.crx");
    std::fs::write(&path, bytes).unwrap();
    verify(&path, id, Publishers::OneOf(publishers), None).map(|v| v.archive)
}
#[test]
fn the_test_package_verifies_and_names_its_developer_key_and_archive() {
    let scratch = Scratch::new("crx");
    let path = scratch.path().join("p.crx");
    std::fs::write(&path, PACKAGE).unwrap();
    let verified = verify(&path, ID, Publishers::OneOf(&[PUBLISHER]), None).unwrap();
    let header = parse(&PACKAGE[12..usize::try_from(verified.archive).unwrap()]).unwrap();
    assert_eq!(header.proofs.len(), 2);
    assert_eq!(header.proofs[0].kind, KeyKind::Rsa);
    assert_eq!(header.proofs[1].kind, KeyKind::EcP256);
    assert_eq!(verified.developer_key, header.proofs[0].key);
    assert_eq!(id_of(header.crx_id), ID);
    let archive = &PACKAGE[usize::try_from(verified.archive).unwrap()..];
    assert_eq!(&archive[..4], b"PK\x03\x04");
}

#[test]
fn another_id_or_no_known_publisher_is_refused() {
    let other = "ddkjiahejlhfcafbddmgiahcphecmpfh";
    let why = verified(PACKAGE, other, &[PUBLISHER]).unwrap_err();
    assert!(why.contains("another extension's package"), "{why}");
    let why = verified(PACKAGE, ID, &[[0; 32]]).unwrap_err();
    assert_eq!(why, "it has no proof by the Chrome Web Store");
    let why = verified(PACKAGE, ID, &[]).unwrap_err();
    assert_eq!(why, "it has no proof by the Chrome Web Store");
}

#[test]
fn a_changed_archive_or_a_cut_package_is_refused() {
    let mut changed = PACKAGE.to_vec();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    let why = verified(&changed, ID, &[PUBLISHER]).unwrap_err();
    assert_eq!(why, "a proof's signature does not verify");
    let mut longer = PACKAGE.to_vec();
    longer.push(0);
    assert!(verified(&longer, ID, &[PUBLISHER]).is_err());
    for cut in [0, 3, 11, 12, 100] {
        assert!(
            verified(&PACKAGE[..cut], ID, &[PUBLISHER]).is_err(),
            "{cut}"
        );
    }
}

#[test]
fn another_format_or_a_header_too_large_is_refused() {
    let mut crx2 = PACKAGE.to_vec();
    crx2[4] = 2;
    assert_eq!(
        verified(&crx2, ID, &[PUBLISHER]).unwrap_err(),
        "it is not a CRX3 package"
    );
    let mut diff = PACKAGE.to_vec();
    diff[..4].copy_from_slice(b"CrOD");
    assert_eq!(
        verified(&diff, ID, &[PUBLISHER]).unwrap_err(),
        "it is no CRX package"
    );
    let mut huge = PACKAGE.to_vec();
    huge[8..12].copy_from_slice(&(1_u32 << 20).to_le_bytes());
    assert_eq!(
        verified(&huge, ID, &[PUBLISHER]).unwrap_err(),
        "its header is too large"
    );
}

#[test]
fn a_header_with_a_zip_token_a_second_signed_header_or_a_bad_id_is_refused() {
    // Field 4 (unsigned verified contents) holding a ZIP end-of-directory token.
    assert_eq!(
        parse(b"\x22\x04PK\x05\x06").unwrap_err(),
        "its header holds a ZIP token"
    );
    let signed = |id: &[u8]| {
        let mut field = vec![0x0a, u8::try_from(id.len()).unwrap()];
        field.extend_from_slice(id);
        let mut out = vec![0x82, 0xf1, 0x04, u8::try_from(field.len()).unwrap()];
        out.extend_from_slice(&field);
        out
    };
    assert!(parse(&signed(&[1; 16])).is_ok());
    assert!(parse(&signed(&[1; 15])).is_err());
    let mut twice = signed(&[1; 16]);
    twice.extend_from_slice(&signed(&[2; 16]));
    assert!(parse(&twice).is_err());
    // A group, and a field number 0.
    assert!(parse(&[0x0b]).is_err());
    assert!(parse(&[0x02, 0x00]).is_err());
}

/// The test package with its header's first field, the developer's RSA proof, changed by
/// `change`, and the header's size made to fit.
fn with_first_proof(change: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let size = u32::from_le_bytes(PACKAGE[8..12].try_into().unwrap()) as usize;
    let header = &PACKAGE[12..12 + size];
    // A tag, then the proof's length as a varint of two bytes (it is over 127 and under 16,384).
    let length = usize::from(header[1] & 0x7f) | usize::from(header[2]) << 7;
    let first = &header[..3 + length];
    let mut new_header = change(first);
    new_header.extend_from_slice(&header[3 + length..]);
    let mut package = PACKAGE[..8].to_vec();
    package.extend_from_slice(&u32::try_from(new_header.len()).unwrap().to_le_bytes());
    package.extend_from_slice(&new_header);
    package.extend_from_slice(&PACKAGE[12 + size..]);
    package
}

#[test]
fn a_package_without_its_developers_proof_is_refused() {
    // The publisher's proof alone, which signs the same message, so still verifies.
    let without = with_first_proof(|_| Vec::new());
    assert_eq!(
        verified(&without, ID, &[PUBLISHER]).unwrap_err(),
        "it has no proof by its developer's key"
    );
}

#[test]
fn a_proof_under_another_kinds_field_is_refused() {
    // The developer's RSA proof moved to the ECDSA proofs' field.
    let moved = with_first_proof(|first| {
        let mut moved = first.to_vec();
        assert_eq!(moved[0], 0x12);
        moved[0] = 0x1a;
        moved
    });
    assert_eq!(
        verified(&moved, ID, &[PUBLISHER]).unwrap_err(),
        "a proof's signature does not verify"
    );
}

#[test]
#[ignore = "needs a real package from the Chrome Web Store, named by OSO_CRX and OSO_CRX_ID"]
fn a_real_web_store_package_verifies() {
    let path = std::env::var_os("OSO_CRX").expect("OSO_CRX");
    let id = std::env::var("OSO_CRX_ID").expect("OSO_CRX_ID");
    let publishers = Publishers::OneOf(&[crate::extensions::PUBLISHER]);
    let verified = verify(Path::new(&path), &id, publishers, None).unwrap();
    assert!(verified.archive > 12);
}

proptest! {
    /// Any bytes as a header are read or refused, never more.
    #[test]
    fn fuzz(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = parse(&bytes);
    }

    /// Any one byte of the test package changed refuses it.
    #[test]
    fn fuzz_one_changed_byte_is_refused(at in 0..PACKAGE.len(), xor in 1_u8..=255) {
        let mut changed = PACKAGE.to_vec();
        changed[at] ^= xor;
        prop_assert!(verified(&changed, ID, &[PUBLISHER]).is_err());
    }
}
