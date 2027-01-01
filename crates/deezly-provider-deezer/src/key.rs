//! Runtime key extraction from the public web-player bundle (ADR 0015).
//!
//! The matcher looks for two URL-encoded hex arrays of 8 bytes, reverses and
//! interleaves them into a 16-byte master key, then the caller verifies the
//! pinned SHA-256 fingerprint. Key bytes stay zeroized on drop.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal key helpers in a private module; pub would trip unreachable_pub"
)]

use std::collections::BTreeSet;

use deezly_domain::credential::SecretBytes;
use deezly_domain::error::ProviderError;
use reqwest::Method;
use reqwest::header::HeaderValue;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::config::DeezerConfig;
use crate::crypto::sha256_hex;
use crate::error::DeezerError;
use crate::http::{HttpRequestTemplate, Transport, read_bytes_bounded};

const MAX_EXPLORE_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
const MAX_BUNDLE_CANDIDATES: usize = 8;
const MAX_HALF_CANDIDATES: usize = 8;

/// App-web bundle URLs in the web-player HTML (`.../app-web*.js`).
pub(crate) fn find_app_web_bundle_urls(html: &str) -> Vec<String> {
    let normalized = html.replace("\\/", "/");
    let html = normalized.as_str();
    let mut urls = BTreeSet::new();
    for scheme in ["https://", "http://"] {
        let mut cursor = 0usize;
        while let Some(relative) = html[cursor..].find(scheme) {
            let start = cursor + relative;
            let rest = &html[start..];
            let end = rest
                .find(|character: char| {
                    character.is_whitespace()
                        || matches!(character, '"' | '\'' | '<' | '>' | '\\' | ')')
                })
                .unwrap_or(rest.len());
            let candidate = &rest[..end];
            if let Some(app_web) = candidate.find("/app-web")
                && let Some(js_end) = candidate[app_web..].find(".js")
            {
                let bundle = &candidate[..app_web + js_end + 3];
                let host = bundle
                    .strip_prefix(scheme)
                    .and_then(|value| value.split('/').next())
                    .unwrap_or_default();
                if !host.is_empty() {
                    urls.insert(bundle.to_owned());
                }
            }
            cursor = start + scheme.len();
            if cursor >= html.len() {
                break;
            }
        }
    }
    urls.into_iter().collect()
}

/// Finds bounded key-half candidates by their prior-art boundary bytes.
/// Bounded so a bundle with many decoys cannot cause unbounded work.
fn find_halves(bundle: &str, first: u8, last: u8) -> Vec<[u8; 8]> {
    let bytes = bundle.as_bytes();
    let mut halves = Vec::new();
    let mut index = 0usize;
    while index + 1 < bytes.len() && halves.len() < MAX_HALF_CANDIDATES {
        if bytes[index] == b'0'
            && bytes[index + 1] == b'x'
            && let Some((consumed, values)) = parse_half_at(&bundle[index..])
        {
            if values[0] == first && values[7] == last {
                let mut reversed = values;
                reversed.reverse();
                halves.push(reversed);
            }
            index += consumed;
            continue;
        }
        index += 1;
    }
    halves
}

/// Parses `0xNN%2C` x 7 then `0xNN`; returns bytes in source order.
fn parse_half_at(source: &str) -> Option<(usize, [u8; 8])> {
    let mut values = [0u8; 8];
    let mut cursor = 0usize;
    for (position, slot) in values.iter_mut().enumerate() {
        let rest = source.get(cursor..)?.strip_prefix("0x")?;
        let hex = rest.get(..2)?;
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        *slot = u8::from_str_radix(hex, 16).ok()?;
        cursor += 4;
        if position < 7 {
            let rest = source.get(cursor..)?;
            if !(rest.starts_with("%2C") || rest.starts_with("%2c")) {
                return None;
            }
            cursor += 3;
        }
    }
    Some((cursor, values))
}

/// Fetches and extracts the runtime master key from Deezer's public web
/// player assets (data only, never executed).
pub(crate) struct RuntimeKeyClient<'a> {
    config: &'a DeezerConfig,
    transport: &'a Transport,
}

impl<'a> RuntimeKeyClient<'a> {
    pub(crate) const fn new(config: &'a DeezerConfig, transport: &'a Transport) -> Self {
        Self { config, transport }
    }

    /// Returns the extracted master key after fingerprint verification; every
    /// non-cancellation failure maps to `Unavailable` (`KeyUnavailable`).
    pub(crate) async fn fetch(
        &self,
        cancel: &CancellationToken,
    ) -> Result<SecretBytes, ProviderError> {
        match self.fetch_inner(cancel).await {
            Ok(key) => Ok(key),
            Err(()) => {
                if cancel.is_cancelled() {
                    Err(ProviderError::cancelled())
                } else {
                    tracing::warn!("deezer runtime key unavailable");
                    Err(DeezerError::KeyUnavailable.into_unavailable())
                }
            }
        }
    }

    async fn fetch_inner(&self, cancel: &CancellationToken) -> Result<SecretBytes, ()> {
        let explore = self.config.web_player_url().map_err(|_| ())?;
        if !self.config.asset_url_allowed(&explore) {
            return Err(());
        }
        let html = self
            .fetch_asset_text(&explore, MAX_EXPLORE_HTML_BYTES, "/explore/", cancel)
            .await?;
        let mut candidates = Vec::new();
        for candidate in find_app_web_bundle_urls(&html) {
            let Ok(url) = reqwest::Url::parse(&candidate) else {
                continue;
            };
            if self.config.asset_url_allowed(&url) {
                candidates.push(url);
                if candidates.len() >= MAX_BUNDLE_CANDIDATES {
                    break;
                }
            }
        }
        if candidates.is_empty() {
            return Err(());
        }
        for candidate in candidates {
            if cancel.is_cancelled() {
                return Err(());
            }
            let Ok(bundle) = self
                .fetch_asset_text(&candidate, MAX_BUNDLE_BYTES, "/app-web.js", cancel)
                .await
            else {
                continue;
            };
            let expected = self.config.expected_key_fingerprint();
            for key in extract_master_key_candidates(&bundle) {
                if sha256_hex(key.expose()) == expected {
                    return Ok(key);
                }
            }
        }
        Err(())
    }

    async fn fetch_asset_text(
        &self,
        url: &reqwest::Url,
        max_bytes: usize,
        log_path: &'static str,
        cancel: &CancellationToken,
    ) -> Result<Zeroizing<String>, ()> {
        let template = HttpRequestTemplate {
            method: Method::GET,
            url: url.clone(),
            headers: vec![(
                reqwest::header::ACCEPT_LANGUAGE,
                HeaderValue::from_static("en"),
            )],
            body: None,
            log_path,
            idempotent: true,
        };
        let response = self
            .transport
            .send_asset(&template, cancel)
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() {
            return Err(());
        }
        if response
            .content_length()
            .is_some_and(|length| length > max_bytes as u64)
        {
            return Err(());
        }
        let bytes = Zeroizing::new(
            read_bytes_bounded(response, max_bytes, cancel)
                .await
                .map_err(|_| ())?,
        );
        let text = std::str::from_utf8(&bytes).map_err(|_| ())?;
        Ok(Zeroizing::new(text.to_owned()))
    }
}

/// Extracts candidate 16-byte master keys from the web-player bundle text.
/// The caller must accept one only after matching the pinned fingerprint.
pub(crate) fn extract_master_key_candidates(bundle: &str) -> Vec<SecretBytes> {
    let first_halves = find_halves(bundle, 0x61, 0x67);
    let second_halves = find_halves(bundle, 0x31, 0x34);
    let mut keys = Vec::with_capacity(first_halves.len().saturating_mul(second_halves.len()));
    for first_half in &first_halves {
        for second_half in &second_halves {
            let mut key = Zeroizing::new([0u8; 16]);
            for index in 0..8 {
                key[index * 2] = first_half[index];
                key[index * 2 + 1] = second_half[index];
            }
            keys.push(SecretBytes::new(key.to_vec()));
        }
    }
    keys
}

/// Extracts the first candidate key; used by matcher unit tests.
#[cfg(test)]
pub(crate) fn extract_master_key(bundle: &str) -> Option<SecretBytes> {
    extract_master_key_candidates(bundle).into_iter().next()
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::path::Path;

    use super::*;

    fn encode_half(prefix: &str, values: [u8; 8]) -> String {
        let mut out = String::from(prefix);
        for (index, byte) in values.iter().enumerate() {
            if index > 0 {
                out.push_str("%2C");
            }
            let _ = write!(out, "0x{byte:02x}");
        }
        out.push_str("];");
        out
    }

    #[test]
    fn bundle_url_finder_extracts_app_web_urls_for_both_schemes() {
        let html = r#"
            <script src="https://www.deezer.com/build/app-web.1234.js"></script>
            <script src="https://cdns-images.dzcdn.net/assets/app-web.5678.js?v=1"></script>
            <script src="http://127.0.0.1:8080/app-web.9.js"></script>
            <link href="https://www.deezer.com/app.css">
        "#;
        let urls = find_app_web_bundle_urls(html);
        assert_eq!(urls.len(), 3);
        assert!(
            urls.iter()
                .any(|url| url == "https://www.deezer.com/build/app-web.1234.js")
        );
        assert!(
            urls.iter()
                .any(|url| url == "https://cdns-images.dzcdn.net/assets/app-web.5678.js")
        );
        assert!(
            urls.iter()
                .any(|url| url == "http://127.0.0.1:8080/app-web.9.js")
        );
        assert!(urls.iter().all(|url| {
            Path::new(url)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("js"))
        }));
    }

    #[test]
    fn bundle_url_finder_handles_escaped_slashes() {
        let html = r#"{"src":"https:\/\/www.deezer.com\/build\/app-web.99.js"}"#;
        let urls = find_app_web_bundle_urls(html);
        assert_eq!(
            urls,
            vec!["https://www.deezer.com/build/app-web.99.js".to_string()]
        );
    }

    #[test]
    fn matcher_interleaves_reversed_halves_from_runtime_synthetic_arrays() {
        let mut first = [0u8; 8];
        first[0] = 0x61;
        first[7] = 0x67;
        for (index, byte) in first.iter_mut().enumerate().take(7).skip(1) {
            *byte = 0x20 + u8::try_from(index).expect("index fits u8") * 3;
        }
        let mut second = [0u8; 8];
        second[0] = 0x31;
        second[7] = 0x34;
        for (index, byte) in second.iter_mut().enumerate().take(7).skip(1) {
            *byte = 0x40 + u8::try_from(index).expect("index fits u8") * 5;
        }
        let bundle = format!(
            "var unrelated=0x1234%2C;var a=[{}var b=[{}",
            encode_half("", first),
            encode_half("", second)
        );
        let master = extract_master_key(&bundle).expect("extract");
        let expected: Vec<u8> = (0..8)
            .flat_map(|index| [first[7 - index], second[7 - index]])
            .collect();
        assert_eq!(master.expose(), expected.as_slice());
        assert_eq!(format!("{master:?}"), "[REDACTED]");
    }

    #[test]
    fn candidates_keep_the_fingerprint_match_when_decoys_precede_the_key() {
        let half = |first: u8, last: u8, salt: u8| {
            let mut values = [0u8; 8];
            values[0] = first;
            values[7] = last;
            for (index, value) in values.iter_mut().enumerate().take(7).skip(1) {
                *value = salt.wrapping_add(u8::try_from(index).expect("index fits u8") * 11);
            }
            values
        };
        let decoy_first = half(0x61, 0x67, 0x10);
        let decoy_second = half(0x31, 0x34, 0x30);
        let real_first = half(0x61, 0x67, 0x50);
        let real_second = half(0x31, 0x34, 0x70);
        let bundle = format!(
            "var a={}var b={}var c={}var d={}",
            encode_half("", decoy_first),
            encode_half("", decoy_second),
            encode_half("", real_first),
            encode_half("", real_second)
        );
        let expected: Vec<u8> = (0..8)
            .flat_map(|index| [real_first[7 - index], real_second[7 - index]])
            .collect();
        let fingerprint = crate::crypto::sha256_hex(&expected);
        let candidates = extract_master_key_candidates(&bundle);
        assert_eq!(candidates.len(), 4);
        assert_ne!(candidates[0].expose(), expected.as_slice());
        let matched: Vec<_> = candidates
            .iter()
            .filter(|key| crate::crypto::sha256_hex(key.expose()) == fingerprint)
            .collect();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].expose(), expected.as_slice());
    }

    #[test]
    fn key_extraction_rejects_a_bundle_without_both_patterns() {
        assert!(extract_master_key("const unrelated = 1;").is_none());
        let mut first = [0u8; 8];
        first[0] = 0x61;
        first[7] = 0x67;
        let partial = encode_half("var a=[", first);
        assert!(extract_master_key(&partial).is_none());
    }
}
