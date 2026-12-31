//! Deezer endpoint calls for the isolated probe: gateway, media grant,
//! CDN byte ranges, public API and web-player bundle. Every URL that can
//! carry a token or signature stays inside this module as a zeroized string;
//! callers get only sanitized metadata and byte counts.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{RateLimiter, allowed_deezer_host, classify_cdn_url, transport_kind};

/// Deeper gateway endpoint.
pub const GATEWAY_URL: &str = "https://www.deezer.com/ajax/gw-light.php";
/// Media licence endpoint.
pub const MEDIA_URL: &str = "https://media.deezer.com/v1/get_url";

/// Shape of the media endpoint advertised by `URL_MEDIA` in user data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaUrlShape {
    Base,
    Endpoint,
}

impl MediaUrlShape {
    pub fn label(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Endpoint => "endpoint",
        }
    }
}

/// Result of validating `URL_MEDIA` against the fixed endpoint `MEDIA_URL`.
/// The probe always calls `MEDIA_URL`; an accepted value can only describe
/// that same HTTPS host and either its base URL or its `/v1/get_url` path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaUrlCheck {
    Accepted {
        shape: MediaUrlShape,
        host: String,
    },
    Rejected {
        host: String,
        https: bool,
        host_matches: bool,
        path_kind: &'static str,
    },
}

/// Keeps a short host label from a parsed URL (never a path, query or URL).
pub fn sanitize_host(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

pub fn classify_media_url(raw: &str) -> MediaUrlCheck {
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return MediaUrlCheck::Rejected {
            host: "unknown".to_string(),
            https: false,
            host_matches: false,
            path_kind: "invalid",
        };
    };
    let allowed = reqwest::Url::parse(MEDIA_URL).ok();
    let host = sanitize_host(parsed.host_str().unwrap_or(""));
    let https = parsed.scheme() == "https";
    let host_matches = allowed.as_ref().is_some_and(|allowed| {
        parsed.scheme() == allowed.scheme()
            && parsed.port() == allowed.port()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed
                .host_str()
                .zip(allowed.host_str())
                .is_some_and(|(observed, expected)| observed.eq_ignore_ascii_case(expected))
    });
    let allowed_path = allowed
        .as_ref()
        .map(reqwest::Url::path)
        .unwrap_or("/v1/get_url");
    let path = parsed.path();
    let shape = match path {
        "" | "/" => Some(MediaUrlShape::Base),
        path if path == allowed_path || path.strip_suffix('/') == Some(allowed_path) => {
            Some(MediaUrlShape::Endpoint)
        }
        _ => None,
    };
    match (host_matches, shape) {
        (true, Some(shape)) => MediaUrlCheck::Accepted { shape, host },
        _ => MediaUrlCheck::Rejected {
            host,
            https,
            host_matches,
            path_kind: shape.map(MediaUrlShape::label).unwrap_or("other"),
        },
    }
}
/// Public web-player page that references the app-web bundle.
pub const EXPLORE_URL: &str = "https://www.deezer.com/en/channels/explore/";
/// Public API root (no cookie).
pub const PUBLIC_API_ROOT: &str = "https://api.deezer.com";
/// Maximum accepted CDN body size for the probe (64 MiB).
pub const MAX_CDN_BYTES: usize = 64 * 1024 * 1024;
/// Bounds for the in-memory gateway cookie replay.
const MAX_SESSION_COOKIES: usize = 12;
const MAX_COOKIE_NAME: usize = 32;
const MAX_COOKIE_VALUE: usize = 256;
const MAX_COOKIE_HEADER: usize = 4096;

/// Gateway session cookies kept in memory only (never printed) and replayed
/// on authenticated calls the way a browser cookie jar would. The user's
/// ARL is never replaced by a response cookie.
#[derive(Default)]
struct SessionCookies {
    pairs: BTreeMap<String, Zeroizing<String>>,
}

impl SessionCookies {
    fn sanitize_name(name: &str) -> Option<&str> {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_COOKIE_NAME
            || !trimmed.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
            })
        {
            return None;
        }
        Some(trimmed)
    }

    fn set(&mut self, name: &str, value: &str) {
        let Some(name) = Self::sanitize_name(name) else {
            return;
        };
        if name.eq_ignore_ascii_case("arl") {
            return;
        }
        let existing = self
            .pairs
            .keys()
            .find(|key| key.eq_ignore_ascii_case(name))
            .cloned();
        if value.is_empty() {
            if let Some(existing) = existing {
                self.pairs.remove(&existing);
            }
            return;
        }
        if value.len() > MAX_COOKIE_VALUE
            || value.chars().any(|character| {
                character.is_control()
                    || character.is_whitespace()
                    || matches!(character, ';' | '"' | '\\')
            })
        {
            return;
        }
        if existing.is_none() && self.pairs.len() >= MAX_SESSION_COOKIES {
            return;
        }
        if let Some(existing) = existing {
            self.pairs.remove(&existing);
        }
        self.pairs
            .insert(name.to_string(), Zeroizing::new(value.to_string()));
    }

    fn store_set_cookie(&mut self, header: &str) {
        if let Some((name, rest)) = header.split_once('=') {
            let value = rest.split(';').next().unwrap_or("").trim();
            self.set(name, value);
        }
    }

    fn contains(&self, name: &str) -> bool {
        self.pairs.keys().any(|key| key.eq_ignore_ascii_case(name))
    }

    fn len(&self) -> usize {
        self.pairs.len()
    }

    fn header(&self, arl: &str) -> String {
        let mut header = format!("arl={arl}");
        for (name, value) in &self.pairs {
            if header.len() + 2 + name.len() + 1 + value.len() > MAX_COOKIE_HEADER {
                break;
            }
            header.push_str("; ");
            header.push_str(name);
            header.push('=');
            header.push_str(value.as_str());
        }
        header
    }
}

fn session_id_from_value(value: &Value) -> Option<&str> {
    value
        .pointer("/results/SESSION_ID")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|session| !session.is_empty())
}

fn gateway_url(method: &str, api_token: &str) -> Result<reqwest::Url, GwError> {
    let mut url = reqwest::Url::parse(GATEWAY_URL).map_err(|_| GwError::InvalidHeader)?;
    url.query_pairs_mut()
        .append_pair("method", method)
        .append_pair("input", "3")
        .append_pair("api_version", "1.0")
        .append_pair("api_token", api_token);
    Ok(url)
}

/// Gateway, media and public clients plus secret request state.
pub struct Gateway {
    client: reqwest::Client,
    limiter: Arc<RateLimiter>,
    arl: Zeroizing<String>,
    api_token: Zeroizing<String>,
    session_cookies: SessionCookies,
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

/// Sanitized reason a signed source URL was rejected.
pub struct SignedSourceRejection {
    pub host: String,
    pub reason: &'static str,
}

impl SignedSource {
    /// Checks the URL host before any CDN request and returns the host.
    pub fn inspect(&self) -> Result<String, SignedSourceRejection> {
        let parsed = reqwest::Url::parse(&self.url).map_err(|_| SignedSourceRejection {
            host: "invalid".to_string(),
            reason: "invalid_url",
        })?;
        let host = sanitize_host(parsed.host_str().unwrap_or(""));
        classify_cdn_url(&parsed).map_err(|rejection| SignedSourceRejection {
            host,
            reason: rejection.label(),
        })
    }

    pub fn validate(&self) -> Result<String, String> {
        self.inspect().map_err(|rejection| {
            format!(
                "signed URL rejected reason={} host={}",
                rejection.reason, rejection.host
            )
        })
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
            session_cookies: SessionCookies::default(),
        }
    }

    /// Stores the gateway `api_token` for later calls.
    pub fn set_api_token(&mut self, token: &str) {
        self.api_token = Zeroizing::new(token.to_string());
    }

    /// Number of in-memory gateway session cookies received so far.
    pub fn session_cookie_count(&self) -> usize {
        self.session_cookies.len()
    }

    /// Whether an in-memory gateway session cookie with this name exists.
    pub fn has_session_cookie(&self, name: &str) -> bool {
        self.session_cookies.contains(name)
    }

    /// Performs a gateway call. `cookie` attaches the ARL and the in-memory
    /// session cookies to this call only.
    pub async fn gw(&mut self, method: &str, body: Value, cookie: bool) -> Result<Value, GwError> {
        self.gw_with_token(method, body, cookie, None).await
    }

    async fn gw_with_token(
        &mut self,
        method: &str,
        body: Value,
        cookie: bool,
        bootstrap_token: Option<&str>,
    ) -> Result<Value, GwError> {
        let token = match bootstrap_token {
            Some(token) => Zeroizing::new(token.to_string()),
            None => self.api_token.clone(),
        };
        self.limiter.acquire().await;
        let url = gateway_url(method, token.as_str())?;
        let mut request = self
            .client
            .post(url)
            .header("Content-Language", "en")
            .header("Accept-Language", "en")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
        if cookie {
            let value = Zeroizing::new(self.session_cookies.header(self.arl.as_str()));
            let header = reqwest::header::HeaderValue::from_str(value.as_str())
                .map_err(|_| GwError::InvalidHeader)?;
            request = request.header(reqwest::header::COOKIE, header);
        }
        let response = request
            .send()
            .await
            .map_err(|error| GwError::Transport(transport_kind(&error)))?;
        // The anonymous expiry observation must not seed the authenticated
        // session: only authenticated calls adopt response cookies.
        if cookie {
            for value in response.headers().get_all(reqwest::header::SET_COOKIE) {
                if let Ok(text) = value.to_str() {
                    self.session_cookies.store_set_cookie(text);
                }
            }
        }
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
        let value: Value = serde_json::from_str(&text).map_err(|_| GwError::InvalidJson)?;
        if cookie && let Some(session_id) = session_id_from_value(&value) {
            self.session_cookies.set("sid", session_id);
        }
        Ok(value)
    }

    /// Authenticated user-data call. Bootstraps with `api_token=null` like
    /// the web player, with the ARL and any gateway session cookies.
    pub async fn get_user_data(&mut self) -> Result<Value, GwError> {
        self.gw_with_token("deezer.getUserData", json!({}), true, Some("null"))
            .await
    }

    /// Anonymous user-data call (session-expiry surface, no cookie).
    pub async fn login_surface(&mut self) -> Result<Value, GwError> {
        self.gw_with_token("deezer.getUserData", json!({}), false, Some("null"))
            .await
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
        crate::http::allowed_cdn_host(&parsed)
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
    fn session_cookie_jar_replays_gateway_cookies_without_replacing_arl() {
        let mut jar = SessionCookies::default();
        jar.store_set_cookie("sid=synthetic-session-value; Path=/; HttpOnly; Secure");
        jar.store_set_cookie("arl=synthetic-other-arl; Path=/");
        jar.store_set_cookie("dzr_uniq_id=synthetic-device; Path=/");
        assert_eq!(jar.len(), 2);
        assert!(jar.contains("sid"));
        assert!(!jar.contains("arl"));
        assert_eq!(
            jar.header("synthetic-arl-value"),
            "arl=synthetic-arl-value; dzr_uniq_id=synthetic-device; sid=synthetic-session-value"
        );
        jar.set("sid", "synthetic-new-session");
        let header = jar.header("synthetic-arl-value");
        assert!(header.contains("sid=synthetic-new-session"));
        assert!(!header.contains("synthetic-session-value"));
        assert!(!header.contains("synthetic-other-arl"));
        jar.store_set_cookie("bad name=synthetic");
        jar.store_set_cookie("bad=synth\nthetic; Path=/");
        assert!(!jar.contains("bad"));
        jar.store_set_cookie("sid=");
        assert!(!jar.contains("sid"));
    }

    #[test]
    fn gateway_url_carries_method_version_and_token() {
        let bootstrap = gateway_url("deezer.getUserData", "null")
            .ok()
            .expect("bootstrap url");
        let pairs: BTreeMap<String, String> = bootstrap.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("method").map(String::as_str),
            Some("deezer.getUserData")
        );
        assert_eq!(pairs.get("input").map(String::as_str), Some("3"));
        assert_eq!(pairs.get("api_version").map(String::as_str), Some("1.0"));
        assert_eq!(pairs.get("api_token").map(String::as_str), Some("null"));
        let later = gateway_url("playlist.getSongs", "synthetic-check-form")
            .ok()
            .expect("later url");
        let pairs: BTreeMap<String, String> = later.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("api_token").map(String::as_str),
            Some("synthetic-check-form")
        );
    }

    #[test]
    fn session_id_value_extraction_reads_only_non_empty_strings() {
        assert_eq!(
            session_id_from_value(&json!({"results": {"SESSION_ID": " synthetic "}})),
            Some("synthetic")
        );
        assert_eq!(
            session_id_from_value(&json!({"results": {"SESSION_ID": ""}})),
            None
        );
        assert_eq!(session_id_from_value(&json!({"results": {}})), None);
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
    fn media_url_classifier_accepts_base_or_get_url_on_allowed_host_only() {
        let base = MediaUrlCheck::Accepted {
            shape: MediaUrlShape::Base,
            host: "media.deezer.com".to_string(),
        };
        let endpoint = MediaUrlCheck::Accepted {
            shape: MediaUrlShape::Endpoint,
            host: "media.deezer.com".to_string(),
        };
        assert_eq!(classify_media_url("https://media.deezer.com"), base);
        assert_eq!(classify_media_url("https://media.deezer.com/"), base);
        assert_eq!(
            classify_media_url("https://media.deezer.com/v1/get_url"),
            endpoint
        );
        assert_eq!(
            classify_media_url("https://media.deezer.com/v1/get_url/"),
            endpoint
        );
        let rejected = |raw: &str,
                        expected_host: &str,
                        expected_https: bool,
                        expected_host_matches: bool,
                        expected_path: &str| {
            match classify_media_url(raw) {
                MediaUrlCheck::Rejected {
                    host,
                    https,
                    host_matches,
                    path_kind,
                } => {
                    assert_eq!(host_matches, expected_host_matches, "raw={raw}");
                    assert_eq!(host, expected_host, "raw={raw}");
                    assert_eq!(https, expected_https, "raw={raw}");
                    assert_eq!(path_kind, expected_path, "raw={raw}");
                }
                other => panic!("unexpected result for {raw}: {other:?}"),
            }
        };
        rejected(
            "http://media.deezer.com/v1/get_url",
            "media.deezer.com",
            false,
            false,
            "endpoint",
        );
        rejected(
            "https://evil.test/v1/get_url",
            "evil.test",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://sub.media.deezer.com/v1/get_url",
            "sub.media.deezer.com",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://media.deezer.com.evil.test/v1/get_url",
            "media.deezer.com.evil.test",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://media.deezer.com./v1/get_url",
            "media.deezer.com.",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://media.deezer.com:8443/v1/get_url",
            "media.deezer.com",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://media.deezer.com@evil.test/v1/get_url",
            "evil.test",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://user:pass@media.deezer.com/v1/get_url",
            "media.deezer.com",
            true,
            false,
            "endpoint",
        );
        rejected(
            "https://media.deezer.com/v1/other",
            "media.deezer.com",
            true,
            true,
            "other",
        );
        rejected(
            "https://media.deezer.com/v2/get_url",
            "media.deezer.com",
            true,
            true,
            "other",
        );
        rejected(
            "https://media.deezer.com/v1/get_url//",
            "media.deezer.com",
            true,
            true,
            "other",
        );
        rejected("not a url", "unknown", false, false, "invalid");
    }

    #[test]
    fn sanitize_host_keeps_dots_and_bounds_length() {
        assert_eq!(sanitize_host("media.deezer.com"), "media.deezer.com");
        assert_eq!(sanitize_host(""), "unknown");
        assert_eq!(sanitize_host(&"a".repeat(100)).len(), 64);
    }

    #[test]
    fn signed_url_host_validation_checks_https_deezer_cdn_scope() {
        for (url, host) in [
            (
                "https://cdns-content.deezer.com/file.mp3?token=abc",
                "cdns-content.deezer.com",
            ),
            (
                "https://e-cdns-proxy-3.dzcdn.net/mobile/1/key",
                "e-cdns-proxy-3.dzcdn.net",
            ),
            (
                "https://f-cdnt-stream.dzcdn.net/media/file",
                "f-cdnt-stream.dzcdn.net",
            ),
        ] {
            let good = SignedSource {
                url: Zeroizing::new(url.to_string()),
            };
            assert_eq!(good.validate().expect("host"), host.to_string());
        }
        for url in [
            "https://example.test/file.mp3?token=abc",
            "http://e-cdns-proxy-3.dzcdn.net/mobile/1/key",
            "https://dzcdn.net@evil.test/file.mp3",
        ] {
            let bad = SignedSource {
                url: Zeroizing::new(url.to_string()),
            };
            assert!(bad.validate().is_err(), "url={url}");
        }
        let bad = SignedSource {
            url: Zeroizing::new("https://user:pass@e-cdns-proxy-3.dzcdn.net/file.mp3".to_string()),
        };
        let rejection = bad.inspect().expect_err("userinfo rejected");
        assert_eq!(rejection.host, "e-cdns-proxy-3.dzcdn.net");
        assert_eq!(rejection.reason, "userinfo");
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
