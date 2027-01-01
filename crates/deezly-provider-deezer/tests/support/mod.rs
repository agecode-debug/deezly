//! Synthetic httpmock harness for Deezer playback and contract tests.
//!
//! All keys, tokens, cookies, stream bytes and URLs are synthetic and built at
//! runtime; no real Deezer endpoint, account or key material is used.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::redundant_pub_crate,
    clippy::needless_pass_by_value,
    clippy::significant_drop_tightening,
    clippy::missing_const_for_fn,
    clippy::redundant_closure_for_method_calls,
    dead_code,
    reason = "integration test support helpers share fixtures across test files"
)]

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use blowfish::Blowfish;
use cbc::Encryptor;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::ids::ProviderId;
use deezly_provider_deezer::{DeezerConfig, DeezerProvider, QUALITY_FLAC};
use httpmock::prelude::*;
use md5::{Digest, Md5};
use serde_json::{Value, json};
use sha2::Sha256;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;

pub(crate) const ARL: &str = "synthetic-arl-value";
pub(crate) const API_TOKEN: &str = "synthetic-check-form";
pub(crate) const SESSION_ID: &str = "synthetic-sid";
pub(crate) const SYNTHETIC_LICENSE: &str = "synthetic-license-token";
pub(crate) const SYNTHETIC_TRACK_TOKEN: &str = "synthetic-track-token";
pub(crate) const SYNTHETIC_MEDIA_SIGNATURE: &str = "synthetic-media-signature";
pub(crate) const TRACK_ID: i64 = 3_135_556;
pub(crate) const TRACK_ID_STR: &str = "3135556";
pub(crate) const BLOCK_SIZE: usize = 2048;
pub(crate) const LISTEN_THRESHOLD_READ: usize = 64 * 1024 + 2048;

#[derive(Default)]
pub(crate) struct MemoryStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryStore {
    pub(crate) fn store_credential(&self, value: &[u8]) {
        let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
        self.store(&key, &SecretBytes::new(value.to_vec()))
            .expect("store synthetic credential");
    }

    pub(crate) fn has_credential(&self) -> bool {
        let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
        self.entries
            .lock()
            .expect("store lock")
            .contains_key(&key.account())
    }
}

impl CredentialStore for MemoryStore {
    fn store(&self, key: &CredentialKey, secret: &SecretBytes) -> Result<(), CredentialError> {
        self.entries
            .lock()
            .expect("store lock")
            .insert(key.account(), secret.expose().to_vec());
        Ok(())
    }

    fn load(&self, key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError> {
        Ok(self
            .entries
            .lock()
            .expect("store lock")
            .get(&key.account())
            .map(|bytes| SecretBytes::new(bytes.clone())))
    }

    fn delete(&self, key: &CredentialKey) -> Result<(), CredentialError> {
        self.entries
            .lock()
            .expect("store lock")
            .remove(&key.account());
        Ok(())
    }

    fn delete_provider(&self, provider: &ProviderId) -> Result<(), CredentialError> {
        let prefix = format!("{}.", provider.as_str());
        self.entries
            .lock()
            .expect("store lock")
            .retain(|key, _| !key.starts_with(&prefix));
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: Vec<(String, String)>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl Seen {
    fn from_request(request: &HttpMockRequest) -> Self {
        Self {
            method: request.method_str().to_owned(),
            path: request.uri().path().to_owned(),
            query: request.query_params(),
            headers: request
                .headers_vec()
                .iter()
                .map(|(name, value)| (name.to_ascii_lowercase(), value.clone()))
                .collect(),
            body: request.body_string(),
        }
    }

    pub(crate) fn query_value(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn json_body(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Synthetic master key with the matcher boundary bytes; interior bytes are
/// derived at runtime from the seed (no literal key-like constant).
pub(crate) fn synthetic_master(seed: &[u8]) -> [u8; 16] {
    let digest = Sha256::digest(seed);
    let mut key = [0u8; 16];
    key.copy_from_slice(&digest[..16]);
    key[0] = 0x67;
    key[1] = 0x34;
    key[14] = 0x61;
    key[15] = 0x31;
    key
}

pub(crate) fn track_key_for(track_id: &str, master: &[u8; 16]) -> [u8; 16] {
    let track_hash = hex(&Md5::digest(track_id.as_bytes()));
    let hash_bytes = track_hash.as_bytes();
    let mut key = [0u8; 16];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = hash_bytes[index] ^ hash_bytes[index + 16] ^ master[index];
    }
    key
}

pub(crate) fn plain_stream(len: usize) -> Vec<u8> {
    (0..len)
        .map(|index| u8::try_from((index * 37 + 11) % 251).expect("mod 251 fits u8"))
        .collect()
}

/// Encrypts every third 2 KiB block (index 0, 3, 6, ...) with Blowfish-CBC,
/// fixed IV, no padding; the trailing partial block is left as-is.
pub(crate) fn encrypt_stream(plain: &[u8], track_key: &[u8; 16]) -> Vec<u8> {
    const IV: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    let mut stored = plain.to_vec();
    let mut block_index = 0usize;
    while (block_index + 1) * BLOCK_SIZE <= stored.len() {
        if block_index % 3 == 0 {
            let start = block_index * BLOCK_SIZE;
            let block = &mut stored[start..start + BLOCK_SIZE];
            let encryptor =
                Encryptor::<Blowfish>::new_from_slices(track_key, &IV).expect("cipher setup");
            encryptor
                .encrypt_padded::<NoPadding>(block, BLOCK_SIZE)
                .expect("synthetic block encryption");
        }
        block_index += 1;
    }
    stored
}

fn encode_js_array(values: &[u8]) -> String {
    let mut out = String::from("[");
    for (index, byte) in values.iter().enumerate() {
        if index > 0 {
            out.push_str("%2C");
        }
        let _ = write!(out, "0x{byte:02x}");
    }
    out.push(']');
    out
}

/// Builds a synthetic web-player bundle whose matcher arrays extract `master`.
pub(crate) fn synthetic_bundle(master: &[u8; 16]) -> String {
    let mut first_half = [0u8; 8];
    let mut second_half = [0u8; 8];
    for index in 0..8 {
        first_half[index] = master[index * 2];
        second_half[index] = master[index * 2 + 1];
    }
    let first_source: Vec<u8> = first_half.iter().rev().copied().collect();
    let second_source: Vec<u8> = second_half.iter().rev().copied().collect();
    format!(
        "window.__unrelated=0x1234%2C;var a={};var b={};",
        encode_js_array(&first_source),
        encode_js_array(&second_source)
    )
}

pub(crate) fn json_ok(value: Value) -> HttpMockResponse {
    json_ok_with_headers(&value, &[])
}

pub(crate) fn json_ok_with_headers(
    value: &Value,
    headers: &[(String, String)],
) -> HttpMockResponse {
    let mut builder = HttpMockResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .body(value.to_string());
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    builder.build()
}

pub(crate) fn status_response(
    status: u16,
    headers: Vec<(String, String)>,
    body: &str,
) -> HttpMockResponse {
    let mut builder = HttpMockResponse::builder().status(status).body(body);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    builder.build()
}

thread_local! {
    static THREAD_LOG_CAPTURE: RefCell<Option<Arc<Mutex<Vec<u8>>>>> = const { RefCell::new(None) };
}

struct ThreadCaptureWriter {
    buffer: Option<Arc<Mutex<Vec<u8>>>>,
}

impl io::Write for ThreadCaptureWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if let Some(capture) = &self.buffer {
            capture
                .lock()
                .expect("capture lock")
                .extend_from_slice(buffer);
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct ThreadCapture;

impl<'a> MakeWriter<'a> for ThreadCapture {
    type Writer = ThreadCaptureWriter;

    fn make_writer(&'a self) -> Self::Writer {
        let buffer = THREAD_LOG_CAPTURE.with(|capture| capture.borrow().clone());
        ThreadCaptureWriter { buffer }
    }
}

fn install_tracing_subscriber() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let filter = tracing_subscriber::filter::Targets::new()
            .with_target("deezly_provider_deezer", tracing::Level::TRACE);
        let layer = tracing_subscriber::fmt::layer()
            .with_writer(ThreadCapture)
            .with_ansi(false)
            .with_filter(filter);
        let subscriber = tracing_subscriber::registry().with(layer);
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

pub(crate) struct LogCapture {
    buffer: Arc<Mutex<Vec<u8>>>,
}

impl LogCapture {
    pub(crate) fn text(&self) -> String {
        String::from_utf8(self.buffer.lock().expect("capture lock").clone())
            .expect("captured logs are UTF-8")
    }
}

impl Drop for LogCapture {
    fn drop(&mut self) {
        THREAD_LOG_CAPTURE.with(|capture| *capture.borrow_mut() = None);
    }
}

pub(crate) fn capture_logs() -> (LogCapture, ()) {
    install_tracing_subscriber();
    let buffer = Arc::new(Mutex::new(Vec::new()));
    THREAD_LOG_CAPTURE.with(|capture| *capture.borrow_mut() = Some(buffer.clone()));
    (LogCapture { buffer }, ())
}

pub(crate) struct GatewayState {
    pub(crate) user_calls: usize,
    pub(crate) offer: &'static str,
    pub(crate) options: (bool, bool, bool),
    pub(crate) license_token: Option<&'static str>,
    pub(crate) song_status: Option<u16>,
    pub(crate) missing_song_token: bool,
    pub(crate) log_listen_status: Option<u16>,
    pub(crate) log_listen_delay: Option<Duration>,
    pub(crate) log_listen_calls: usize,
    pub(crate) log_listen_bodies: Vec<Value>,
    pub(crate) playlists: Vec<Value>,
    pub(crate) favourites: Vec<Value>,
    pub(crate) next_playlist_id: i64,
}

impl Default for GatewayState {
    fn default() -> Self {
        Self {
            user_calls: 0,
            offer: "Premium",
            options: (true, true, true),
            license_token: Some(SYNTHETIC_LICENSE),
            song_status: None,
            missing_song_token: false,
            log_listen_status: None,
            log_listen_delay: None,
            log_listen_calls: 0,
            log_listen_bodies: Vec::new(),
            playlists: Vec::new(),
            favourites: Vec::new(),
            next_playlist_id: 9000,
        }
    }
}

fn playlist_value(id: i64, title: &str, count: i64) -> Value {
    json!({
        "PLAYLIST_ID": id,
        "TITLE": title,
        "DESCRIPTION": "",
        "NB_SONGS": count
    })
}

fn gateway_track_value(id: i64) -> Value {
    json!({
        "SNG_ID": id,
        "SNG_TITLE": format!("Track {id}"),
        "ART_NAME": "Synthetic Artist",
        "ALB_TITLE": "Synthetic Album",
        "DURATION": 120
    })
}

fn user_data_value(state: &GatewayState) -> Value {
    let mut options = json!({
        "web_streaming": state.options.0,
        "web_hq": state.options.1,
        "web_lossless": state.options.2
    });
    if let Some(token) = state.license_token {
        options["license_token"] = json!(token);
    }
    json!({
        "results": {
            "SESSION_ID": SESSION_ID,
            "checkForm": API_TOKEN,
            "OFFER_NAME": state.offer,
            "USER": {
                "USER_ID": 4242,
                "BLOG_NAME": "Synthetic Listener",
                "LOVEDTRACKS_ID": 777,
                "OPTIONS": options
            }
        }
    })
}

fn handle_gateway(state: &Mutex<GatewayState>, seen: &Seen) -> HttpMockResponse {
    let method = seen.query_value("method").unwrap_or_default().to_owned();
    let body = seen.json_body();
    if method == "log.listen" {
        let delay = state.lock().expect("gateway state").log_listen_delay;
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
    }
    let mut guard = state.lock().expect("gateway state");
    match method.as_str() {
        "deezer.getUserData" => {
            guard.user_calls += 1;
            json_ok(user_data_value(&guard))
        }
        "song.getData" => {
            if let Some(status) = guard.song_status {
                return status_response(status, Vec::new(), "{}");
            }
            if guard.missing_song_token {
                return json_ok(json!({"results": {}}));
            }
            json_ok(json!({"results": {"TRACK_TOKEN": SYNTHETIC_TRACK_TOKEN}}))
        }
        "log.listen" => {
            guard.log_listen_calls += 1;
            guard.log_listen_bodies.push(body);
            if let Some(status) = guard.log_listen_status {
                return status_response(status, Vec::new(), "{}");
            }
            json_ok(json!({"results": true}))
        }
        "deezer.pageProfile" => json_ok(json!({
            "results": {"TAB": {"playlists": {"data": guard.playlists.clone()}}}
        })),
        "playlist.getSongs" => json_ok(json!({
            "results": {"data": guard.favourites.clone()}
        })),
        "playlist.create" => {
            let id = guard.next_playlist_id;
            guard.next_playlist_id += 1;
            let title = body["title"].as_str().unwrap_or("Untitled");
            guard.playlists.push(playlist_value(id, title, 0));
            json_ok(json!({"results": id}))
        }
        "playlist.update" => {
            let id = body["PLAYLIST_ID"].as_i64().unwrap_or(0);
            let title = body["title"].as_str().unwrap_or("Untitled");
            for playlist in &mut guard.playlists {
                if playlist["PLAYLIST_ID"].as_i64() == Some(id) {
                    playlist["TITLE"] = json!(title);
                }
            }
            json_ok(json!({"results": true}))
        }
        "playlist.delete" => {
            let id = body["PLAYLIST_ID"].as_i64().unwrap_or(0);
            guard
                .playlists
                .retain(|playlist| playlist["PLAYLIST_ID"].as_i64() != Some(id));
            json_ok(json!({"results": true}))
        }
        "favorite_song.add" => {
            let id = body["SNG_ID"].as_i64().unwrap_or(0);
            if !guard
                .favourites
                .iter()
                .any(|track| track["SNG_ID"].as_i64() == Some(id))
            {
                guard.favourites.push(gateway_track_value(id));
            }
            json_ok(json!({"results": true}))
        }
        "favorite_song.remove" => {
            let id = body["SNG_ID"].as_i64().unwrap_or(0);
            guard
                .favourites
                .retain(|track| track["SNG_ID"].as_i64() != Some(id));
            json_ok(json!({"results": true}))
        }
        _ => json_ok(json!({"error": {"code": "UNKNOWN_METHOD", "message": "unknown"}})),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PublicFault {
    Timeout,
    RateLimit,
    AuthExpired,
    InvalidJson,
}

#[derive(Default)]
pub(crate) struct PublicState {
    pub(crate) fault: Option<PublicFault>,
    pub(crate) search_calls: usize,
}

fn public_track_value(id: i64) -> Value {
    json!({
        "id": id,
        "title": format!("Public Track {id}"),
        "artist": {"name": "Public Artist", "id": 8},
        "album": {"title": "Public Album", "id": 7},
        "duration": 180
    })
}

fn normal_search(seen: &Seen) -> HttpMockResponse {
    let query = seen.query_value("q").unwrap_or_default();
    if query.trim().is_empty() || query == deezly_provider_contract::EMPTY_QUERY {
        return json_ok(json!({"data": [], "total": 0}));
    }
    json_ok(json!({
        "data": [public_track_value(TRACK_ID)],
        "total": 1
    }))
}

fn handle_public(state: &Mutex<PublicState>, seen: &Seen) -> HttpMockResponse {
    match seen.path.as_str() {
        "/search" => {
            let fault = state.lock().expect("public state").fault;
            match fault {
                Some(PublicFault::Timeout) => {
                    std::thread::sleep(Duration::from_millis(500));
                    normal_search(seen)
                }
                Some(PublicFault::RateLimit) => {
                    let mut guard = state.lock().expect("public state");
                    guard.search_calls += 1;
                    let call = guard.search_calls;
                    if call <= 2 {
                        status_response(429, vec![("retry-after".to_owned(), "0".to_owned())], "")
                    } else {
                        status_response(429, vec![("retry-after".to_owned(), "17".to_owned())], "")
                    }
                }
                Some(PublicFault::AuthExpired) => status_response(401, Vec::new(), "{}"),
                Some(PublicFault::InvalidJson) => status_response(
                    200,
                    vec![("content-type".to_owned(), "application/json".to_owned())],
                    "{not json",
                ),
                None => normal_search(seen),
            }
        }
        "/artist/8" => json_ok(json!({"id": 8, "name": "Synthetic Artist"})),
        "/album/7" => json_ok(json!({
            "id": 7,
            "title": "Synthetic Album",
            "artist": {"name": "Synthetic Artist"},
            "release_date": "2024-05-01",
            "nb_tracks": 10
        })),
        "/track/3135556" => json_ok(json!({
            "id": TRACK_ID,
            "title": "Synthetic Track",
            "artist": {"name": "Synthetic Artist"},
            "album": {"title": "Synthetic Album"},
            "duration": 245
        })),
        "/playlist/9" => json_ok(json!({
            "id": 9,
            "title": "Synthetic Playlist",
            "description": "Synthetic description",
            "nb_tracks": 2
        })),
        "/playlist/9/tracks" => json_ok(json!({
            "data": [public_track_value(100), public_track_value(101)],
            "total": 2
        })),
        _ => status_response(404, Vec::new(), "{}"),
    }
}

#[derive(Default)]
pub(crate) struct AssetsState {
    pub(crate) explore_html: String,
    pub(crate) bundle: String,
    pub(crate) explore_status: Option<u16>,
    pub(crate) bundle_status: Option<u16>,
}

fn handle_assets(state: &Mutex<AssetsState>, seen: &Seen) -> HttpMockResponse {
    let guard = state.lock().expect("assets state");
    match seen.path.as_str() {
        "/explore/" => {
            if let Some(status) = guard.explore_status {
                return status_response(status, Vec::new(), "");
            }
            status_response(
                200,
                vec![("content-type".to_owned(), "text/html".to_owned())],
                &guard.explore_html,
            )
        }
        "/app-web.synthetic.js" => {
            if let Some(status) = guard.bundle_status {
                return status_response(status, Vec::new(), "");
            }
            status_response(
                200,
                vec![("content-type".to_owned(), "text/javascript".to_owned())],
                &guard.bundle,
            )
        }
        _ => status_response(404, Vec::new(), ""),
    }
}

#[derive(Default)]
pub(crate) struct MediaState {
    pub(crate) generation: u64,
    pub(crate) refuse: bool,
    pub(crate) format_override: Option<&'static str>,
    pub(crate) status: Option<u16>,
    pub(crate) bad_source: bool,
}

fn handle_media(state: &Mutex<MediaState>, cdn_base: &str, seen: &Seen) -> HttpMockResponse {
    let body = seen.json_body();
    let mut guard = state.lock().expect("media state");
    if let Some(status) = guard.status {
        return status_response(status, Vec::new(), "{}");
    }
    if guard.refuse {
        return json_ok(json!({
            "errors": [{"code": "DATA_ERROR", "message": "synthetic-secret raw message license refused"}]
        }));
    }
    let requested = body
        .pointer("/media/0/formats/0/format")
        .and_then(Value::as_str)
        .unwrap_or(QUALITY_FLAC);
    let grant_format = guard.format_override.unwrap_or(requested);
    guard.generation += 1;
    let generation = guard.generation;
    let source_url = if guard.bad_source {
        format!("https://evil.test/media/{generation}?sig={SYNTHETIC_MEDIA_SIGNATURE}")
    } else {
        format!("{cdn_base}/media/{generation}?sig={SYNTHETIC_MEDIA_SIGNATURE}")
    };
    json_ok(json!({
        "data": [{
            "media": [{
                "media_type": "FULL",
                "type": "FULL",
                "format": grant_format,
                "cipher": {"type": "BF_CBC_STRIPE", "format": grant_format},
                "nbf": 0,
                "exp": 4_102_444_800_i64,
                "sources": [{"url": source_url}]
            }]
        }]
    }))
}

pub(crate) struct CdnState {
    pub(crate) stream: Vec<u8>,
    pub(crate) total_override: AtomicU64,
    pub(crate) active: AtomicUsize,
    pub(crate) max_active: AtomicUsize,
    pub(crate) reject_data: Mutex<VecDeque<u16>>,
    pub(crate) malformed_content_range: AtomicBool,
    pub(crate) truncate_data: AtomicBool,
    pub(crate) ignore_range: AtomicBool,
    pub(crate) delay_data: Mutex<Option<Duration>>,
}

impl CdnState {
    fn new(stream: Vec<u8>) -> Self {
        Self {
            stream,
            total_override: AtomicU64::new(0),
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            reject_data: Mutex::new(VecDeque::new()),
            malformed_content_range: AtomicBool::new(false),
            truncate_data: AtomicBool::new(false),
            ignore_range: AtomicBool::new(false),
            delay_data: Mutex::new(None),
        }
    }
}

fn parse_range_header(value: &str) -> Option<(u64, u64)> {
    let rest = value.trim().strip_prefix("bytes=")?;
    let (start, end) = rest.split_once('-')?;
    let start = start.parse().ok()?;
    let end = end.parse().ok()?;
    if end < start {
        return None;
    }
    Some((start, end))
}

fn handle_cdn(state: &CdnState, seen: &Seen) -> HttpMockResponse {
    let Some((start, end)) = seen.header("range").and_then(parse_range_header) else {
        return status_response(400, Vec::new(), "");
    };
    let is_probe = start == 0 && end == 0;
    let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.max_active.fetch_max(active, Ordering::SeqCst);
    let response = build_cdn_response(state, start, end, is_probe);
    state.active.fetch_sub(1, Ordering::SeqCst);
    response
}

fn build_cdn_response(state: &CdnState, start: u64, end: u64, is_probe: bool) -> HttpMockResponse {
    if !is_probe {
        let delay = *state.delay_data.lock().expect("delay lock");
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
        let rejected = state.reject_data.lock().expect("reject lock").pop_front();
        if let Some(status) = rejected {
            return status_response(status, Vec::new(), "");
        }
    }
    if state.malformed_content_range.load(Ordering::SeqCst) {
        return status_response(
            206,
            vec![("content-range".to_owned(), "bytes 0-0/0".to_owned())],
            "",
        );
    }
    if state.ignore_range.load(Ordering::SeqCst) {
        return status_response(200, Vec::new(), "");
    }
    let total = state.stream.len() as u64;
    if end >= total {
        return status_response(416, Vec::new(), "");
    }
    let start_usize = usize::try_from(start).expect("range start");
    let end_usize = usize::try_from(end).expect("range end");
    let expected_len = end_usize - start_usize + 1;
    let mut body = state.stream[start_usize..=end_usize].to_vec();
    if !is_probe && state.truncate_data.load(Ordering::SeqCst) && body.len() > 1 {
        body.pop();
    }
    let reported_total = match state.total_override.load(Ordering::SeqCst) {
        0 => total,
        override_total => override_total,
    };
    let mut builder = HttpMockResponse::builder().status(206).header(
        "content-range",
        format!("bytes {start}-{end}/{reported_total}"),
    );
    if expected_len > 0 {
        let body = if body.is_empty() && expected_len == 1 {
            vec![state.stream[start_usize]]
        } else {
            body
        };
        builder = builder.body(body);
    }
    builder.build()
}

pub(crate) struct EnvOptions {
    pub(crate) stream_len: usize,
    pub(crate) credential: bool,
    pub(crate) connect_timeout: Duration,
    pub(crate) request_timeout: Duration,
}

impl Default for EnvOptions {
    fn default() -> Self {
        Self {
            stream_len: 3 * BLOCK_SIZE + 100,
            credential: true,
            connect_timeout: Duration::from_millis(300),
            request_timeout: Duration::from_secs(5),
        }
    }
}

pub(crate) struct ServerGuard {
    _servers: Vec<MockServer>,
}

pub(crate) struct Harness {
    servers: Vec<MockServer>,
    pub(crate) provider: DeezerProvider,
    pub(crate) store: Arc<MemoryStore>,
    pub(crate) gateway_state: Arc<Mutex<GatewayState>>,
    pub(crate) public_state: Arc<Mutex<PublicState>>,
    pub(crate) media_state: Arc<Mutex<MediaState>>,
    pub(crate) cdn_state: Arc<CdnState>,
    pub(crate) assets_state: Arc<Mutex<AssetsState>>,
    pub(crate) seen_gateway: Arc<Mutex<Vec<Seen>>>,
    pub(crate) seen_public: Arc<Mutex<Vec<Seen>>>,
    pub(crate) seen_media: Arc<Mutex<Vec<Seen>>>,
    pub(crate) seen_cdn: Arc<Mutex<Vec<Seen>>>,
    pub(crate) seen_assets: Arc<Mutex<Vec<Seen>>>,
    pub(crate) master: [u8; 16],
    pub(crate) plain: Vec<u8>,
    pub(crate) track_key: [u8; 16],
    pub(crate) cdn_base: String,
    pub(crate) assets_base: String,
}

impl Harness {
    pub(crate) fn new(options: EnvOptions) -> Self {
        let server = MockServer::start();
        let base = server.base_url();
        let master = synthetic_master(b"deezly playback synthetic fixture seed");
        let track_key = track_key_for(TRACK_ID_STR, &master);
        let plain = plain_stream(options.stream_len);
        let encrypted = encrypt_stream(&plain, &track_key);
        let cdn_state = Arc::new(CdnState::new(encrypted));
        let gateway_state = Arc::new(Mutex::new(GatewayState::default()));
        let public_state = Arc::new(Mutex::new(PublicState::default()));
        let media_state = Arc::new(Mutex::new(MediaState::default()));
        let assets_state = Arc::new(Mutex::new(AssetsState {
            explore_html: format!(
                "<html><script src=\"{base}/app-web.synthetic.js\"></script></html>"
            ),
            bundle: synthetic_bundle(&master),
            explore_status: None,
            bundle_status: None,
        }));
        let seen_gateway = Arc::new(Mutex::new(Vec::new()));
        let seen_public = Arc::new(Mutex::new(Vec::new()));
        let seen_media = Arc::new(Mutex::new(Vec::new()));
        let seen_cdn = Arc::new(Mutex::new(Vec::new()));
        let seen_assets = Arc::new(Mutex::new(Vec::new()));
        let router = Arc::new(Router {
            base: base.clone(),
            gateway_state: gateway_state.clone(),
            public_state: public_state.clone(),
            media_state: media_state.clone(),
            cdn_state: cdn_state.clone(),
            assets_state: assets_state.clone(),
            seen_gateway: seen_gateway.clone(),
            seen_public: seen_public.clone(),
            seen_media: seen_media.clone(),
            seen_cdn: seen_cdn.clone(),
            seen_assets: seen_assets.clone(),
        });
        let get_router = router.clone();
        server.mock(|when, then| {
            when.method(GET);
            then.respond_with(move |request| get_router.handle(request));
        });
        let post_router = router;
        server.mock(|when, then| {
            when.method(POST);
            then.respond_with(move |request| post_router.handle(request));
        });

        let fingerprint = sha256_hex(&master);
        let config = DeezerConfig::new(
            &format!("{base}/ajax/gw-light.php"),
            &base,
            &format!("{base}/v1/get_url"),
        )
        .expect("loopback config")
        .with_web_player_url(&format!("{base}/explore/"))
        .expect("loopback web player")
        .with_expected_key_fingerprint(&fingerprint)
        .expect("loopback fingerprint")
        .with_timeouts(options.connect_timeout, options.request_timeout);
        let store = Arc::new(MemoryStore::default());
        if options.credential {
            store.store_credential(ARL.as_bytes());
        }
        let credentials: Arc<dyn CredentialStore> = store.clone();
        let provider = DeezerProvider::new(config, credentials).expect("provider");

        Self {
            servers: vec![server],
            provider,
            store,
            gateway_state,
            public_state,
            media_state,
            cdn_state,
            assets_state,
            seen_gateway,
            seen_public,
            seen_media,
            seen_cdn,
            seen_assets,
            master,
            plain,
            track_key,
            cdn_base: base.clone(),
            assets_base: base,
        }
    }

    pub(crate) fn split(self) -> (DeezerProvider, ServerGuard) {
        (
            self.provider,
            ServerGuard {
                _servers: self.servers,
            },
        )
    }

    pub(crate) fn gateway_requests(&self) -> Vec<Seen> {
        self.seen_gateway.lock().expect("gateway log").clone()
    }

    pub(crate) fn medium_requests(&self) -> Vec<Seen> {
        self.seen_media.lock().expect("media log").clone()
    }

    pub(crate) fn cdn_requests(&self) -> Vec<Seen> {
        self.seen_cdn.lock().expect("cdn log").clone()
    }

    pub(crate) fn asset_requests(&self) -> Vec<Seen> {
        self.seen_assets.lock().expect("assets log").clone()
    }
}

struct Router {
    base: String,
    gateway_state: Arc<Mutex<GatewayState>>,
    public_state: Arc<Mutex<PublicState>>,
    media_state: Arc<Mutex<MediaState>>,
    cdn_state: Arc<CdnState>,
    assets_state: Arc<Mutex<AssetsState>>,
    seen_gateway: Arc<Mutex<Vec<Seen>>>,
    seen_public: Arc<Mutex<Vec<Seen>>>,
    seen_media: Arc<Mutex<Vec<Seen>>>,
    seen_cdn: Arc<Mutex<Vec<Seen>>>,
    seen_assets: Arc<Mutex<Vec<Seen>>>,
}

impl Router {
    fn handle(&self, request: &HttpMockRequest) -> HttpMockResponse {
        let seen = Seen::from_request(request);
        match (seen.method.as_str(), seen.path.as_str()) {
            ("POST", "/ajax/gw-light.php") => {
                self.seen_gateway
                    .lock()
                    .expect("gateway log")
                    .push(seen.clone());
                handle_gateway(&self.gateway_state, &seen)
            }
            ("POST", "/v1/get_url") => {
                self.seen_media
                    .lock()
                    .expect("media log")
                    .push(seen.clone());
                handle_media(&self.media_state, &self.base, &seen)
            }
            ("GET", "/explore/" | "/app-web.synthetic.js") => {
                self.seen_assets
                    .lock()
                    .expect("assets log")
                    .push(seen.clone());
                handle_assets(&self.assets_state, &seen)
            }
            ("GET", path) if path.starts_with("/media/") => {
                self.seen_cdn.lock().expect("cdn log").push(seen.clone());
                handle_cdn(&self.cdn_state, &seen)
            }
            ("GET", _) => {
                self.seen_public
                    .lock()
                    .expect("public log")
                    .push(seen.clone());
                handle_public(&self.public_state, &seen)
            }
            _ => status_response(404, Vec::new(), "{}"),
        }
    }
}
