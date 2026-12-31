//! Deezer endpoint calls for the isolated probe: gateway, media grant,
//! CDN byte ranges, public API and web-player bundle. Every URL that can
//! carry a token or signature stays inside this module as a zeroized string;
//! callers get only sanitized metadata and byte counts.

use std::sync::Arc;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{RateLimiter, allowed_deezer_host, allowed_public_asset_host, transport_kind};

/// Deeper gateway endpoint.
pub const GATEWAY_URL: &str = "https://www.deezer.com/ajax/gw-light.php";
/// Media licence endpoint.
pub const MEDIA_URL: &str = "https://media.deezer.com/v1/get_url";
/// Public web-player page that references the app-web bundle.
pub const EXPLORE_URL: &str = "https://www.deezer.com/en/channels/explore/";
/// Public API root (no cookie).
pub const PUBLIC_API_ROOT: &str = "https://api.deezer.com";
/// Maximum accepted CDN body size for the probe (64 MiB).
pub const MAX_CDN_BYTES: usize = 64 * 1024 * 1024;

/// Gateway, media and public clients plus secret request state.
pub struct Gateway {
    client: reqwest::Client,
    limiter: Arc<RateLimiter>,
    arl: Zeroizing<String>,
    api_token: Zeroizing<String>,
}

/// Error from a gateway or public API call, without URL or response body.
pub enum GwError {
    /// Transport failure category.
    Transport(&'static str),
    /// Non-2xx HTTP status.
    Status(u16),
    /// Response exceeded the bounded body limit.
    TooLarge,
    /// Response was not valid JSON.
    InvalidJson,
    /// A header value could not be built (the secret is never printed).
    InvalidHeader,
}

impl GwError {
    /// Sanitized description for the transcript.
    pub fn detail(&self) -> String {
        match self {
            Self::Transport(kind) => format!("transport={kind}"),
            Self::Status(status) => format!("http_status={status}"),
            Self::TooLarge => "response_too_large".to_string(),
            Self::InvalidJson => "invalid_json".to_string(),
            Self::InvalidHeader => "invalid_request_header".to_string(),
        }
    }
}

/// Media call failure, without URL, token or server message.
pub enum MediaCallError {
    /// Transport failure category.
    Transport(&'static str),
    /// Non-2xx HTTP status.
    Status(u16),
    /// Response exceeded the bounded body limit.
    TooLarge,
    /// Response was not valid JSON.
    InvalidJson,
    /// Server returned a structured refusal.
    Refused(MediaError),
    /// Response shape did not match the expected media schema.
    InvalidShape,
}

impl MediaCallError {
    /// Sanitized description for the transcript.
    pub fn detail(&self) -> String {
        match self {
            Self::Transport(kind) => format!("transport={kind}"),
            Self::Status(status) => format!("http_status={status}"),
            Self::TooLarge => "response_too_large".to_string(),
            Self::InvalidJson => "invalid_json".to_string(),
            Self::Refused(error) => format!("refused code={} kind={}", error.code, error.kind),
            Self::InvalidShape => "invalid_shape".to_string(),
        }
    }
}

/// One media source URL, never printed or formatted.
pub struct SignedSource {
    /// HTTPS Deezer CDN URL carrying a signature.
    url: Zeroizing<String>,
}

impl SignedSource {
    /// Checks the URL host before any CDN request and returns the host.
    pub fn validate(&self) -> Result<String, String> {
        let parsed = reqwest::Url::parse(&self.url)
            .map_err(|_| "signed URL is not a valid URL".to_string())?;
        allowed_deezer_host(&parsed)
            .ok_or_else(|| "signed URL host is not HTTPS deezer.com".to_string())
    }
}

/// Media grant returned by `/v1/get_url` (sanitized fields only).
pub struct MediaGrant {
    /// Returned media type (`FULL`, ...).
    pub media_type: String,
    /// Returned cipher name.
    pub cipher: String,
    /// Granted format (`MP3_128`, `MP3_320`, `FLAC`).
    pub format: String,
    /// Not-before Unix timestamp, when present.
    pub nbf: Option<i64>,
    /// Expiry Unix timestamp, when present.
    pub exp: Option<i64>,
    /// Returned sources in server order.
    pub sources: Vec<SignedSource>,
}

/// Short error kind from the media endpoint (never the raw message).
pub struct MediaError {
    /// Numeric or textual error code, sanitized.
    pub code: String,
    /// Short sanitized message classification.
    pub kind: String,
}

/// Result of one CDN ranged request.
pub struct CdnResponse {
    /// HTTP status code.
    pub status: u16,
    /// CDN host name (validated).
    pub host: String,
    /// Byte body (may be the full file if the server ignored `Range`).
    pub bytes: Vec<u8>,
    /// Absolute start requested.
    pub requested_start: u64,
    /// Absolute end requested.
    pub requested_end: u64,
    /// Start parsed from `Content-Range`, when present.
    pub returned_start: Option<u64>,
    /// End parsed from `Content-Range`, when present.
    pub returned_end: Option<u64>,
    /// Total length parsed from `Content-Range`, when present.
    pub total: Option<u64>,
    /// True when status 200 was returned although a range was requested.
    pub range_ignored: bool,
}

impl CdnResponse {
    /// True when a 206 response carries the exact requested range and span.
    pub fn range_matches(&self) -> bool {
        let expected_len = self.requested_end - self.requested_start + 1;
        self.status == 206
            && !self.range_ignored
            && self.returned_start == Some(self.requested_start)
            && self.returned_end == Some(self.requested_end)
            && self.bytes.len() as u64 == expected_len
    }
}

impl Gateway {
    /// Creates the gateway state with a validated, trimmed ARL.
    pub fn new(client: reqwest::Client, limiter: Arc<RateLimiter>, arl: Zeroizing<String>) -> Self {
        Self {
            client,
            limiter,
            arl,
            api_token: Zeroizing::new(String::new()),
        }
    }

    /// Stores the gateway `api_token` for later calls.
    pub fn set_api_token(&mut self, token: &str) {
        self.api_token = Zeroizing::new(token.to_string());
    }

    /// Performs a gateway call. `cookie` attaches `arl` only to this call.
    pub async fn gw(&mut self, method: &str, body: Value, cookie: bool) -> Result<Value, GwError> {
        self.limiter.acquire().await;
        let mut url = reqwest::Url::parse(GATEWAY_URL).map_err(|_| GwError::InvalidHeader)?;
        url.query_pairs_mut()
            .append_pair("method", method)
            .append_pair("input", "3")
            .append_pair("api_version", "1.0")
            .append_pair("api_token", self.api_token.as_str());
        let mut request = self
            .client
            .post(url)
            .header("Content-Language", "en")
            .header("Accept-Language", "en")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
        if cookie {
            let value = format!("arl={}", self.arl.as_str());
            let header = reqwest::header::HeaderValue::from_str(&value)
                .map_err(|_| GwError::InvalidHeader)?;
            request = request.header(reqwest::header::COOKIE, header);
        }
        let response = request
            .send()
            .await
            .map_err(|error| GwError::Transport(transport_kind(&error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(GwError::Status(status.as_u16()));
        }
        let bytes = read_bounded(response, 4 * 1024 * 1024)
            .await
            .map_err(|kind| match kind {
                BodyError::Transport(kind) => GwError::Transport(kind),
                BodyError::TooLarge => GwError::TooLarge,
            })?;
        let text = Zeroizing::new(String::from_utf8_lossy(&bytes).into_owned());
        serde_json::from_str(&text).map_err(|_| GwError::InvalidJson)
    }

    /// Authenticated user-data call.
    pub async fn get_user_data(&mut self) -> Result<Value, GwError> {
        self.gw("deezer.getUserData", json!({}), true).await
    }

    /// Anonymous user-data call (session-expiry surface).
    pub async fn login_surface(&mut self) -> Result<Value, GwError> {
        self.gw("deezer.getUserData", json!({}), false).await
    }

    /// Account profile page read for one tab.
    pub async fn page_profile(
        &mut self,
        user_id: i64,
        tab: &str,
        nb: i64,
    ) -> Result<Value, GwError> {
        self.gw(
            "deezer.pageProfile",
            json!({"USER_ID": user_id, "tab": tab, "nb": nb}),
            true,
        )
        .await
    }

    /// Songs of one playlist of the listener's own account.
    pub async fn playlist_songs(&mut self, playlist_id: i64, nb: i64) -> Result<Value, GwError> {
        self.gw(
            "playlist.getSongs",
            json!({"PLAYLIST_ID": playlist_id, "nb": nb}),
            true,
        )
        .await
    }

    /// Track metadata and `TRACK_TOKEN` through the gateway.
    pub async fn song_data(&mut self, track_id: i64) -> Result<Value, GwError> {
        self.gw("song.getData", json!({"sng_id": track_id}), true)
            .await
    }

    /// Creates one private playlist.
    pub async fn playlist_create(
        &mut self,
        title: &str,
        description: &str,
    ) -> Result<Value, GwError> {
        self.gw(
            "playlist.create",
            json!({"title": title, "status": 1, "description": description, "songs": []}),
            true,
        )
        .await
    }

    /// Updates one playlist description.
    pub async fn playlist_update(
        &mut self,
        playlist_id: i64,
        description: &str,
    ) -> Result<Value, GwError> {
        self.gw(
            "playlist.update",
            json!({"PLAYLIST_ID": playlist_id, "description": description}),
            true,
        )
        .await
    }

    /// Adds songs `[id, 0]` to one playlist.
    pub async fn playlist_add_songs(
        &mut self,
        playlist_id: i64,
        songs: &[[i64; 2]],
    ) -> Result<Value, GwError> {
        self.gw(
            "playlist.addSongs",
            json!({"PLAYLIST_ID": playlist_id, "songs": songs, "offset": -1}),
            true,
        )
        .await
    }

    /// Removes songs `[id, 0]` from one playlist.
    pub async fn playlist_delete_songs(
        &mut self,
        playlist_id: i64,
        songs: &[[i64; 2]],
    ) -> Result<Value, GwError> {
        self.gw(
            "playlist.deleteSongs",
            json!({"PLAYLIST_ID": playlist_id, "songs": songs}),
            true,
        )
        .await
    }

    /// Deletes one playlist.
    pub async fn playlist_delete(&mut self, playlist_id: i64) -> Result<Value, GwError> {
        self.gw("playlist.delete", json!({"PLAYLIST_ID": playlist_id}), true)
            .await
    }

    /// Adds or removes one track in favourites (`favorite_song.add/remove`).
    pub async fn favorite_song(&mut self, method: &str, track_id: i64) -> Result<Value, GwError> {
        self.gw(method, json!({"SNG_ID": track_id}), true).await
    }

    /// Sends one listen report transition (`log.listen`).
    pub async fn log_listen(
        &mut self,
        track_id: i64,
        format: &str,
        stream_id: &str,
        now_seconds: i64,
    ) -> Result<Value, GwError> {
        let timestamp = now_seconds - 1;
        let body = json!({
            "params": {
                "type": 0,
                "stat": {"seek": 0, "pause": 0, "sync": 0, "next": true},
                "lt": 1,
                "timestamp": timestamp,
                "ts_listen": timestamp,
                "media": {"id": track_id, "type": "song", "format": format},
                "payload": {},
                "dev": {"v": "0.0.0", "t": 0},
                "ls": [],
                "is_shuffle": false,
                "stream_id": stream_id
            }
        });
        self.gw("log.listen", body, true).await
    }

    /// Requests one media format for one track token (no cookie).
    pub async fn get_media(
        &self,
        license_token: &str,
        track_token: &str,
        format: &str,
    ) -> Result<MediaGrant, MediaCallError> {
        let license_json = Zeroizing::new(
            serde_json::to_string(license_token).map_err(|_| MediaCallError::InvalidShape)?,
        );
        let track_json = Zeroizing::new(
            serde_json::to_string(track_token).map_err(|_| MediaCallError::InvalidShape)?,
        );
        let format_json =
            serde_json::to_string(format).map_err(|_| MediaCallError::InvalidShape)?;
        let payload = Zeroizing::new(format!(
            "{{\"license_token\":{},\"media\":[{{\"type\":\"FULL\",\"formats\":[{{\"cipher\":\"BF_CBC_STRIPE\",\"format\":{}}}]}}],\"track_tokens\":[{}]}}",
            license_json.as_str(),
            format_json,
            track_json.as_str()
        ));
        self.limiter.acquire().await;
        let response = self
            .client
            .post(MEDIA_URL)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("Content-Language", "en")
            .header("Accept-Language", "en")
            .body(payload.as_str().to_owned())
            .send()
            .await
            .map_err(|error| MediaCallError::Transport(transport_kind(&error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(MediaCallError::Status(status.as_u16()));
        }
        let bytes = read_bounded(response, 2 * 1024 * 1024)
            .await
            .map_err(|kind| match kind {
                BodyError::Transport(kind) => MediaCallError::Transport(kind),
                BodyError::TooLarge => MediaCallError::TooLarge,
            })?;
        let text = Zeroizing::new(String::from_utf8_lossy(&bytes).into_owned());
        let value: Value = serde_json::from_str(&text).map_err(|_| MediaCallError::InvalidJson)?;
        if let Some(errors) = value.get("errors") {
            if let Some(first) = errors.as_array().and_then(|items| items.first()) {
                return Err(MediaCallError::Refused(media_error_from(first)));
            }
            if errors.is_object() && !errors.as_object().is_some_and(|map| map.is_empty()) {
                return Err(MediaCallError::Refused(media_error_from(errors)));
            }
        }
        parse_media_grant(&value).ok_or(MediaCallError::InvalidShape)
    }

    /// GET on the public API (`api.deezer.com`) with no cookie and a bound.
    pub async fn public_get_json(&self, path_and_query: &str) -> Result<Value, GwError> {
        let url = format!("{PUBLIC_API_ROOT}{path_and_query}");
        let parsed = reqwest::Url::parse(&url).map_err(|_| GwError::InvalidHeader)?;
        if allowed_deezer_host(&parsed).as_deref() != Some("api.deezer.com") {
            return Err(GwError::InvalidHeader);
        }
        self.limiter.acquire().await;
        let response = self
            .client
            .get(parsed)
            .header("Accept-Language", "en")
            .send()
            .await
            .map_err(|error| GwError::Transport(transport_kind(&error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(GwError::Status(status.as_u16()));
        }
        let bytes = read_bounded(response, 1024 * 1024)
            .await
            .map_err(|kind| match kind {
                BodyError::Transport(kind) => GwError::Transport(kind),
                BodyError::TooLarge => GwError::TooLarge,
            })?;
        let text = String::from_utf8_lossy(&bytes);
        serde_json::from_str(&text).map_err(|_| GwError::InvalidJson)
    }

    /// Fetches a public Deezer text resource (web player HTML or JS bundle)
    /// from an allowlisted HTTPS Deezer host, bounded and rate-limited.
    pub async fn fetch_text(&self, url: &str, max_bytes: usize) -> Result<String, String> {
        let parsed = reqwest::Url::parse(url).map_err(|_| "invalid URL".to_string())?;
        allowed_public_asset_host(&parsed)
            .ok_or_else(|| "host is not HTTPS Deezer public asset".to_string())?;
        self.limiter.acquire().await;
        let response = self
            .client
            .get(parsed)
            .header("Accept-Language", "en")
            .send()
            .await
            .map_err(|error| format!("transport={}", transport_kind(&error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("http_status={}", status.as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length as usize > max_bytes)
        {
            return Err("response_too_large".to_string());
        }
        let bytes = read_bounded(response, max_bytes)
            .await
            .map_err(|kind| match kind {
                BodyError::Transport(kind) => format!("transport={kind}"),
                BodyError::TooLarge => "response_too_large".to_string(),
            })?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Ranged GET on a validated signed CDN URL (no cookie, outside the
    /// shared API bucket, sequential in the probe).
    pub async fn cdn_range(
        &self,
        source: &SignedSource,
        start: u64,
        end: u64,
    ) -> Result<CdnResponse, String> {
        if end < start {
            return Err("invalid byte range".to_string());
        }
        if end - start + 1 > MAX_CDN_BYTES as u64 {
            return Err("requested range exceeds 64 MiB".to_string());
        }
        let host = source.validate()?;
        let response = self
            .client
            .get(source.url.as_str())
            .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(|error| format!("transport={}", transport_kind(&error)))?;
        let status = response.status().as_u16();
        if status != 200 && status != 206 {
            return Err(format!("http_status={status}"));
        }
        let content_range = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let (returned_start, returned_end, total) = content_range
            .as_deref()
            .and_then(parse_content_range)
            .map_or((None, None, None), |(start, end, total)| {
                (Some(start), Some(end), Some(total))
            });
        let bytes = read_bounded(response, MAX_CDN_BYTES)
            .await
            .map_err(|kind| match kind {
                BodyError::Transport(kind) => format!("transport={kind}"),
                BodyError::TooLarge => "response_too_large".to_string(),
            })?;
        Ok(CdnResponse {
            status,
            host,
            bytes,
            requested_start: start,
            requested_end: end,
            returned_start,
            returned_end,
            total,
            range_ignored: status == 200,
        })
    }
}

enum BodyError {
    Transport(&'static str),
    TooLarge,
}

async fn read_bounded(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, BodyError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| BodyError::Transport(transport_kind(&error)))?
    {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(BodyError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Parses `Content-Range: bytes start-end/total`.
pub fn parse_content_range(header: &str) -> Option<(u64, u64, u64)> {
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

fn parse_media_grant(value: &Value) -> Option<MediaGrant> {
    let media = value
        .get("data")?
        .as_array()?
        .first()?
        .get("media")?
        .as_array()?
        .first()?;
    let media_type = media
        .get("media_type")
        .and_then(Value::as_str)
        .or_else(|| media.get("type").and_then(Value::as_str))?
        .to_string();
    let cipher_object = media.get("cipher")?;
    let cipher = cipher_object
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| cipher_object.as_str())?
        .to_string();
    let format = cipher_object
        .get("format")
        .and_then(Value::as_str)
        .or_else(|| media.get("format").and_then(Value::as_str))?
        .to_string();
    let nbf = media.get("nbf").and_then(value_to_i64);
    let exp = media.get("exp").and_then(value_to_i64);
    let mut sources = Vec::new();
    for source in media.get("sources")?.as_array()? {
        let url = source.get("url")?.as_str()?;
        if url.is_empty() {
            return None;
        }
        sources.push(SignedSource {
            url: Zeroizing::new(url.to_string()),
        });
    }
    if sources.is_empty() {
        return None;
    }
    Some(MediaGrant {
        media_type,
        cipher,
        format,
        nbf,
        exp,
        sources,
    })
}

fn media_error_from(value: &Value) -> MediaError {
    let code = value
        .get("code")
        .map(short_code)
        .unwrap_or_else(|| "unknown".to_string());
    let kind = value
        .get("message")
        .and_then(Value::as_str)
        .map(message_kind)
        .unwrap_or_else(|| "other".to_string());
    MediaError { code, kind }
}

/// Extracts a short sanitized error code from a gateway envelope.
pub fn envelope_error(value: &Value) -> Option<(String, String)> {
    let error = value.get("error")?;
    match error {
        Value::Null => None,
        Value::Array(items) if items.is_empty() => None,
        Value::Array(items) => items.first().map(error_parts),
        Value::Object(map) if map.is_empty() => None,
        Value::Object(map) => {
            if map.contains_key("code") || map.contains_key("message") {
                Some(error_parts(error))
            } else {
                None
            }
        }
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(("text".to_string(), message_kind(text))),
        Value::Bool(false) => None,
        _ => None,
    }
}

fn error_parts(value: &Value) -> (String, String) {
    let code = value
        .get("code")
        .map(short_code)
        .unwrap_or_else(|| "unknown".to_string());
    let kind = value
        .get("message")
        .and_then(Value::as_str)
        .map(message_kind)
        .unwrap_or_else(|| "other".to_string());
    (code, kind)
}

/// Keeps a short alphanumeric error code; never a message or URL.
pub fn short_code(value: &Value) -> String {
    let raw = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        _ => return "unknown".to_string(),
    };
    let cleaned: String = raw
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        .take(24)
        .collect();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

/// Classifies a server message into a fixed vocabulary; the raw message is
/// never printed.
pub fn message_kind(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    let kind = if lower.contains("license") {
        "license"
    } else if lower.contains("format") || lower.contains("quality") {
        "format"
    } else if lower.contains("country") || lower.contains("geo") {
        "country"
    } else if lower.contains("rights") || lower.contains("copyright") {
        "rights"
    } else if lower.contains("token") {
        "token"
    } else if lower.contains("country") {
        "country"
    } else if lower.contains("auth") || lower.contains("login") || lower.contains("session") {
        "auth"
    } else if lower.contains("limit") || lower.contains("too many") {
        "limit"
    } else if lower.contains("not found") {
        "not_found"
    } else if lower.contains("track") {
        "track"
    } else {
        "other"
    };
    kind.to_string()
}

/// Converts a JSON number or numeric string to `i64`.
pub fn value_to_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|v| i64::try_from(v).ok())),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Converts a JSON boolean, 0/1 or textual flag to a boolean.
pub fn value_as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => number.as_i64().map(|n| n != 0),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parser_accepts_bytes_range_and_rejects_bad_values() {
        assert_eq!(
            parse_content_range("bytes 6144-12287/345678"),
            Some((6144, 12287, 345678))
        );
        assert_eq!(parse_content_range("bytes */345678"), None);
        assert_eq!(parse_content_range("bytes 200-100/345678"), None);
        assert_eq!(parse_content_range("bytes 0-345678/345678"), None);
        assert_eq!(parse_content_range("items 0-10/20"), None);
    }

    #[test]
    fn envelope_error_handles_empty_and_structured_errors() {
        assert!(envelope_error(&json!({"error": []})).is_none());
        assert!(envelope_error(&json!({"error": {}})).is_none());
        let (code, kind) = envelope_error(&json!({
            "error": {"code": 4, "message": "You need to be authenticated"}
        }))
        .expect("error");
        assert_eq!(code, "4");
        assert_eq!(kind, "auth");
        let (code, kind) = envelope_error(&json!({
            "error": [{"code": "VALID_TOKEN_REQUIRED", "message": "License token is invalid"}]
        }))
        .expect("error");
        assert_eq!(code, "VALID_TOKEN_REQUIRED");
        assert_eq!(kind, "license");
    }

    #[test]
    fn media_grant_parser_extracts_sanitized_fields_and_sources() {
        let value = json!({
            "data": [{
                "media": [{
                    "media_type": "FULL",
                    "cipher": {"type": "BF_CBC_STRIPE", "format": "MP3_128"},
                    "nbf": 1700000000,
                    "exp": 1700003600,
                    "sources": [
                        {"url": "https://cdns-content.deezer.com/file.mp3?token=abc", "provider": "direct"}
                    ]
                }]
            }]
        });
        let grant = parse_media_grant(&value).expect("grant");
        assert_eq!(grant.media_type, "FULL");
        assert_eq!(grant.cipher, "BF_CBC_STRIPE");
        assert_eq!(grant.format, "MP3_128");
        assert_eq!(grant.nbf, Some(1_700_000_000));
        assert_eq!(grant.exp, Some(1_700_003_600));
        assert_eq!(grant.sources.len(), 1);
        assert_eq!(
            grant.sources[0].validate().expect("host"),
            "cdns-content.deezer.com".to_string()
        );
        let fallback = json!({
            "data": [{
                "media": [{
                    "type": "FULL",
                    "cipher": {"type": "BF_CBC_STRIPE"},
                    "format": "FLAC",
                    "sources": [{"url": "https://cdns-content.deezer.com/file.flac"}]
                }]
            }]
        });
        let fallback = parse_media_grant(&fallback).expect("fallback grant");
        assert_eq!(fallback.media_type, "FULL");
        assert_eq!(fallback.cipher, "BF_CBC_STRIPE");
        assert_eq!(fallback.format, "FLAC");
    }

    #[test]
    fn signed_url_host_validation_checks_https_deezer_scope() {
        let good = SignedSource {
            url: Zeroizing::new("https://cdns-content.deezer.com/file.mp3?token=abc".to_string()),
        };
        assert_eq!(
            good.validate().expect("host"),
            "cdns-content.deezer.com".to_string()
        );
        let bad = SignedSource {
            url: Zeroizing::new("https://example.test/file.mp3?token=abc".to_string()),
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn cdn_range_match_requires_the_full_requested_span() {
        let make = |status: u16, len: usize| CdnResponse {
            status,
            host: "cdn.deezer.com".to_string(),
            bytes: vec![0u8; len],
            requested_start: 0,
            requested_end: 9,
            returned_start: Some(0),
            returned_end: Some(9),
            total: Some(100),
            range_ignored: status == 200,
        };
        assert!(make(206, 10).range_matches());
        assert!(!make(206, 9).range_matches());
        assert!(!make(200, 10).range_matches());
    }

    #[test]
    fn value_helpers_parse_common_shapes() {
        assert_eq!(value_to_i64(&json!(42)), Some(42));
        assert_eq!(value_to_i64(&json!("42")), Some(42));
        assert_eq!(value_as_bool(&json!(true)), Some(true));
        assert_eq!(value_as_bool(&json!(0)), Some(false));
        assert_eq!(value_as_bool(&json!("1")), Some(true));
        assert_eq!(message_kind("Country not available"), "country");
        assert_eq!(message_kind("something unexpected"), "other");
    }
}
