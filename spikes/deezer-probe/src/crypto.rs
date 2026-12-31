//! Striped Blowfish-CBC decryption primitives for the isolated probe.
//! Layout to verify at M3 per ADR 0015: 2 KiB blocks, every third block
//! encrypted, fixed IV, cipher reset per block, MD5-hex track-id key
//! folding. No key value or key-like test constant lives here.

use std::fmt;

use blowfish::Blowfish;
use cbc::Decryptor;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use md5::{Digest, Md5};
use sha2::Sha256;
use zeroize::Zeroize;

/// Size of one stripe block in bytes.
pub const BLOCK_SIZE: usize = 2048;
/// One encrypted block every `STRIPE_COUNT` blocks (0, 3, 6, ...).
pub const STRIPE_COUNT: u64 = 3;
/// Fixed IV of the prior-art scheme.
pub const IV: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
/// Byte span of one full stripe (3 x 2 KiB = 6 KiB).
pub const STRIPE_SPAN: u64 = (BLOCK_SIZE as u64) * STRIPE_COUNT;

/// Runtime master key, zeroized on drop and never printed.
pub struct MasterKey([u8; 16]);

impl MasterKey {
    /// Wraps a runtime master key.
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// Borrows the key bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// SHA-256 fingerprint of the key.
    pub fn fingerprint_sha256(&self) -> String {
        sha256_hex(&self.0)
    }
}

impl Drop for MasterKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

/// Per-track key, zeroized on drop and never printed.
pub struct TrackKey([u8; 16]);

impl TrackKey {
    /// Borrows the key bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl Drop for TrackKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for TrackKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Lower-case hexadecimal SHA-256 digest.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// MD5-hex track-id key folded with the master key.
pub fn derive_track_key(track_id: &str, master: &MasterKey) -> TrackKey {
    let track_hash = hex(&Md5::digest(track_id.as_bytes()));
    let hash_bytes = track_hash.as_bytes();
    let master_bytes = master.as_bytes();
    let mut key = [0u8; 16];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = hash_bytes[index] ^ hash_bytes[index + 16] ^ master_bytes[index];
    }
    TrackKey(key)
}

/// Rounds an offset down to a stripe boundary: (aligned, block, dropped).
pub const fn stripe_align(start: u64) -> (u64, u64, usize) {
    let aligned = start - start % BLOCK_SIZE as u64;
    (
        aligned,
        aligned / BLOCK_SIZE as u64,
        (start % BLOCK_SIZE as u64) as usize,
    )
}

/// Decrypts one full 2 KiB block in place.
fn decrypt_block(block: &mut [u8], key: &TrackKey) -> Result<(), String> {
    if block.len() != BLOCK_SIZE {
        return Err("encrypted block is not 2048 bytes".to_string());
    }
    let decryptor = Decryptor::<Blowfish>::new_from_slices(key.as_bytes(), &IV)
        .map_err(|_| "invalid key or IV length".to_string())?;
    decryptor
        .decrypt_padded::<NoPadding>(block)
        .map_err(|_| "block decryption failed".to_string())?;
    Ok(())
}

/// Decrypts a CDN byte range; trailing partial block is emitted as-is.
pub fn decrypt_striped(
    stored: &[u8],
    first_block: u64,
    drop_prefix: usize,
    key: &TrackKey,
) -> Result<Vec<u8>, String> {
    let mut plain = Vec::with_capacity(stored.len().saturating_sub(drop_prefix));
    let mut offset = 0usize;
    let mut block_index = first_block;
    while offset + BLOCK_SIZE <= stored.len() {
        let mut block = stored[offset..offset + BLOCK_SIZE].to_vec();
        if block_index.is_multiple_of(STRIPE_COUNT) {
            decrypt_block(&mut block, key)?;
        }
        plain.extend_from_slice(&block);
        block.zeroize();
        offset += BLOCK_SIZE;
        block_index += 1;
    }
    plain.extend_from_slice(&stored[offset..]);
    if drop_prefix > plain.len() {
        plain.zeroize();
        return Err("drop prefix exceeds decrypted range".to_string());
    }
    Ok(plain.split_off(drop_prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cbc::Encryptor;
    use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
    use sha2::{Digest, Sha256};

    // Synthetic test material is derived at runtime; no key-like constant is stored.
    fn synthetic_master() -> MasterKey {
        let digest = Sha256::digest(b"deezer-probe synthetic crypto test seed");
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&digest[..16]);
        MasterKey::new(bytes)
    }

    fn synthetic_plain(len: usize) -> Vec<u8> {
        (0..len)
            .map(|index| ((index * 37 + 11) % 251) as u8)
            .collect()
    }

    fn encrypt_block_in_place(block: &mut [u8], key: &TrackKey) {
        let encryptor =
            Encryptor::<Blowfish>::new_from_slices(key.as_bytes(), &IV).expect("cipher parameters");
        encryptor
            .encrypt_padded::<NoPadding>(block, BLOCK_SIZE)
            .expect("block encryption");
    }

    fn striped_fixture(plain: &[u8], key: &TrackKey) -> Vec<u8> {
        let mut stored = plain.to_vec();
        let mut block_index = 0u64;
        while (block_index as usize + 1) * BLOCK_SIZE <= stored.len() {
            if block_index.is_multiple_of(STRIPE_COUNT) {
                let start = block_index as usize * BLOCK_SIZE;
                encrypt_block_in_place(&mut stored[start..start + BLOCK_SIZE], key);
            }
            block_index += 1;
        }
        stored
    }

    #[test]
    fn runtime_key_derivation_and_redaction_are_stable() {
        let master = synthetic_master();
        assert_ne!(master.as_bytes(), &[0u8; 16]);
        assert_eq!(master.fingerprint_sha256().len(), 64);
        assert!(
            master
                .fingerprint_sha256()
                .chars()
                .all(|c| c.is_ascii_hexdigit())
        );
        assert_eq!(format!("{master:?}"), "[REDACTED]");
        let first = derive_track_key("12345", &master);
        let second = derive_track_key("67890", &master);
        assert_ne!(first.as_bytes(), second.as_bytes());
        assert_eq!(format!("{first:?}"), "[REDACTED]");
        assert_eq!(IV, [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn striped_decryption_round_trips_encrypted_and_plain_blocks() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master);
        let plain = synthetic_plain(3 * BLOCK_SIZE);
        let stored = striped_fixture(&plain, &key);
        assert_ne!(stored, plain);
        let decrypted = decrypt_striped(&stored, 0, 0, &key).expect("decrypt");
        assert_eq!(decrypted, plain);
    }

    #[test]
    fn partial_final_block_is_left_as_is() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master);
        let plain = synthetic_plain(BLOCK_SIZE + 300);
        let stored = striped_fixture(&plain, &key);
        let decrypted = decrypt_striped(&stored, 0, 0, &key).expect("decrypt");
        assert_eq!(decrypted, plain);
    }

    #[test]
    fn seek_alignment_and_partial_prefix_drop_match_full_decryption() {
        let master = synthetic_master();
        let key = derive_track_key("12345", &master);
        let plain = synthetic_plain(4 * BLOCK_SIZE);
        let stored = striped_fixture(&plain, &key);
        let full = decrypt_striped(&stored, 0, 0, &key).expect("full decrypt");
        assert_eq!(full, plain);
        let (aligned, block, dropped) = stripe_align(3 * BLOCK_SIZE as u64 + 135);
        assert_eq!((aligned, block, dropped), (3 * BLOCK_SIZE as u64, 3, 135));
        assert_eq!(STRIPE_SPAN, 6_144);
        let seek_cipher = &stored[aligned as usize..aligned as usize + BLOCK_SIZE];
        let seek_plain = decrypt_striped(seek_cipher, block, dropped, &key).expect("seek decrypt");
        let expected = &plain[aligned as usize + dropped..aligned as usize + BLOCK_SIZE];
        assert_eq!(seek_plain, expected);
    }
}
