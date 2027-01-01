//! Striped Blowfish-CBC decryption and key derivation for Deezer streams.
//!
//! The verified layout uses 2 KiB blocks; every third block (index 0, 3, 6,
//! ...) is encrypted with Blowfish-CBC, a fixed IV, no padding, and a cipher
//! reset per block. A trailing partial block is emitted as-is. Keys live in
//! `SecretBytes` and plaintext is kept in memory only.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal crypto helpers in a private module; pub would trip unreachable_pub"
)]

use std::fmt::Write as _;

use blowfish::Blowfish;
use cbc::Decryptor;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use deezly_domain::credential::SecretBytes;
use deezly_domain::error::ProviderError;
use md5::{Digest, Md5};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::error::DeezerError;

/// Size of one stripe block in bytes.
pub(crate) const BLOCK_SIZE: usize = 2048;
/// One encrypted block every `STRIPE_COUNT` blocks (0, 3, 6, ...).
pub(crate) const STRIPE_COUNT: u64 = 3;
/// Fixed IV of the prior-art scheme.
const IV: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
/// Maximum CDN plaintext/ciphertext span read per request.
pub(crate) const MAX_CHUNK_BYTES: usize = 64 * 1024;

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Lower-case hexadecimal SHA-256 digest.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// MD5-hex track-id key folded with the 16-byte master key.
pub(crate) fn derive_track_key(
    track_id: &str,
    master_key: &SecretBytes,
) -> Result<SecretBytes, ProviderError> {
    if master_key.expose().len() != 16 {
        return Err(DeezerError::ResponseMismatch {
            detail: "invalid master key length",
        }
        .into_invalid());
    }
    let track_hash = hex(&Md5::digest(track_id.as_bytes()));
    let hash_bytes = track_hash.as_bytes();
    let master_bytes = master_key.expose();
    let mut key = Zeroizing::new([0u8; 16]);
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = hash_bytes[index] ^ hash_bytes[index + 16] ^ master_bytes[index];
    }
    Ok(SecretBytes::new(key.to_vec()))
}

/// Rounds an offset down to a decryption block boundary.
pub(crate) fn block_align(start: u64) -> (u64, u64, usize) {
    let aligned = start - start % BLOCK_SIZE as u64;
    (
        aligned,
        aligned / BLOCK_SIZE as u64,
        usize::try_from(start % BLOCK_SIZE as u64).unwrap_or(0),
    )
}

fn decrypt_block(block: &mut [u8], track_key: &[u8]) -> Result<(), ProviderError> {
    if block.len() != BLOCK_SIZE || track_key.len() != 16 {
        return Err(DeezerError::ResponseMismatch {
            detail: "encrypted block shape is invalid",
        }
        .into_invalid());
    }
    let decryptor = Decryptor::<Blowfish>::new_from_slices(track_key, &IV).map_err(|_| {
        DeezerError::ResponseMismatch {
            detail: "decryption key shape is invalid",
        }
        .into_invalid()
    })?;
    decryptor.decrypt_padded::<NoPadding>(block).map_err(|_| {
        DeezerError::ResponseMismatch {
            detail: "audio block decryption failed",
        }
        .into_invalid()
    })?;
    Ok(())
}

/// Decrypts a CDN byte range starting at `first_block`; a trailing partial
/// block is emitted as-is. Byte ranges must start on a 2 KiB block boundary.
pub(crate) fn decrypt_striped(
    stored: &[u8],
    first_block: u64,
    drop_prefix: usize,
    track_key: &SecretBytes,
) -> Result<Vec<u8>, ProviderError> {
    let mut plain = Vec::with_capacity(stored.len().saturating_sub(drop_prefix));
    let mut offset = 0usize;
    let mut block_index = first_block;
    while offset + BLOCK_SIZE <= stored.len() {
        let mut block = Zeroizing::new(stored[offset..offset + BLOCK_SIZE].to_vec());
        if block_index.is_multiple_of(STRIPE_COUNT)
            && let Err(error) = decrypt_block(block.as_mut_slice(), track_key.expose())
        {
            plain.zeroize();
            return Err(error);
        }
        plain.extend_from_slice(block.as_slice());
        offset += BLOCK_SIZE;
        block_index += 1;
    }
    plain.extend_from_slice(&stored[offset..]);
    if drop_prefix > plain.len() {
        plain.zeroize();
        return Err(DeezerError::ResponseMismatch {
            detail: "audio range prefix exceeds decrypted block",
        }
        .into_invalid());
    }
    let result = plain[drop_prefix..].to_vec();
    plain.zeroize();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cbc::Encryptor;
    use cbc::cipher::{BlockModeEncrypt, KeyIvInit};

    // Synthetic test material is derived at runtime; no key-like constant is stored.
    fn synthetic_master() -> SecretBytes {
        let digest = Sha256::digest(b"deezly synthetic crypto test seed");
        SecretBytes::new(digest[..16].to_vec())
    }

    fn synthetic_plain(len: usize) -> Vec<u8> {
        (0..len)
            .map(|index| u8::try_from((index * 37 + 11) % 251).expect("mod 251 fits u8"))
            .collect()
    }

    fn encrypt_block_in_place(block: &mut [u8], track_key: &SecretBytes) {
        let encryptor = Encryptor::<Blowfish>::new_from_slices(track_key.expose(), &IV)
            .expect("cipher parameters");
        encryptor
            .encrypt_padded::<NoPadding>(block, BLOCK_SIZE)
            .expect("block encryption");
    }

    fn striped_fixture(plain: &[u8], track_key: &SecretBytes) -> Vec<u8> {
        let mut stored = plain.to_vec();
        let mut block_index = 0u64;
        while (usize::try_from(block_index).expect("block index") + 1) * BLOCK_SIZE <= stored.len()
        {
            if block_index.is_multiple_of(STRIPE_COUNT) {
                let start = usize::try_from(block_index).expect("block index") * BLOCK_SIZE;
                encrypt_block_in_place(&mut stored[start..start + BLOCK_SIZE], track_key);
            }
            block_index += 1;
        }
        stored
    }

    #[test]
    fn key_derivation_is_deterministic_and_distinct_per_track() {
        let master = synthetic_master();
        let first = derive_track_key("12345", &master).expect("derive");
        let again = derive_track_key("12345", &master).expect("derive");
        let second = derive_track_key("67890", &master).expect("derive");
        assert_eq!(first.expose(), again.expose());
        assert_ne!(first.expose(), second.expose());
        assert_eq!(format!("{master:?}"), "[REDACTED]");
        assert_eq!(format!("{first:?}"), "[REDACTED]");
        let short = SecretBytes::new(vec![1, 2, 3]);
        assert_eq!(
            derive_track_key("12345", &short)
                .expect_err("short key")
                .kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }

    #[test]
    fn striped_decryption_round_trips_encrypted_and_plain_blocks() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master).expect("derive");
        let plain = synthetic_plain(6 * BLOCK_SIZE);
        let stored = striped_fixture(&plain, &key);
        assert_ne!(stored, plain);
        let decrypted = decrypt_striped(&stored, 0, 0, &key).expect("decrypt");
        assert_eq!(decrypted, plain);
    }

    #[test]
    fn partial_final_block_is_left_as_is() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master).expect("derive");
        let plain = synthetic_plain(BLOCK_SIZE + 300);
        let stored = striped_fixture(&plain, &key);
        let decrypted = decrypt_striped(&stored, 0, 0, &key).expect("decrypt");
        assert_eq!(decrypted, plain);
    }

    #[test]
    fn seek_alignment_and_partial_prefix_drop_match_full_decryption() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master).expect("derive");
        let plain = synthetic_plain(7 * BLOCK_SIZE);
        let stored = striped_fixture(&plain, &key);
        let full = decrypt_striped(&stored, 0, 0, &key).expect("full decrypt");
        assert_eq!(full, plain);
        let (aligned, block, dropped) = block_align(3 * BLOCK_SIZE as u64 + 135);
        assert_eq!((aligned, block, dropped), (3 * BLOCK_SIZE as u64, 3, 135));
        let aligned = usize::try_from(aligned).expect("aligned offset");
        let seek_cipher = &stored[aligned..aligned + BLOCK_SIZE];
        let seek_plain = decrypt_striped(seek_cipher, block, dropped, &key).expect("seek decrypt");
        let expected = &plain[aligned + dropped..aligned + BLOCK_SIZE];
        assert_eq!(seek_plain, expected);
    }

    #[test]
    fn malformed_or_short_encrypted_blocks_are_invalid_content() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master).expect("derive");
        let short = decrypt_striped(&[0u8; 128], 0, 0, &key).expect("partial tail only");
        assert_eq!(short.len(), 128);
        let mut block = vec![0u8; BLOCK_SIZE];
        let error = decrypt_block(&mut block[..BLOCK_SIZE - 1], key.expose())
            .expect_err("short encrypted block");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::InvalidContent
        );
    }
}
