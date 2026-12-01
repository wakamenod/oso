//! Whether a public key signed a SHA-256 digest, through the Security framework, for the proofs
//! of a browser extension's CRX package (ADR 0206, step B5): RSA with PKCS #1 v1.5 padding, and
//! ECDSA over P-256 with a DER signature, the two kinds Chromium's CRX3 verifier accepts. The
//! caller hashes the signed message itself and gives the key as its `SubjectPublicKeyInfo`,
//! which `der` reads for the system.
//!
//! Must not depend on: anything but its parent's bindings.

use std::ffi::{c_long, c_uchar, c_void};
use std::ptr;

use super::Cf;
use super::der;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecAttrKeyType: *const c_void;
    static kSecAttrKeyTypeRSA: *const c_void;
    static kSecAttrKeyTypeECSECPrimeRandom: *const c_void;
    static kSecAttrKeyClass: *const c_void;
    static kSecAttrKeyClassPublic: *const c_void;
    static kSecKeyAlgorithmRSASignatureDigestPKCS1v15SHA256: *const c_void;
    static kSecKeyAlgorithmECDSASignatureDigestX962SHA256: *const c_void;
    fn SecKeyCreateWithData(
        data: *const c_void,
        attributes: *const c_void,
        error: *mut *const c_void,
    ) -> *const c_void;
    fn SecKeyVerifySignature(
        key: *const c_void,
        algorithm: *const c_void,
        signed: *const c_void,
        signature: *const c_void,
        error: *mut *const c_void,
    ) -> u8;
}

// CoreFoundation.
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFDataCreate(
        allocator: *const c_void,
        bytes: *const c_uchar,
        length: c_long,
    ) -> *const c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: c_long,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
}

/// The kind of a public key, and so of its signatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// An RSA key; its signatures use PKCS #1 v1.5 padding over SHA-256.
    Rsa,
    /// A P-256 key; its signatures are ECDSA over SHA-256, in DER.
    EcP256,
}

/// Whether `signature` is the signature of the SHA-256 `digest` by the key of `kind` whose DER
/// `SubjectPublicKeyInfo` is `spki`. A key of another kind or form, or a key or a signature the
/// system cannot read, counts as no signature.
#[must_use]
pub fn verify_digest(kind: KeyKind, spki: &[u8], digest: &[u8; 32], signature: &[u8]) -> bool {
    let Some((found, key)) = der::public_key(spki) else {
        return false;
    };
    if found != kind {
        return false;
    }
    let Some(key) = public_key(kind, key) else {
        return false;
    };
    let (Some(digest), Some(signature)) = (data(digest), data(signature)) else {
        return false;
    };
    // SAFETY: a static of the Security framework, read once it is linked.
    let algorithm = unsafe {
        match kind {
            KeyKind::Rsa => kSecKeyAlgorithmRSASignatureDigestPKCS1v15SHA256,
            KeyKind::EcP256 => kSecKeyAlgorithmECDSASignatureDigestX962SHA256,
        }
    };
    let mut error = ptr::null();
    // SAFETY: `key`, `digest` and `signature` are live objects and `algorithm` the framework's
    // constant; an error written to `error` is owned by `Cf` below.
    let verified = unsafe {
        SecKeyVerifySignature(
            key.0.as_ptr(),
            algorithm,
            digest.0.as_ptr(),
            signature.0.as_ptr(),
            &raw mut error,
        )
    };
    drop(Cf::new(error));
    verified != 0
}

/// The public key of `kind` in `bytes`, as the system reads it.
fn public_key(kind: KeyKind, bytes: &[u8]) -> Option<Cf> {
    let bytes = data(bytes)?;
    // SAFETY: statics of the Security framework, read once it is linked.
    let (keys, values) = unsafe {
        let key_type = match kind {
            KeyKind::Rsa => kSecAttrKeyTypeRSA,
            KeyKind::EcP256 => kSecAttrKeyTypeECSECPrimeRandom,
        };
        (
            [kSecAttrKeyType, kSecAttrKeyClass],
            [key_type, kSecAttrKeyClassPublic],
        )
    };
    // SAFETY: `keys` and `values` hold two live CF objects each, which the dictionary retains;
    // the callbacks are CoreFoundation's own; the dictionary is owned by `Cf`.
    let attributes = Cf::new(unsafe {
        CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            2,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        )
    })?;
    let mut error = ptr::null();
    // SAFETY: `bytes` and `attributes` are live objects; the key and an error are owned by `Cf`.
    let key =
        unsafe { SecKeyCreateWithData(bytes.0.as_ptr(), attributes.0.as_ptr(), &raw mut error) };
    drop(Cf::new(error));
    Cf::new(key)
}

/// `bytes` as a `CFData`, copied.
fn data(bytes: &[u8]) -> Option<Cf> {
    let length = c_long::try_from(bytes.len()).ok()?;
    // SAFETY: `bytes` is valid for `length` bytes during the call, which copies them; the data
    // is owned by `Cf`.
    Cf::new(unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), length) })
}

#[cfg(test)]
mod tests {
    use super::super::Sha256;
    use super::{KeyKind, verify_digest};

    // Made with `openssl` for these tests: a P-256 key and an RSA key, each as its DER
    // `SubjectPublicKeyInfo` and with its signature of "oso".
    const EC_KEY: &str = "3059301306072a8648ce3d020106082a8648ce3d030107034200046c2c808a4b432ebba37531cd9eec20631dc37221d79c65e354a47ac637607d9a628e5044532d632ec8a1f46df08d1ce77d1dbbfaa2e180388710433f5bd67419";
    const EC_SIGNATURE: &str = "3046022100e7f95c5ed4f9195fd7feb804ba1c39e27d9c76ed7001c9695e074139b04ecbba022100a20f7def5416c48ae12504a2589c85eca1a99aca8563288d06228c60351cbaa7";
    const RSA_KEY: &str = "30820122300d06092a864886f70d01010105000382010f003082010a0282010100ced1ade181bd45188f0a8b89ebe341ae83c0ceca2939c185b82c356d2f6cfa7ac26806d6b4c3463f3f3fa8f787ed0f387a4fe739b7bc7067d106052929797a714c989af396a9fc549f3a4da11f83c54669ba36bd13f3095d31118ba112355551b61a48067d197f4c898fa166a55dff6ac75ebd53819ca1931d01172de80b12f0004723f2da2dbdc1f013157d1122dc2e0ba000b30d605c8cec3c6195a54b232bba29f63e65b91aa5207564efbaa34f174aa8eab19842f37932fb74870f90b75d823b53564c72b3d368947f134b9402e2e4e723614666bc3385abd8c4c79080c3e26ffa31c934f9cb378023464aeb8319fd1d97a0991729ac1e5d97ca245f0a270203010001";
    const RSA_SIGNATURE: &str = "c871028a84a01c10eae8ed94d4bfd9efed98fd23dd9f039aeb924ba683acc6620d1adb9330862cef1b059fbe1d02921c15183398e5d3b97dda899815293e591f2244e2cb28b630be3f9e69d96f6c02bf4feaa9046980bffc6d8c2b09dfb204d796a513956d2cc41e785a2c9435bf49265c4bb2f80157ef5c414350c455f27d972317d2ad2fb385d11cb6c2a4f3e970b7b04e5d8f1b678829c0011ba97b1ae63222a64cc6df43322b2cac29e43d319cdb07d5b5e667e9554259f558ae5085c6973c1a34215df0180c63e30f78aed0afde507e953ca8c018d63a5479ca028779c382825a803b289728ad9a2bc2f80f42532754fc9694f0fcb91092997af55a5471";

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    fn digest(text: &[u8]) -> [u8; 32] {
        let mut hasher = Sha256::new();
        // In two parts, as a CRX's message is hashed.
        hasher.update(&text[..1]);
        hasher.update(&text[1..]);
        hasher.finish()
    }

    #[test]
    fn each_kind_verifies_its_own_signature_and_only_of_its_digest() {
        let oso = digest(b"oso");
        let other = digest(b"osa");
        for (kind, key, signature) in [
            (KeyKind::EcP256, EC_KEY, EC_SIGNATURE),
            (KeyKind::Rsa, RSA_KEY, RSA_SIGNATURE),
        ] {
            let (key, signature) = (bytes(key), bytes(signature));
            assert!(verify_digest(kind, &key, &oso, &signature), "{kind:?}");
            assert!(!verify_digest(kind, &key, &other, &signature), "{kind:?}");
            let mut flipped = signature.clone();
            let last = flipped.len() - 1;
            flipped[last] ^= 1;
            assert!(!verify_digest(kind, &key, &oso, &flipped), "{kind:?}");
        }
        // A key read as the other kind verifies nothing.
        let ec = (bytes(EC_KEY), bytes(EC_SIGNATURE));
        assert!(!verify_digest(KeyKind::Rsa, &ec.0, &oso, &ec.1));
        let rsa = (bytes(RSA_KEY), bytes(RSA_SIGNATURE));
        assert!(!verify_digest(KeyKind::EcP256, &rsa.0, &oso, &rsa.1));
    }

    #[test]
    fn garbage_keys_and_signatures_verify_nothing() {
        let digest = [7_u8; 32];
        for kind in [KeyKind::Rsa, KeyKind::EcP256] {
            assert!(!verify_digest(kind, b"", &digest, b""));
            assert!(!verify_digest(kind, &[4; 65], &digest, &[0x30, 0]));
            assert!(!verify_digest(kind, &bytes(EC_KEY), &digest, b"x"));
        }
    }

    #[test]
    fn a_hash_fed_in_parts_is_the_whole_ones() {
        let hex: String = digest(b"oso").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "4919f53a959de9fbdea48ce1fcbb2e0fd0a6de0c20334df14c3431ec2373156d"
        );
    }
}
