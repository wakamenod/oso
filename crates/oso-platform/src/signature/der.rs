//! A public key, read out of its DER `SubjectPublicKeyInfo` for the Security framework, which
//! takes an RSA key as PKCS #1's `RSAPublicKey` and a P-256 key as its point (ADR 0206, step
//! B5). Only those two forms are read, the ones Chromium's CRX3 verifier accepts, with their
//! algorithm's identifier matched byte for byte; anything else, or any byte left over, refuses
//! the key.
//!
//! Must not depend on: anything but the kinds of key; it reads bytes only.

use super::KeyKind;

/// `rsaEncryption` (1.2.840.113549.1.1.1) and its NULL parameters, as DER.
const RSA_ALGORITHM: &[u8] = &[
    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
];

/// `id-ecPublicKey` (1.2.840.10045.2.1) over `prime256v1` (1.2.840.10045.3.1.7), as DER.
const EC_P256_ALGORITHM: &[u8] = &[
    0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d,
    0x03, 0x01, 0x07,
];

const SEQUENCE: u8 = 0x30;
const BIT_STRING: u8 = 0x03;
const INTEGER: u8 = 0x02;

/// The longest RSA modulus taken, in bytes: 8,192 bits, and a leading zero. Chromium's own cap
/// is 16,384 bits; store keys are 2,048 or 4,096.
const MOST_MODULUS: usize = 8192 / 8 + 1;
/// The longest RSA exponent taken, in bytes: 33 bits, as BoringSSL's cap, and a leading zero.
const MOST_EXPONENT: usize = 5;

/// The kind of the key in `spki` and the key as the system takes it, or `None` if it is not
/// one of the two forms.
pub(super) fn public_key(spki: &[u8]) -> Option<(KeyKind, &[u8])> {
    let (info, rest) = element(spki, SEQUENCE)?;
    if !rest.is_empty() {
        return None;
    }
    let (algorithm, rest) = element(info, SEQUENCE)?;
    let (bits, rest) = element(rest, BIT_STRING)?;
    if !rest.is_empty() {
        return None;
    }
    // No unused bits in the last byte.
    let (&0, key) = bits.split_first()? else {
        return None;
    };
    if algorithm == RSA_ALGORITHM {
        // The key is a SEQUENCE of its modulus and exponent, bounded so that no crafted key
        // makes a verification slow, and read whole by the system.
        let (pair, after) = element(key, SEQUENCE)?;
        let (modulus, rest) = element(pair, INTEGER)?;
        let (exponent, rest) = element(rest, INTEGER)?;
        let fits = after.is_empty()
            && rest.is_empty()
            && positive(modulus, MOST_MODULUS)
            && positive(exponent, MOST_EXPONENT)
            && (exponent.len() < MOST_EXPONENT || (exponent[0] == 0 && exponent[1] <= 1));
        fits.then_some((KeyKind::Rsa, key))
    } else if algorithm == EC_P256_ALGORITHM {
        (key.len() == 65 && key[0] == 0x04).then_some((KeyKind::EcP256, key))
    } else {
        None
    }
}

/// Whether `integer`, a DER INTEGER's contents, is positive and at most `most` bytes.
fn positive(integer: &[u8], most: usize) -> bool {
    !integer.is_empty()
        && integer.len() <= most
        && integer[0] < 0x80
        && integer.iter().any(|&b| b != 0)
}

/// The contents of the DER element of type `tag` that `bytes` starts with, and what follows
/// it. Lengths must be in DER's shortest form.
fn element(bytes: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&found, rest) = bytes.split_first()?;
    if found != tag {
        return None;
    }
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = match first {
        0..=0x7f => (usize::from(first), rest),
        0x81 => {
            let (&byte, rest) = rest.split_first()?;
            (byte >= 0x80).then_some((usize::from(byte), rest))?
        }
        0x82 => {
            let (pair, rest) = rest.split_first_chunk::<2>()?;
            let length = usize::from(u16::from_be_bytes(*pair));
            (length >= 0x100).then_some((length, rest))?
        }
        _ => return None,
    };
    (rest.len() >= length).then(|| rest.split_at(length))
}

#[cfg(test)]
mod tests {
    use super::super::KeyKind;
    use super::{EC_P256_ALGORITHM, public_key};

    /// An EC P-256 SPKI wrapped around `point`.
    fn ec(point: &[u8]) -> Vec<u8> {
        let mut algorithm = vec![0x30, u8::try_from(EC_P256_ALGORITHM.len()).unwrap()];
        algorithm.extend_from_slice(EC_P256_ALGORITHM);
        let mut bits = vec![0x03, u8::try_from(point.len() + 1).unwrap(), 0];
        bits.extend_from_slice(point);
        let mut inner = algorithm;
        inner.extend_from_slice(&bits);
        let mut spki = vec![0x30, u8::try_from(inner.len()).unwrap()];
        spki.extend_from_slice(&inner);
        spki
    }

    #[test]
    fn a_p256_key_gives_its_point() {
        let mut point = vec![4];
        point.extend_from_slice(&[9; 64]);
        let spki = ec(&point);
        assert_eq!(public_key(&spki), Some((KeyKind::EcP256, &point[..])));
        // A compressed point, a short one, trailing bytes, and a cut one are refused.
        let mut compressed = vec![2];
        compressed.extend_from_slice(&[9; 64]);
        assert_eq!(public_key(&ec(&compressed)), None);
        assert_eq!(public_key(&ec(&point[..64])), None);
        let mut longer = spki.clone();
        longer.push(0);
        assert_eq!(public_key(&longer), None);
        assert_eq!(public_key(&spki[..spki.len() - 1]), None);
        assert_eq!(public_key(&[]), None);
    }

    /// DER of `tag` around `contents`, its length in the shortest form.
    fn der(tag: u8, contents: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        match contents.len() {
            n @ 0..=0x7f => out.push(u8::try_from(n).unwrap()),
            n @ 0x80..=0xff => out.extend([0x81, u8::try_from(n).unwrap()]),
            n => {
                out.push(0x82);
                out.extend(u16::try_from(n).unwrap().to_be_bytes());
            }
        }
        out.extend_from_slice(contents);
        out
    }

    /// An RSA SPKI around a key of `modulus` and `exponent`, as INTEGER contents.
    fn rsa(modulus: &[u8], exponent: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let key = der(0x30, &[der(0x02, modulus), der(0x02, exponent)].concat());
        let mut bits = vec![0];
        bits.extend_from_slice(&key);
        let inner = [der(0x30, super::RSA_ALGORITHM), der(0x03, &bits)].concat();
        (der(0x30, &inner), key)
    }

    #[test]
    fn an_rsa_key_gives_its_pkcs1_sequence_within_bounds() {
        let mut modulus = vec![0];
        modulus.extend([0xc5; 256]);
        let (spki, key) = rsa(&modulus, &[1, 0, 1]);
        assert_eq!(public_key(&spki), Some((KeyKind::Rsa, &key[..])));
        // A length not in its shortest form.
        let mut loose = spki.clone();
        loose[1] = 0x83;
        assert_eq!(public_key(&loose), None);
        // A modulus past 8,192 bits, an exponent past 33 bits, and a negative one.
        let mut huge = vec![0];
        huge.extend([0xc5; 1025]);
        assert_eq!(public_key(&rsa(&huge, &[1, 0, 1]).0), None);
        assert_eq!(public_key(&rsa(&modulus, &[0, 2, 0, 0, 1]).0), None);
        assert!(public_key(&rsa(&modulus, &[0, 1, 0, 0, 1]).0).is_some());
        assert_eq!(public_key(&rsa(&modulus, &[0x7f, 0, 0, 0, 1]).0), None);
        assert_eq!(public_key(&rsa(&modulus, &[0x81]).0), None);
        let short = [0x30, 0x81, 0x05, 0x30, 0x00, 0x03, 0x01, 0x00];
        assert_eq!(public_key(&short), None);
    }
}
