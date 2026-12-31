//! Runtime key extraction from the public web-player bundle (ADR 0015).
//! Matcher shape from prior art: two URL-encoded hex arrays of 8 bytes,
//! reversed and interleaved into a 16-byte master key. Only the SHA-256
//! fingerprint is printed; key bytes stay zeroized on drop.

use std::collections::BTreeSet;

use crate::crypto::MasterKey;

/// App-web bundle URLs in the web-player HTML (`https://.../app-web*.js`).
pub fn find_app_web_bundle_urls(html: &str) -> Vec<String> {
    let normalized = html.replace("\\/", "/");
    let html = normalized.as_str();
    let mut urls = BTreeSet::new();
    let mut cursor = 0usize;
    while let Some(relative) = html[cursor..].find("https://") {
        let start = cursor + relative;
        let rest = &html[start..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | ')'))
            .unwrap_or(rest.len());
        let candidate = &rest[..end];
        if let Some(app_web) = candidate.find("/app-web")
            && let Some(js_end) = candidate[app_web..].find(".js")
        {
            let bundle = &candidate[..app_web + js_end + 3];
            let host = bundle
                .strip_prefix("https://")
                .and_then(|v| v.split('/').next())
                .unwrap_or_default();
            if !host.is_empty() {
                urls.insert(bundle.to_string());
            }
        }
        cursor = start + 8;
        if cursor >= html.len() {
            break;
        }
    }
    urls.into_iter().collect()
}

/// Finds one key half by its prior-art boundary bytes; counts matches.
fn find_half(bundle: &str, first: u8, last: u8) -> Result<([u8; 8], usize), String> {
    let mut found: Option<[u8; 8]> = None;
    let mut matches = 0usize;
    let bytes = bundle.as_bytes();
    let mut index = 0usize;
    while index + 1 < bytes.len() {
        if bytes[index] == b'0'
            && bytes[index + 1] == b'x'
            && let Some((consumed, values)) = parse_half_at(&bundle[index..])
            && values[0] == first
            && values[7] == last
        {
            matches += 1;
            if found.is_none() {
                let mut reversed = values;
                reversed.reverse();
                found = Some(reversed);
            }
            index += consumed;
            continue;
        }
        index += 1;
    }
    found
        .map(|half| (half, matches))
        .ok_or_else(|| "key half pattern not found in web-player bundle".to_string())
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

/// Result of a successful runtime key extraction.
pub struct Extraction {
    /// Runtime master key, zeroized on drop, never printed.
    pub master: MasterKey,
    /// First-half pattern matches found in the bundle.
    pub first_half_matches: usize,
    /// Second-half pattern matches found in the bundle.
    pub second_half_matches: usize,
}

/// Extracts the master key from the web-player bundle text.
pub fn extract_master_key(bundle: &str) -> Result<Extraction, String> {
    let (first_half, first_half_matches) = find_half(bundle, 0x61, 0x67)?;
    let (second_half, second_half_matches) = find_half(bundle, 0x31, 0x34)?;
    let mut key = [0u8; 16];
    for index in 0..8 {
        key[index * 2] = first_half[index];
        key[index * 2 + 1] = second_half[index];
    }
    Ok(Extraction {
        master: MasterKey::new(key),
        first_half_matches,
        second_half_matches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_url_finder_extracts_https_app_web_urls_only() {
        let html = r#"
            <script src="https://www.deezer.com/build/app-web.1234.js"></script>
            <script src="https://cdns-images.dzcdn.net/assets/app-web.5678.js?v=1"></script>
            <script src="http://insecure.test/app-web.9.js"></script>
            <link href="https://www.deezer.com/app.css">
        "#;
        let urls = find_app_web_bundle_urls(html);
        assert_eq!(urls.len(), 2);
        assert!(
            urls.iter()
                .any(|url| url == "https://www.deezer.com/build/app-web.1234.js")
        );
        assert!(
            urls.iter()
                .any(|url| url == "https://cdns-images.dzcdn.net/assets/app-web.5678.js")
        );
        assert!(urls.iter().all(|url| url.ends_with(".js")));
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
            *byte = 0x20 + index as u8 * 3;
        }
        let mut second = [0u8; 8];
        second[0] = 0x31;
        second[7] = 0x34;
        for (index, byte) in second.iter_mut().enumerate().take(7).skip(1) {
            *byte = 0x40 + index as u8 * 5;
        }
        let mut bundle = String::from("var a=[");
        for (index, byte) in first.iter().enumerate() {
            if index > 0 {
                bundle.push_str("%2C");
            }
            bundle.push_str(&format!("0x{byte:02x}"));
        }
        bundle.push_str("];var b=[");
        for (index, byte) in second.iter().enumerate() {
            if index > 0 {
                bundle.push_str("%2c");
            }
            bundle.push_str(&format!("0x{byte:02x}"));
        }
        bundle.push_str("];");
        let extraction = extract_master_key(&bundle).expect("extract");
        let expected: Vec<u8> = (0..8)
            .flat_map(|index| [first[7 - index], second[7 - index]])
            .collect();
        assert_eq!(extraction.master.as_bytes().as_slice(), expected.as_slice());
        assert_eq!(extraction.first_half_matches, 1);
        assert_eq!(extraction.second_half_matches, 1);
        assert_eq!(format!("{:?}", extraction.master), "[REDACTED]");
        assert_eq!(extraction.master.fingerprint_sha256().len(), 64);
    }

    #[test]
    fn key_extraction_rejects_a_bundle_without_both_patterns() {
        assert!(extract_master_key("const unrelated = 1;").is_err());
    }
}
