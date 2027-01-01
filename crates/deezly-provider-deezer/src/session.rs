//! In-memory Deezer session, cookie replay, and user-data parsing.
//!
//! The ARL and gateway session cookies are zeroized on drop where the type
//! allows and never printed. No session value is written to disk, logs, or
//! error text.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal session types in a private module; pub would trip unreachable_pub"
)]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};

use deezly_domain::credential::{CredentialKey, CredentialKind, SecretBytes};
use deezly_domain::error::ProviderError;
use deezly_domain::ids::ProviderId;
use reqwest::header::{HeaderMap, HeaderValue, SET_COOKIE};
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::error::DeezerError;
use crate::{PROVIDER_ID, QUALITY_FLAC, QUALITY_MP3_128, QUALITY_MP3_320};

const MAX_CREDENTIAL_LEN: usize = 512;
const MAX_SESSION_COOKIES: usize = 12;
const MAX_COOKIE_NAME: usize = 32;
const MAX_COOKIE_VALUE: usize = 256;
const MAX_COOKIE_HEADER: usize = 4096;
const MAX_LICENSE_TOKEN_LEN: usize = 8192;

/// Streaming entitlement derived from the account's `OPTIONS` object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeezerEntitlement {
    /// Standard quality (MP3 128 kb/s) is allowed by the subscription.
    pub web_streaming: bool,
    /// Better quality (MP3 320 kb/s) is allowed by the subscription.
    pub web_hq: bool,
    /// High Fidelity (FLAC) is allowed by the subscription.
    pub web_lossless: bool,
}

impl DeezerEntitlement {
    /// Returns true when at least one streaming tier is entitled.
    #[must_use]
    pub const fn has_streaming(self) -> bool {
        self.web_streaming || self.web_hq || self.web_lossless
    }

    /// Returns the entitled quality identifiers in declaration order.
    #[must_use]
    pub fn quality_ids(self) -> Vec<&'static str> {
        let mut ids = Vec::with_capacity(3);
        if self.web_streaming {
            ids.push(QUALITY_MP3_128);
        }
        if self.web_hq {
            ids.push(QUALITY_MP3_320);
        }
        if self.web_lossless {
            ids.push(QUALITY_FLAC);
        }
        ids
    }

    /// True when the subscription is entitled to the given quality identifier.
    #[must_use]
    pub fn is_entitled(self, quality_id: &str) -> bool {
        match quality_id {
            QUALITY_MP3_128 => self.web_streaming,
            QUALITY_MP3_320 => self.web_hq,
            QUALITY_FLAC => self.web_lossless,
            _ => false,
        }
    }

    /// Highest quality entitled to the subscription, if any.
    #[must_use]
    pub const fn highest_quality(self) -> Option<&'static str> {
        if self.web_lossless {
            Some(QUALITY_FLAC)
        } else if self.web_hq {
            Some(QUALITY_MP3_320)
        } else if self.web_streaming {
            Some(QUALITY_MP3_128)
        } else {
            None
        }
    }
}

/// Cookie jar kept in memory only and replayed on gateway calls.
pub(crate) struct SessionCookies {
    pairs: BTreeMap<String, Zeroizing<String>>,
}

impl SessionCookies {
    pub(crate) const fn new() -> Self {
        Self {
            pairs: BTreeMap::new(),
        }
    }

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
            .insert(name.to_owned(), Zeroizing::new(value.to_owned()));
    }

    pub(crate) fn store_set_cookie(&mut self, header: &str) {
        if let Some((name, rest)) = header.split_once('=') {
            let value = rest.split(';').next().unwrap_or("").trim();
            self.set(name, value);
        }
    }

    pub(crate) fn apply_headers(&mut self, headers: &HeaderMap) {
        for value in headers.get_all(SET_COOKIE) {
            if let Ok(text) = value.to_str() {
                self.store_set_cookie(text);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.pairs.keys().any(|key| key.eq_ignore_ascii_case(name))
    }

    pub(crate) const fn len(&self) -> usize {
        self.pairs.len()
    }

    fn duplicate(&self) -> Self {
        let mut pairs = BTreeMap::new();
        for (name, value) in &self.pairs {
            pairs.insert(name.clone(), Zeroizing::new(value.as_str().to_owned()));
        }
        Self { pairs }
    }

    pub(crate) fn header(&self, arl: &str) -> Zeroizing<String> {
        let mut header = Zeroizing::new(String::new());
        header.push_str("arl=");
        header.push_str(arl);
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

/// Parsed authenticated user data (sanitised fields only).
pub(crate) struct ParsedUserData {
    pub(crate) user_id: i64,
    pub(crate) loved_tracks_id: Option<i64>,
    pub(crate) display_name: String,
    pub(crate) api_token: Option<Zeroizing<String>>,
    pub(crate) license_token: Option<SecretBytes>,
    pub(crate) entitlement: DeezerEntitlement,
    pub(crate) offer_paid: bool,
}

/// In-memory authenticated session. Never formatted or logged.
pub(crate) struct Session {
    pub(crate) arl: Zeroizing<String>,
    pub(crate) api_token: Zeroizing<String>,
    pub(crate) cookies: SessionCookies,
    pub(crate) user_id: i64,
    pub(crate) loved_tracks_id: Option<i64>,
    pub(crate) display_name: String,
    pub(crate) entitlement: DeezerEntitlement,
    pub(crate) license_token: Option<SecretBytes>,
    pub(crate) master_key: Option<SecretBytes>,
}

impl Session {
    /// Validates a raw credential and builds an empty session shell.
    pub(crate) fn new(credential: &str) -> Result<Self, ProviderError> {
        let trimmed = credential.trim();
        let valid = !trimmed.is_empty()
            && trimmed.len() <= MAX_CREDENTIAL_LEN
            && trimmed.chars().all(|character| {
                character.is_ascii_graphic() && !matches!(character, ';' | '\\' | '"')
            });
        if !valid {
            return Err(DeezerError::InvalidCredential.into_auth());
        }
        Ok(Self {
            arl: Zeroizing::new(trimmed.to_owned()),
            api_token: Zeroizing::new(String::new()),
            cookies: SessionCookies::new(),
            user_id: 0,
            loved_tracks_id: None,
            display_name: String::new(),
            entitlement: DeezerEntitlement::default(),
            license_token: None,
            master_key: None,
        })
    }

    /// Builds the gateway Cookie header from the ARL and in-memory session
    /// cookies.
    pub(crate) fn cookie_header(&self) -> Result<HeaderValue, ProviderError> {
        let header = self.cookies.header(self.arl.as_str());
        HeaderValue::from_str(header.as_str())
            .map_err(|_| DeezerError::InvalidCredential.into_auth())
    }

    /// Applies the cookies and session id from a gateway response.
    pub(crate) fn apply_response_cookies(&mut self, headers: &HeaderMap, value: &Value) {
        self.cookies.apply_headers(headers);
        if let Some(session_id) = session_id_from_value(value) {
            self.cookies.set("sid", session_id);
        }
    }

    /// Applies parsed user data after a successful session open.
    pub(crate) fn apply_user_data(&mut self, parsed: &ParsedUserData) {
        self.user_id = parsed.user_id;
        self.loved_tracks_id = parsed.loved_tracks_id;
        parsed.display_name.clone_into(&mut self.display_name);
        if let Some(token) = &parsed.api_token {
            self.api_token.clone_from(token);
        }
        self.license_token = parsed
            .license_token
            .as_ref()
            .map(|token| SecretBytes::new(token.expose().to_vec()));
        self.entitlement = parsed.entitlement;
    }

    /// Returns the token used in the gateway `api_token` query parameter.
    pub(crate) fn gateway_token(&self) -> &str {
        gateway_token(self.api_token.as_str())
    }

    /// Clones the minimal gateway credentials for one detached background
    /// call, so the shared session mutex is never held across network I/O.
    pub(crate) fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            arl: Zeroizing::new(self.arl.as_str().to_owned()),
            api_token: Zeroizing::new(self.api_token.as_str().to_owned()),
            cookies: self.cookies.duplicate(),
        }
    }
}

/// Minimal in-memory gateway credential snapshot for a detached listen report.
pub(crate) struct SessionSnapshot {
    arl: Zeroizing<String>,
    api_token: Zeroizing<String>,
    cookies: SessionCookies,
}

/// Gateway credential methods shared by the live session and its snapshot.
pub(crate) trait GatewayAuth {
    fn gateway_token(&self) -> &str;
    fn cookie_header(&self) -> Result<HeaderValue, ProviderError>;
    fn apply_response_cookies(&mut self, headers: &HeaderMap, value: &Value);
}

impl GatewayAuth for Session {
    fn gateway_token(&self) -> &str {
        Self::gateway_token(self)
    }

    fn cookie_header(&self) -> Result<HeaderValue, ProviderError> {
        Self::cookie_header(self)
    }

    fn apply_response_cookies(&mut self, headers: &HeaderMap, value: &Value) {
        Self::apply_response_cookies(self, headers, value);
    }
}

impl GatewayAuth for SessionSnapshot {
    fn gateway_token(&self) -> &str {
        gateway_token(self.api_token.as_str())
    }

    fn cookie_header(&self) -> Result<HeaderValue, ProviderError> {
        let header = self.cookies.header(self.arl.as_str());
        HeaderValue::from_str(header.as_str())
            .map_err(|_| DeezerError::InvalidCredential.into_auth())
    }

    fn apply_response_cookies(&mut self, headers: &HeaderMap, value: &Value) {
        self.cookies.apply_headers(headers);
        if let Some(session_id) = session_id_from_value(value) {
            self.cookies.set("sid", session_id);
        }
    }
}

const fn gateway_token(api_token: &str) -> &str {
    if api_token.is_empty() {
        "null"
    } else {
        api_token
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Session")
            .field("user_id_present", &(self.user_id > 0))
            .field("session_cookie_count", &self.cookies.len())
            .field("api_token_present", &!self.api_token.is_empty())
            .field("license_token_present", &self.license_token.is_some())
            .field("master_key_present", &self.master_key.is_some())
            .finish_non_exhaustive()
    }
}

/// Session and entitlement shared with background listen reports.
pub(crate) struct SessionState {
    session: Mutex<Option<Session>>,
    entitlement: RwLock<Option<DeezerEntitlement>>,
    epoch: AtomicU64,
}

impl SessionState {
    pub(crate) fn new() -> Self {
        Self {
            session: Mutex::new(None),
            entitlement: RwLock::new(None),
            epoch: AtomicU64::new(0),
        }
    }

    pub(crate) async fn lock(
        &self,
        cancel: &CancellationToken,
    ) -> Result<MutexGuard<'_, Option<Session>>, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled());
        }
        tokio::select! {
            guard = self.session.lock() => Ok(guard),
            () = cancel.cancelled() => Err(ProviderError::cancelled()),
        }
    }

    /// Takes a minimal credential snapshot and its session epoch without
    /// holding the session mutex across a background network call.
    pub(crate) async fn snapshot(&self) -> Option<(SessionSnapshot, u64)> {
        let guard = self.session.lock().await;
        let snapshot = guard.as_ref().map(|session| {
            let epoch = self.epoch.load(Ordering::SeqCst);
            (session.snapshot(), epoch)
        });
        drop(guard);
        snapshot
    }

    pub(crate) async fn clear(&self) {
        let mut guard = self.session.lock().await;
        *guard = None;
        drop(guard);
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.store_entitlement(None);
    }

    /// Clears the session only if it is still the one captured at `epoch`.
    pub(crate) async fn clear_if_epoch(&self, epoch: u64) {
        let mut guard = self.session.lock().await;
        let matched = self.epoch.load(Ordering::SeqCst) == epoch;
        if matched {
            *guard = None;
        }
        drop(guard);
        if matched {
            self.epoch.fetch_add(1, Ordering::SeqCst);
            self.store_entitlement(None);
        }
    }

    pub(crate) fn store_entitlement(&self, value: Option<DeezerEntitlement>) {
        match self.entitlement.write() {
            Ok(mut guard) => *guard = value,
            Err(poisoned) => *poisoned.into_inner() = value,
        }
    }

    pub(crate) fn entitlement(&self) -> Option<DeezerEntitlement> {
        match self.entitlement.read() {
            Ok(guard) => *guard,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }
}

/// Returns the credential key of the Deezer session cookie.
#[must_use]
pub(crate) fn credential_key() -> CredentialKey {
    CredentialKey::new(ProviderId::new(PROVIDER_ID), CredentialKind::SessionCookie)
}

fn session_id_from_value(value: &Value) -> Option<&str> {
    value
        .pointer("/results/SESSION_ID")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|session| !session.is_empty())
}

/// Extracts a positive integer from a JSON number or numeric string.
pub(crate) fn value_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|value| i64::try_from(value).ok())),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Extracts a JSON boolean, 0/1, or textual flag.
pub(crate) fn value_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => number.as_i64().map(|number| number != 0),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Parses authenticated user data; returns `None` for an anonymous session.
pub(crate) fn parse_user_data(value: &Value) -> Option<ParsedUserData> {
    let results = value.get("results")?;
    let user = results.get("USER")?;
    let user_id = user
        .get("USER_ID")
        .and_then(value_i64)
        .filter(|id| *id > 0)?;
    let options = user.get("OPTIONS");
    let bool_option = |name: &str| {
        options
            .and_then(|options| options.get(name))
            .and_then(value_bool)
            .unwrap_or(false)
    };
    let entitlement = DeezerEntitlement {
        web_streaming: bool_option("web_streaming"),
        web_hq: bool_option("web_hq"),
        web_lossless: bool_option("web_lossless"),
    };
    let offer = results
        .get("OFFER_NAME")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|offer| !offer.is_empty());
    let offer_paid = offer.is_some_and(|offer| {
        let lower = offer.to_ascii_lowercase();
        !lower.contains("free") && !lower.contains("ads")
    });
    let loved_tracks_id = user
        .get("LOVEDTRACKS_ID")
        .and_then(value_i64)
        .filter(|id| *id > 0);
    let api_token = results
        .get("checkForm")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(|token| Zeroizing::new(token.to_owned()));
    let license_token = options
        .and_then(|options| options.get("license_token"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| {
            !token.is_empty()
                && token.len() <= MAX_LICENSE_TOKEN_LEN
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_graphic() && byte != b'\\')
        })
        .map(|token| SecretBytes::new(token.as_bytes().to_vec()));
    Some(ParsedUserData {
        user_id,
        loved_tracks_id,
        display_name: display_name(user, user_id),
        api_token,
        license_token,
        entitlement,
        offer_paid,
    })
}

fn display_name(user: &Value, user_id: i64) -> String {
    let candidates = ["BLOG_NAME", "USERNAME"];
    for field in candidates {
        if let Some(name) = user
            .get(field)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            return name.to_owned();
        }
    }
    let first = user
        .get("FIRSTNAME")
        .and_then(Value::as_str)
        .map_or("", str::trim);
    let last = user
        .get("LASTNAME")
        .and_then(Value::as_str)
        .map_or("", str::trim);
    let combined = format!("{first} {last}").trim().to_owned();
    if combined.is_empty() {
        format!("Deezer account {user_id}")
    } else {
        combined
    }
}

/// Returns the sanitised error for a gateway envelope; `None` when absent.
pub(crate) fn envelope_error(value: &Value) -> Option<(String, &'static str)> {
    let error = value.get("error")?;
    match error {
        Value::Array(items) if items.is_empty() => None,
        Value::Array(items) => items.first().map(error_parts),
        Value::Object(map) if map.is_empty() => None,
        Value::Object(map) if map.contains_key("code") || map.contains_key("message") => {
            Some(error_parts(error))
        }
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(("text".to_owned(), message_kind(text))),
        _ => None,
    }
}

fn error_parts(value: &Value) -> (String, &'static str) {
    let code = value
        .get("code")
        .map_or_else(|| "unknown".to_owned(), short_code);
    let kind = value
        .get("message")
        .and_then(Value::as_str)
        .map_or("other", message_kind);
    (code, kind)
}

pub(crate) fn short_code(value: &Value) -> String {
    let raw = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        _ => return "unknown".to_owned(),
    };
    let cleaned: String = raw
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        .take(24)
        .collect();
    if cleaned.is_empty() {
        "unknown".to_owned()
    } else {
        cleaned
    }
}

pub(crate) fn message_kind(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("license") {
        "license"
    } else if lower.contains("format") || lower.contains("quality") {
        "format"
    } else if lower.contains("country") || lower.contains("geo") {
        "country"
    } else if lower.contains("rights") || lower.contains("copyright") {
        "rights"
    } else if lower.contains("token") {
        "token"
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
    }
}

/// Returns true when a gateway error means the session is missing or expired.
pub(crate) fn is_auth_error(code: &str, kind: &str) -> bool {
    code == "4" || kind == "auth"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn paid_user_data() -> Value {
        json!({
            "results": {
                "SESSION_ID": "synthetic-session-value",
                "checkForm": "synthetic-check-form",
                "OFFER_NAME": "Premium",
                "USER": {
                    "USER_ID": 4242,
                    "BLOG_NAME": "Synthetic Listener",
                    "LOVEDTRACKS_ID": 777,
                    "OPTIONS": {
                        "web_streaming": true,
                        "web_hq": true,
                        "web_lossless": true,
                        "license_token": "synthetic-license-token"
                    }
                }
            }
        })
    }

    #[test]
    fn cookie_jar_replays_cookies_without_replacing_arl() {
        let mut jar = SessionCookies::new();
        jar.store_set_cookie("sid=synthetic-session-value; Path=/; HttpOnly; Secure");
        jar.store_set_cookie("arl=synthetic-other-arl; Path=/");
        jar.store_set_cookie("dzr_uniq_id=synthetic-device; Path=/");
        assert_eq!(jar.len(), 2);
        assert!(jar.contains("sid"));
        assert!(!jar.contains("arl"));
        let header = jar.header("synthetic-arl-value");
        assert_eq!(
            header.as_str(),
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
    fn credential_length_is_bounded() {
        assert!(Session::new(&"a".repeat(MAX_CREDENTIAL_LEN)).is_ok());
        let error =
            Session::new(&"a".repeat(MAX_CREDENTIAL_LEN + 1)).expect_err("overlong credential");
        assert_eq!(
            error.kind(),
            deezly_domain::error::ProviderErrorKind::AuthExpired
        );
    }

    #[test]
    fn session_debug_never_prints_secrets() {
        let mut session = Session::new("synthetic-arl-value").expect("session");
        session.apply_user_data(&parse_user_data(&paid_user_data()).expect("user data"));
        let debug = format!("{session:?}");
        assert!(!debug.contains("synthetic-arl-value"));
        assert!(!debug.contains("synthetic-check-form"));
        assert!(!debug.contains("synthetic-license-token"));
        assert!(session.license_token.is_some());
        let parsed = parse_user_data(&paid_user_data()).expect("user data");
        assert!(parsed.entitlement.is_entitled(QUALITY_FLAC));
        assert_eq!(parsed.entitlement.highest_quality(), Some(QUALITY_FLAC));
        assert!(!DeezerEntitlement::default().has_streaming());
        assert_eq!(DeezerEntitlement::default().highest_quality(), None);
        assert!(!debug.contains("synthetic-session-value"));
        assert!(debug.contains("api_token_present: true"));
    }

    #[test]
    fn user_data_parser_extracts_paid_entitlement_and_anonymous_signal() {
        let parsed = parse_user_data(&paid_user_data()).expect("parsed");
        assert_eq!(parsed.user_id, 4242);
        assert_eq!(parsed.loved_tracks_id, Some(777));
        assert_eq!(parsed.display_name, "Synthetic Listener");
        assert!(parsed.offer_paid);
        assert_eq!(
            parsed.entitlement.quality_ids(),
            vec![QUALITY_MP3_128, QUALITY_MP3_320, QUALITY_FLAC]
        );
        let anonymous = json!({"results": {"USER": {"USER_ID": 0}}});
        assert!(parse_user_data(&anonymous).is_none());
        let free = json!({
            "results": {
                "OFFER_NAME": "Free",
                "USER": {"USER_ID": 1, "OPTIONS": {"web_streaming": true}}
            }
        });
        assert!(!parse_user_data(&free).expect("free data").offer_paid);
    }

    #[test]
    fn envelope_errors_are_classified_without_raw_messages() {
        assert!(envelope_error(&json!({"error": []})).is_none());
        let (code, kind) = envelope_error(&json!({
            "error": {"code": 4, "message": "You need to be authenticated"}
        }))
        .expect("error");
        assert_eq!(code, "4");
        assert!(is_auth_error(&code, kind));
        let (code, kind) = envelope_error(&json!({
            "error": [{"code": "VALID_TOKEN_REQUIRED", "message": "License token is invalid"}]
        }))
        .expect("error");
        assert_eq!(code, "VALID_TOKEN_REQUIRED");
        assert_eq!(kind, "license");
        assert!(!is_auth_error(&code, kind));
    }
}
