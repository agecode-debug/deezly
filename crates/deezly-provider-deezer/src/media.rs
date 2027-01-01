//! Media licence resolution, CDN range reads and listen-report delivery.
//!
//! The media endpoint is rate-limited with the shared API bucket; CDN byte
//! range requests stay outside the bucket with at most two in flight. Signed
//! URLs stay in `Zeroizing<String>` and are never logged or copied into
//! errors. Audio bytes and plaintext remain in memory only.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal media types in a private module; pub would trip unreachable_pub"
)]

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use deezly_domain::credential::SecretBytes;
use deezly_domain::error::ProviderError;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_TYPE, HeaderValue, RANGE};
use reqwest::{Method, StatusCode, Url};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use zeroize::{Zeroize, Zeroizing};

use crate::config::DeezerConfig;
use crate::error::DeezerError;
use crate::gateway::GatewayClient;
use crate::http::{
    ErrorDomain, HttpRequestTemplate, Transport, config_error, read_bytes_bounded,
    read_json_bounded, status_error,
};
use crate::session::{SessionState, message_kind, short_code};

/// Maximum media licence response size (2 MiB, as in the live probe).
const MAX_MEDIA_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum in-flight CDN byte-range requests per provider instance.
pub(crate) const MAX_CDN_REQUESTS_IN_FLIGHT: usize = 2;
/// Provisional consumed-plaintext threshold for one listen report per play.
///
/// The server-side qualification rule is not live-verified (gap
/// `listen.threshold`); this local threshold is provisional and re-verified
/// at M4 with the audio buffers.
pub(crate) const LISTEN_REPORT_THRESHOLD_BYTES: u64 = 64 * 1024;
/// Upper bound for the detached listen-report call so no task lingers.
const LISTEN_REPORT_TIMEOUT: Duration = Duration::from_secs(5);
const CDN_LOG_PATH: &str = "/media";

/// Per-playback licence tokens and requested format.
pub(crate) struct MediaTokens {
    pub(crate) license_token: SecretBytes,
    pub(crate) track_token: SecretBytes,
    pub(crate) format: String,
}

/// Per-playback media state shared by the audio reader and listen reporter.
pub(crate) struct MediaPlayback {
    config: DeezerConfig,
    transport: Arc<Transport>,
    session_state: Arc<SessionState>,
    cdn_permits: Arc<Semaphore>,
    tokens: MediaTokens,
    track_id: i64,
}

impl MediaPlayback {
    pub(crate) const fn new(
        config: DeezerConfig,
        transport: Arc<Transport>,
        session_state: Arc<SessionState>,
        cdn_permits: Arc<Semaphore>,
        track_id: i64,
        tokens: MediaTokens,
    ) -> Self {
        Self {
            config,
            transport,
            session_state,
            cdn_permits,
            tokens,
            track_id,
        }
    }

    /// Resolves one signed CDN source through the media licence endpoint.
    pub(crate) async fn resolve_grant(
        &self,
        cancel: &CancellationToken,
    ) -> Result<Zeroizing<String>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        let url = self.config.media_url().map_err(config_error)?;
        let license = std::str::from_utf8(self.tokens.license_token.expose()).map_err(|_| {
            DeezerError::ResponseMismatch {
                detail: "licence token encoding",
            }
            .into_invalid()
        })?;
        let track_token = std::str::from_utf8(self.tokens.track_token.expose()).map_err(|_| {
            DeezerError::ResponseMismatch {
                detail: "track token encoding",
            }
            .into_invalid()
        })?;
        let license_json = Zeroizing::new(serde_json::to_string(license).map_err(|_| {
            DeezerError::ResponseMismatch {
                detail: "licence request encoding",
            }
            .into_invalid()
        })?);
        let format_json =
            Zeroizing::new(serde_json::to_string(&self.tokens.format).map_err(|_| {
                DeezerError::ResponseMismatch {
                    detail: "licence request encoding",
                }
                .into_invalid()
            })?);
        let track_json = Zeroizing::new(serde_json::to_string(track_token).map_err(|_| {
            DeezerError::ResponseMismatch {
                detail: "licence request encoding",
            }
            .into_invalid()
        })?);
        let body = Zeroizing::new(format!(
            "{{\"license_token\":{},\"media\":[{{\"type\":\"FULL\",\"formats\":[{{\"cipher\":\"BF_CBC_STRIPE\",\"format\":{}}}]}}],\"track_tokens\":[{}]}}",
            license_json.as_str(),
            format_json.as_str(),
            track_json.as_str()
        ));
        let headers = vec![
            (CONTENT_TYPE, HeaderValue::from_static("application/json")),
            (
                reqwest::header::HeaderName::from_static("content-language"),
                HeaderValue::from_static("en"),
            ),
            (
                reqwest::header::HeaderName::from_static("accept-language"),
                HeaderValue::from_static("en"),
            ),
        ];
        let template = HttpRequestTemplate {
            method: Method::POST,
            url,
            headers,
            body: Some(body),
            log_path: "/v1/get_url",
            idempotent: true,
        };
        let response = self.transport.send(&template, cancel).await?;
        let status = response.status();
        if !status.is_success() {
            let headers = response.headers().clone();
            return Err(status_error(status, &headers, ErrorDomain::Media));
        }
        let value = read_json_bounded(response, MAX_MEDIA_RESPONSE_BYTES, cancel).await?;
        if let Some(errors) = value.get("errors") {
            if let Some(first) = errors.as_array().and_then(|items| items.first()) {
                return Err(media_refused(first));
            }
            if errors.is_object() && !errors.as_object().is_some_and(serde_json::Map::is_empty) {
                return Err(media_refused(errors));
            }
        }
        parse_media_grant(&value, &self.config, &self.tokens.format)
    }

    /// Probes the total stream length with a one-byte ranged GET.
    pub(crate) async fn probe_length(
        &self,
        source: &mut Zeroizing<String>,
        cancel: &CancellationToken,
    ) -> Result<u64, ProviderError> {
        let fetch = self.fetch_range(source, 0, 0, cancel).await?;
        Ok(fetch.total)
    }

    /// Reads an inclusive CDN byte range; a 403/410 triggers one media
    /// re-resolution before returning `Unavailable`.
    pub(crate) async fn fetch_range(
        &self,
        source: &mut Zeroizing<String>,
        start: u64,
        end: u64,
        cancel: &CancellationToken,
    ) -> Result<CdnFetch, ProviderError> {
        if end < start || end - start + 1 > crate::crypto::MAX_CHUNK_BYTES as u64 {
            return Err(DeezerError::StreamCorrupt {
                detail: "requested range is invalid",
            }
            .into_invalid());
        }
        let expected_len = end - start + 1;
        let mut re_resolved = false;
        loop {
            if cancel.is_cancelled() {
                return Err(ProviderError::cancelled());
            }
            let url = Url::parse(source.as_str()).map_err(|_| {
                DeezerError::ResponseMismatch {
                    detail: "media source URL is invalid",
                }
                .into_invalid()
            })?;
            if !self.config.asset_url_allowed(&url) {
                return Err(DeezerError::ResponseMismatch {
                    detail: "media source URL is outside the allowed hosts",
                }
                .into_invalid());
            }
            match self
                .fetch_attempt(url, start, end, expected_len, cancel)
                .await
            {
                Ok(fetch) => return Ok(fetch),
                Err(CdnAttempt::Expired) => {
                    if re_resolved {
                        return Err(DeezerError::MediaRefused {
                            code: "cdn_expired".to_owned(),
                            kind: "expired",
                        }
                        .into_unavailable());
                    }
                    re_resolved = true;
                    let refreshed = self.resolve_grant(cancel).await?;
                    #[expect(
                        clippy::collection_is_never_read,
                        reason = "old signed URL is zeroized before drop"
                    )]
                    let mut stale = std::mem::take(&mut **source);
                    stale.zeroize();
                    *source = refreshed;
                }
                Err(CdnAttempt::Fail(error)) => return Err(error),
            }
        }
    }

    async fn fetch_attempt(
        &self,
        url: Url,
        start: u64,
        end: u64,
        expected_len: u64,
        cancel: &CancellationToken,
    ) -> Result<CdnFetch, CdnAttempt> {
        let host = url.host_str().unwrap_or("unknown").to_owned();
        let _permit = tokio::select! {
            permit = self.cdn_permits.acquire() => permit.map_err(|_| {
                CdnAttempt::Fail(
                    DeezerError::ResponseMismatch {
                        detail: "cdn coordinator is closed",
                    }
                    .into_unavailable(),
                )
            })?,
            () = cancel.cancelled() => return Err(CdnAttempt::Fail(ProviderError::cancelled())),
        };
        let started = std::time::Instant::now();
        let request = self
            .transport
            .shared_client()
            .get(url)
            .header(RANGE, format!("bytes={start}-{end}"))
            .header(ACCEPT_ENCODING, "identity")
            .build()
            .map_err(|_| {
                CdnAttempt::Fail(
                    DeezerError::ResponseMismatch {
                        detail: "cdn request could not be built",
                    }
                    .into_invalid(),
                )
            })?;
        let response = tokio::select! {
            result = self.transport.shared_client().execute(request) => match result {
                Ok(response) => response,
                Err(error) => {
                    tracing::warn!(
                        host = %host,
                        path = CDN_LOG_PATH,
                        error = DeezerError::transport_kind(&error),
                        "deezer cdn request failed"
                    );
                    return Err(CdnAttempt::Fail(
                        DeezerError::transport(&error).into_network(),
                    ));
                }
            },
            () = cancel.cancelled() => return Err(CdnAttempt::Fail(ProviderError::cancelled())),
        };
        let status = response.status();
        tracing::debug!(
            host = %host,
            path = CDN_LOG_PATH,
            status = status.as_u16(),
            range_bytes = expected_len,
            elapsed_ms = started.elapsed().as_millis(),
            "deezer cdn request completed"
        );
        if matches!(status, StatusCode::FORBIDDEN | StatusCode::GONE) {
            return Err(CdnAttempt::Expired);
        }
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            return Err(CdnAttempt::Fail(
                DeezerError::StreamCorrupt {
                    detail: "cdn range is not satisfiable",
                }
                .into_invalid(),
            ));
        }
        if status != StatusCode::PARTIAL_CONTENT {
            if status.is_success() {
                return Err(CdnAttempt::Fail(
                    DeezerError::StreamCorrupt {
                        detail: "cdn ignored the byte range",
                    }
                    .into_invalid(),
                ));
            }
            let headers = response.headers().clone();
            return Err(CdnAttempt::Fail(status_error(
                status,
                &headers,
                ErrorDomain::Media,
            )));
        }
        parse_cdn_response(response, start, end, expected_len, cancel).await
    }

    /// Spawns the detached, non-blocking listen report task for this play.
    pub(crate) fn spawn_listen_report(self: &Arc<Self>) {
        let playback = Arc::clone(self);
        tokio::spawn(async move {
            playback.send_listen_report().await;
        });
    }

    /// Sends one listen report through the gateway after the reader crosses
    /// the provisional consumed-plaintext threshold. The shared session mutex
    /// is held only to take a credential snapshot, never across the network
    /// call, so a stalled report cannot block sign-out or playback.
    pub(crate) async fn send_listen_report(&self) {
        let Some((mut snapshot, epoch)) = self.session_state.snapshot().await else {
            tracing::warn!("deezer listen report failed");
            return;
        };
        let cancel = CancellationToken::new();
        let stream_id = synthetic_uuid();
        let gateway = GatewayClient::new(&self.config, &self.transport);
        let call = gateway.log_listen(
            &mut snapshot,
            self.track_id,
            &self.tokens.format,
            &stream_id,
            &cancel,
        );
        let Ok(outcome) = tokio::time::timeout(LISTEN_REPORT_TIMEOUT, call).await else {
            tracing::warn!("deezer listen report timed out");
            return;
        };
        match outcome {
            Ok(()) => {}
            Err(ProviderError::AuthExpired(_)) => {
                self.session_state.clear_if_epoch(epoch).await;
                tracing::warn!("deezer listen report rejected");
            }
            Err(_) => tracing::warn!("deezer listen report failed"),
        }
    }
}

enum CdnAttempt {
    Expired,
    Fail(ProviderError),
}

/// Validated CDN response body and total stream length.
pub(crate) struct CdnFetch {
    pub(crate) bytes: Vec<u8>,
    pub(crate) total: u64,
}

async fn parse_cdn_response(
    response: reqwest::Response,
    start: u64,
    end: u64,
    expected_len: u64,
    cancel: &CancellationToken,
) -> Result<CdnFetch, CdnAttempt> {
    let header = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let Some((_, _, total)) = header.as_deref().and_then(parse_content_range).filter(
        |(returned_start, returned_end, total)| {
            *returned_start == start && *returned_end == end && *total > end
        },
    ) else {
        return Err(CdnAttempt::Fail(
            DeezerError::StreamCorrupt {
                detail: "cdn content range is malformed",
            }
            .into_invalid(),
        ));
    };
    if expected_len > crate::crypto::MAX_CHUNK_BYTES as u64 {
        return Err(CdnAttempt::Fail(
            DeezerError::StreamCorrupt {
                detail: "cdn range exceeds the chunk bound",
            }
            .into_invalid(),
        ));
    }
    let expected_len = usize::try_from(expected_len).map_err(|_| {
        CdnAttempt::Fail(
            DeezerError::StreamCorrupt {
                detail: "cdn range is too large",
            }
            .into_invalid(),
        )
    })?;
    let bytes = read_bytes_bounded(response, expected_len, cancel)
        .await
        .map_err(CdnAttempt::Fail)?;
    if bytes.len() != expected_len {
        return Err(CdnAttempt::Fail(
            DeezerError::StreamCorrupt {
                detail: "cdn response length differs from the range",
            }
            .into_invalid(),
        ));
    }
    Ok(CdnFetch { bytes, total })
}

/// Parses `Content-Range: bytes start-end/total`.
pub(crate) fn parse_content_range(header: &str) -> Option<(u64, u64, u64)> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse().ok()?;
    let end = end.trim().parse().ok()?;
    let total = total.trim().parse().ok()?;
    if end < start || total <= end {
        return None;
    }
    Some((start, end, total))
}

fn media_refused(value: &Value) -> ProviderError {
    let code = value
        .get("code")
        .map_or_else(|| "unknown".to_owned(), short_code);
    let kind = value
        .get("message")
        .and_then(Value::as_str)
        .map_or("other", message_kind);
    DeezerError::MediaRefused { code, kind }.into_unavailable()
}

fn parse_media_grant(
    value: &Value,
    config: &DeezerConfig,
    requested_format: &str,
) -> Result<Zeroizing<String>, ProviderError> {
    let shape_error = || {
        DeezerError::ResponseMismatch {
            detail: "media licence response shape",
        }
        .into_invalid()
    };
    let media = value.pointer("/data/0/media/0").ok_or_else(shape_error)?;
    let media_type = media
        .get("media_type")
        .and_then(Value::as_str)
        .or_else(|| media.get("type").and_then(Value::as_str))
        .ok_or_else(shape_error)?;
    if media_type != "FULL" {
        return Err(shape_error());
    }
    let cipher_object = media.get("cipher").ok_or_else(shape_error)?;
    let cipher = cipher_object
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| cipher_object.as_str())
        .ok_or_else(shape_error)?;
    if cipher != "BF_CBC_STRIPE" {
        return Err(shape_error());
    }
    let format = cipher_object
        .get("format")
        .and_then(Value::as_str)
        .or_else(|| media.get("format").and_then(Value::as_str))
        .ok_or_else(shape_error)?;
    if format != requested_format {
        return Err(DeezerError::MediaRefused {
            code: "format_mismatch".to_owned(),
            kind: "format",
        }
        .into_unavailable());
    }
    let sources = media
        .get("sources")
        .and_then(Value::as_array)
        .filter(|sources| !sources.is_empty())
        .ok_or_else(shape_error)?;
    for source in sources {
        if let Some(raw) = source.get("url").and_then(Value::as_str)
            && let Ok(url) = Url::parse(raw)
            && config.asset_url_allowed(&url)
        {
            return Ok(Zeroizing::new(raw.to_owned()));
        }
    }
    Err(DeezerError::ResponseMismatch {
        detail: "media source URL is outside the allowed hosts",
    }
    .into_invalid())
}

fn synthetic_uuid() -> String {
    let mut bytes = rand::random::<[u8; 16]>();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use deezly_domain::error::ProviderErrorKind;

    use super::*;

    fn test_config() -> DeezerConfig {
        let base = "http://127.0.0.1:8080";
        DeezerConfig::new(
            &format!("{base}/ajax/gw-light.php"),
            base,
            &format!("{base}/v1/get_url"),
        )
        .expect("loopback config")
    }

    fn valid_grant(url: &str) -> Value {
        serde_json::json!({
            "data": [{
                "media": [{
                    "media_type": "FULL",
                    "type": "FULL",
                    "format": "FLAC",
                    "cipher": {"type": "BF_CBC_STRIPE", "format": "FLAC"},
                    "sources": [{"url": url}]
                }]
            }]
        })
    }

    #[test]
    fn parse_media_grant_refuses_malformed_or_untrusted_grants() {
        let config = test_config();
        let valid_url = "http://127.0.0.1:8080/media/1?sig=x";
        let grant = valid_grant(valid_url);
        assert_eq!(
            parse_media_grant(&grant, &config, "FLAC")
                .expect("valid grant")
                .as_str(),
            valid_url
        );

        let invalid = |grant: Value| {
            let error = parse_media_grant(&grant, &config, "FLAC").expect_err("shape error");
            assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
        };

        let mut missing = valid_grant(valid_url);
        let media = missing["data"][0]["media"][0]
            .as_object_mut()
            .expect("media object");
        media.remove("media_type");
        media.remove("type");
        invalid(missing);

        let mut wrong_type = valid_grant(valid_url);
        wrong_type["data"][0]["media"][0]["media_type"] = serde_json::json!("PREVIEW");
        invalid(wrong_type);

        let mut wrong_cipher = valid_grant(valid_url);
        wrong_cipher["data"][0]["media"][0]["cipher"]["type"] = serde_json::json!("NONE");
        invalid(wrong_cipher);

        let mut missing_format = valid_grant(valid_url);
        let media = missing_format["data"][0]["media"][0]
            .as_object_mut()
            .expect("media object");
        media.remove("format");
        media["cipher"]
            .as_object_mut()
            .expect("cipher object")
            .remove("format");
        invalid(missing_format);

        let mut empty_sources = valid_grant(valid_url);
        empty_sources["data"][0]["media"][0]["sources"] = serde_json::json!([]);
        invalid(empty_sources);

        invalid(valid_grant("https://evil.test/media/1?sig=x"));

        let mut downgraded = valid_grant(valid_url);
        downgraded["data"][0]["media"][0]["cipher"]["format"] = serde_json::json!("MP3_128");
        let error = parse_media_grant(&downgraded, &config, "FLAC").expect_err("downgrade");
        assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
        assert!(error.to_string().contains("format_mismatch"));

        let mut mixed_sources = valid_grant(valid_url);
        mixed_sources["data"][0]["media"][0]["sources"] = serde_json::json!([
            {"url": "https://evil.test/media/1?sig=x"},
            {"url": valid_url}
        ]);
        assert_eq!(
            parse_media_grant(&mixed_sources, &config, "FLAC")
                .expect("allowed source")
                .as_str(),
            valid_url
        );
    }

    #[test]
    fn content_range_parser_accepts_exact_ranges_only() {
        assert_eq!(parse_content_range("bytes 0-0/6244"), Some((0, 0, 6244)));
        assert_eq!(
            parse_content_range("bytes 2048-4095/6244"),
            Some((2048, 4095, 6244))
        );
        assert_eq!(parse_content_range("bytes 0-6244/6244"), None);
        assert_eq!(parse_content_range("bytes 4096-2048/6244"), None);
        assert_eq!(parse_content_range("bytes */6244"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
    }

    #[test]
    fn synthetic_uuid_is_unique_and_shaped() {
        let first = synthetic_uuid();
        let second = synthetic_uuid();
        assert_eq!(first.len(), 36);
        assert_ne!(first, second);
        assert_eq!(first.as_bytes()[14], b'4');
        assert!(matches!(first.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_eq!(first.match_indices('-').count(), 4);
    }
}
