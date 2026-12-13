//! Verifying a CRX3 package as Chromium's `crx_verifier.cc` does (ADR 0206, step B5), on a
//! file a caller copied into a private directory of its own: the magic `Cr24`, format 3, a
//! header that holds no ZIP end-of-directory token, its protocol buffer read strictly, every
//! proof's signature checked over `CRX3 SignedData\0`, the signed header's length and bytes, and
//! the archive, the developer's key named by the ID oso pins, and a proof by a publisher key oso
//! names, the Chrome Web Store's, but for the person's own extension (ADR 0311), which needs
//! none ([`Publishers::Own`]). The SHA-256 of that message is taken once, for every proof.
//!
//! Must not depend on: `store`, `answer` or `manifest`; callers give the file and what it must
//! be.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write as _};
use std::path::Path;

use oso_platform::signature::{KeyKind, Sha256, verify_digest};

/// The magic of a CRX file.
const MAGIC: &[u8; 4] = b"Cr24";
/// The context every proof signs first.
const CONTEXT: &[u8] = b"CRX3 SignedData\x00";
/// The most bytes of a header read: a Web Store package's is about 1.3 KiB.
const MOST_HEADER: u32 = 64 << 10;
/// The most proofs read.
const MOST_PROOFS: usize = 16;
/// ZIP's end-of-directory tokens, which a header may not hold, as Chromium refuses them.
const ZIP_TOKENS: [[u8; 4]; 3] = [*b"PK\x05\x06", *b"PK\x06\x07", *b"PK\x06\x06"];

/// The header's fields, by number.
const RSA_PROOF: u64 = 2;
const ECDSA_PROOF: u64 = 3;
const SIGNED_HEADER: u64 = 10_000;
/// A proof's fields.
const PROOF_KEY: u64 = 1;
const PROOF_SIGNATURE: u64 = 2;
/// The signed header's one field.
const CRX_ID: u64 = 1;

/// Which publisher's proof a package needs. Explicit, so that no empty list of publishers can
/// ever stand for "none needed".
#[derive(Debug, Clone, Copy)]
pub(super) enum Publishers<'a> {
    /// A proof by one of these keys, by the SHA-256 of their `SubjectPublicKeyInfo`: the
    /// Chrome Web Store's for a pinned extension, the stand-in's for the dev probe. None given
    /// proves nothing, so an empty list refuses every package.
    OneOf(&'a [[u8; 32]]),
    /// None: the person's own extension, proved by its developer key alone (ADR 0311).
    Own,
}

/// A package that verified.
#[derive(Debug)]
pub(super) struct Verified {
    /// The developer's public key, as DER `SubjectPublicKeyInfo`: what `manifest.json`'s `key`
    /// holds, in base64, for an unpacked copy to keep the package's ID.
    pub(super) developer_key: Vec<u8>,
    /// The SHA-256 of the whole package as read, to tell two packs apart.
    pub(super) sha256: [u8; 32],
    /// Where the ZIP archive starts in the file.
    #[cfg_attr(not(test), expect(dead_code, reason = "the tests read it"))]
    pub(super) archive: u64,
}

/// One proof: a key and its signature, by kind.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Proof<'a> {
    pub(super) kind: KeyKind,
    pub(super) key: &'a [u8],
    pub(super) signature: &'a [u8],
}

/// A header, read.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Header<'a> {
    pub(super) proofs: Vec<Proof<'a>>,
    /// The signed header's bytes, as they are signed.
    pub(super) signed: &'a [u8],
    /// The ID it declares, 16 bytes.
    pub(super) crx_id: &'a [u8],
}

/// Verifies the package at `path` as the one with the ID `id` (32 letters `a` to `p`), proved
/// as `publishers` asks; and, with `archive_to`, writes its ZIP archive there, a new file,
/// from the same reading, so that what is unpacked is what was verified. The caller removes
/// that file if this fails.
///
/// # Errors
///
/// Why it is refused, in words for the person.
pub(super) fn verify(
    path: &Path,
    id: &str,
    publishers: Publishers<'_>,
    archive_to: Option<&Path>,
) -> Result<Verified, String> {
    let file = File::open(path).map_err(unreadable)?;
    verify_reading(file, id, publishers, archive_to)
}

/// Why a package could not be read.
fn unreadable(e: io::Error) -> String {
    format!("the package could not be read: {e}")
}

/// [`verify`] of a package read from `file`, from its start.
///
/// # Errors
///
/// Why it is refused, in words for the person.
pub(super) fn verify_reading(
    mut file: impl Read,
    id: &str,
    publishers: Publishers<'_>,
    archive_to: Option<&Path>,
) -> Result<Verified, String> {
    let unwritable = |e: io::Error| format!("its archive could not be written: {e}");
    let mut archive = match archive_to {
        Some(to) => Some(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(to)
                .map_err(unwritable)?,
        ),
        None => None,
    };
    let mut start = [0_u8; 12];
    file.read_exact(&mut start)
        .map_err(|_| "it is no CRX package".to_owned())?;
    if &start[..4] != MAGIC {
        return Err("it is no CRX package".to_owned());
    }
    if u32::from_le_bytes([start[4], start[5], start[6], start[7]]) != 3 {
        return Err("it is not a CRX3 package".to_owned());
    }
    let size = u32::from_le_bytes([start[8], start[9], start[10], start[11]]);
    if size > MOST_HEADER {
        return Err("its header is too large".to_owned());
    }
    let mut bytes = vec![0_u8; size as usize];
    file.read_exact(&mut bytes)
        .map_err(|_| "its header is cut short".to_owned())?;
    let header = parse(&bytes)?;
    let developer = developer_proof(&header, id, publishers)?;
    let mut whole = Sha256::new();
    whole.update(&start);
    whole.update(&bytes);
    let mut hasher = Sha256::new();
    hasher.update(CONTEXT);
    let signed_size = u32::try_from(header.signed.len()).map_err(|_| "its header is too large")?;
    hasher.update(&signed_size.to_le_bytes());
    hasher.update(header.signed);
    let mut chunk = vec![0_u8; 1 << 20];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                hasher.update(&chunk[..read]);
                whole.update(&chunk[..read]);
                if let Some(archive) = &mut archive {
                    archive.write_all(&chunk[..read]).map_err(unwritable)?;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(unreadable(e)),
        }
    }
    let digest = hasher.finish();
    for proof in &header.proofs {
        // A key that is not of its proof's kind verifies nothing.
        if !verify_digest(proof.kind, proof.key, &digest, proof.signature) {
            return Err("a proof's signature does not verify".to_owned());
        }
    }
    Ok(Verified {
        developer_key: developer.key.to_vec(),
        sha256: whole.finish(),
        archive: 12 + u64::from(size),
    })
}

/// The proof by the developer key of the package whose `header` this is, which must declare
/// `id`, and, if `publishers` asks for one, a proof by one of them too.
///
/// # Errors
///
/// Why it is refused, in words for the person.
fn developer_proof<'h>(
    header: &'h Header<'h>,
    id: &str,
    publishers: Publishers<'_>,
) -> Result<&'h Proof<'h>, String> {
    let declared = id_of(header.crx_id);
    let developer = header
        .proofs
        .iter()
        .find(|proof| id_of(&sha256(proof.key)[..16]) == declared);
    if declared != id {
        return Err(match (publishers, developer) {
            (Publishers::Own, Some(_)) => format!(
                "the package is signed by the key of ID {declared}, not {id} as config.toml says"
            ),
            _ => format!("it is another extension's package ({declared})"),
        });
    }
    let developer = developer.ok_or("it has no proof by its developer's key")?;
    if let Publishers::OneOf(publishers) = publishers
        && !header
            .proofs
            .iter()
            .any(|proof| publishers.contains(&sha256(proof.key)))
    {
        return Err("it has no proof by the Chrome Web Store".to_owned());
    }
    Ok(developer)
}

/// Reads a header's protocol buffer: its proofs and its signed header, which must name a
/// 16-byte ID. Fields oso does not read are skipped, as protocol buffers allow; a field read
/// twice, a group, or a field cut short refuses it.
///
/// # Errors
///
/// Why it is refused, in words for the person.
pub(super) fn parse(bytes: &[u8]) -> Result<Header<'_>, String> {
    let broken = || "its header is broken".to_owned();
    if ZIP_TOKENS
        .iter()
        .any(|token| bytes.windows(4).any(|window| window == token))
    {
        return Err("its header holds a ZIP token".to_owned());
    }
    let mut proofs = Vec::new();
    let mut signed = None;
    for field in Fields(bytes) {
        let (number, value) = field.ok_or_else(broken)?;
        let Some(value) = value else {
            continue;
        };
        let kind = match number {
            RSA_PROOF => KeyKind::Rsa,
            ECDSA_PROOF => KeyKind::EcP256,
            SIGNED_HEADER if signed.is_none() => {
                signed = Some(value);
                continue;
            }
            SIGNED_HEADER => return Err(broken()),
            _ => continue,
        };
        if proofs.len() == MOST_PROOFS {
            return Err("it has too many proofs".to_owned());
        }
        let (mut key, mut signature) = (None, None);
        for field in Fields(value) {
            match field.ok_or_else(broken)? {
                (PROOF_KEY, Some(value)) if key.is_none() => key = Some(value),
                (PROOF_SIGNATURE, Some(value)) if signature.is_none() => signature = Some(value),
                (PROOF_KEY | PROOF_SIGNATURE, _) => return Err(broken()),
                _ => {}
            }
        }
        proofs.push(Proof {
            kind,
            key: key.ok_or_else(broken)?,
            signature: signature.ok_or_else(broken)?,
        });
    }
    let signed = signed.ok_or_else(broken)?;
    let mut crx_id = None;
    for field in Fields(signed) {
        match field.ok_or_else(broken)? {
            (CRX_ID, Some(value)) if crx_id.is_none() => crx_id = Some(value),
            (CRX_ID, _) => return Err(broken()),
            _ => {}
        }
    }
    let crx_id = crx_id.filter(|id| id.len() == 16).ok_or_else(broken)?;
    Ok(Header {
        proofs,
        signed,
        crx_id,
    })
}

/// An extension's ID made of 16 bytes: each half byte a letter, `a` for 0 to `p` for 15.
pub(super) fn id_of(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0xf])
        .map(|nibble| char::from(b'a' + nibble))
        .collect()
}

/// The SHA-256 of `bytes`.
pub(super) fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finish()
}

/// A protocol buffer's fields, each its number and, for a field with a length, its bytes
/// (`None` for a number or a fixed-width value, which oso skips). `None` for a broken one, after
/// which it ends.
struct Fields<'a>(&'a [u8]);

impl<'a> Iterator for Fields<'a> {
    type Item = Option<(u64, Option<&'a [u8]>)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let field = self.field();
        if field.is_none() {
            self.0 = &[];
        }
        Some(field)
    }
}

impl<'a> Fields<'a> {
    fn field(&mut self) -> Option<(u64, Option<&'a [u8]>)> {
        let tag = self.varint()?;
        let number = tag >> 3;
        if number == 0 {
            return None;
        }
        let value = match tag & 7 {
            0 => {
                self.varint()?;
                None
            }
            1 => {
                self.take(8)?;
                None
            }
            2 => {
                let length = usize::try_from(self.varint()?).ok()?;
                Some(self.take(length)?)
            }
            5 => {
                self.take(4)?;
                None
            }
            // Groups, long deprecated, and wire types that do not exist.
            _ => return None,
        };
        Some((number, value))
    }

    fn varint(&mut self) -> Option<u64> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        if self.0.len() < length {
            return None;
        }
        let (taken, rest) = self.0.split_at(length);
        self.0 = rest;
        Some(taken)
    }
}

#[cfg(test)]
#[path = "crx_tests.rs"]
mod tests;
