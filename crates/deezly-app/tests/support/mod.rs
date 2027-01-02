//! Synthetic httpmock harness for app orchestration tests.
//!
//! All credentials, tokens, keys, stream bytes and URLs are synthetic and built
//! at runtime; no real Deezer endpoint, account or key material is used. The
//! harness serves a paid-account user data response, song data, media grant,
//! Protocol-shaped CDN ranges and the listen report endpoint on loopback.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::redundant_pub_crate,
    clippy::needless_pass_by_value,
    clippy::missing_const_for_fn,
    dead_code,
    reason = "integration test support helpers share synthetic fixtures across test files"
)]

use std::fmt::Write as _;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use blowfish::Blowfish;
use cbc::Encryptor;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
use deezly_domain::credential::{CredentialKey, CredentialKind, CredentialStore, SecretBytes};
use deezly_domain::ids::ProviderId;
use deezly_keychain::MemoryCredentialStore;
use deezly_provider_deezer::DeezerConfig;
use httpmock::prelude::*;
use md5::{Digest as _, Md5};
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::time::sleep;
use tracing_subscriber::fmt::MakeWriter;

pub(crate) const ARL: &str = "synthetic-arl-value";
pub(crate) const API_TOKEN: &str = "synthetic-check-form";
pub(crate) const SESSION_ID: &str = "synthetic-sid";
pub(crate) const LICENSE_TOKEN: &str = "synthetic-license-token";
pub(crate) const TRACK_TOKEN: &str = "synthetic-track-token";
pub(crate) const MEDIA_SIGNATURE: &str = "synthetic-media-signature";
pub(crate) const TRACK_ID: &str = "3135556";
pub(crate) const PLAINTEXT_MARKER: &[u8] = b"DEEZLY-STORAGE-TEST-AUDIO-MARKER-";
pub(crate) const BLOCK_SIZE: usize = 2048;

pub(crate) fn credential_key() -> CredentialKey {
    CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie)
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

/// Synthetic master key derived at runtime from a seed; no literal key.
pub(crate) fn synthetic_master(seed: &[u8]) -> [u8; 16] {
    let digest = Sha256::digest(seed);
    let mut key = [0u8; 16];
    key.copy_from_slice(&digest[..16]);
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

/// Builds a valid mono 16-bit 44.1 kHz WAV whose PCM samples are marker bytes.
pub(crate) fn wav_with_marker(data_len: usize) -> Vec<u8> {
    let even_len = data_len - (data_len % 2);
    let sample_rate = 44_100_u32;
    let data_bytes = u32::try_from(even_len).expect("wav data length fits u32");
    let mut out = Vec::with_capacity(44 + even_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    while out.len() < 44 + even_len {
        let remaining = 44 + even_len - out.len();
        let take = remaining.min(PLAINTEXT_MARKER.len());
        out.extend_from_slice(&PLAINTEXT_MARKER[..take]);
    }
    out
}

/// Marker-filled synthetic plaintext of the requested length.
pub(crate) fn plain_stream(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let needed = (len - out.len()).min(PLAINTEXT_MARKER.len());
        out.extend_from_slice(&PLAINTEXT_MARKER[..needed]);
    }
    out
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

pub(crate) fn json_ok(value: Value) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .body(value.to_string())
        .build()
}

pub(crate) fn status_response(status: u16, body: &str) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(status)
        .body(body.to_owned())
        .build()
}

fn user_data_value() -> Value {
    json!({
        "results": {
            "SESSION_ID": SESSION_ID,
            "checkForm": API_TOKEN,
            "OFFER_NAME": "Premium",
            "USER": {
                "USER_ID": 4242,
                "BLOG_NAME": "Synthetic Listener",
                "LOVEDTRACKS_ID": 777,
                "OPTIONS": {
                    "web_streaming": true,
                    "web_hq": true,
                    "web_lossless": true,
                    "license_token": LICENSE_TOKEN
                }
            }
        }
    })
}

#[derive(Default)]
pub(crate) struct HarnessState {
    pub(crate) expire_page_profile: AtomicBool,
    pub(crate) expire_search: AtomicBool,
    pub(crate) gateway_calls: AtomicUsize,
    pub(crate) page_profile_calls: AtomicUsize,
    pub(crate) public_search_calls: AtomicUsize,
    pub(crate) log_listen_calls: AtomicUsize,
    pub(crate) log_listen_bodies: Mutex<Vec<Value>>,
}

struct Router {
    base: String,
    state: Arc<HarnessState>,
    cdn_stream: Vec<u8>,
}

impl Router {
    fn handle(&self, request: &HttpMockRequest) -> HttpMockResponse {
        let seen = Seen::from_request(request);
        match (seen.method.as_str(), seen.path.as_str()) {
            ("POST", "/ajax/gw-light.php") => self.handle_gateway(&seen),
            ("POST", "/v1/get_url") => self.handle_media(&seen),
            ("GET", "/media/1") => handle_cdn(&self.cdn_stream, &seen),
            ("GET", "/search") => {
                self.state
                    .public_search_calls
                    .fetch_add(1, Ordering::SeqCst);
                if self.state.expire_search.load(Ordering::SeqCst) {
                    status_response(401, "{}")
                } else {
                    json_ok(json!({"data": [], "total": 0, "next": null}))
                }
            }
            _ => status_response(404, "{}"),
        }
    }

    fn handle_gateway(&self, seen: &Seen) -> HttpMockResponse {
        self.state.gateway_calls.fetch_add(1, Ordering::SeqCst);
        let method = seen.query_value("method").unwrap_or_default().to_owned();
        match method.as_str() {
            "deezer.getUserData" => json_ok(user_data_value()),
            "song.getData" => json_ok(json!({"results": {"TRACK_TOKEN": TRACK_TOKEN}})),
            "log.listen" => {
                self.state.log_listen_calls.fetch_add(1, Ordering::SeqCst);
                self.state
                    .log_listen_bodies
                    .lock()
                    .expect("listen bodies lock")
                    .push(seen.json_body());
                json_ok(json!({"results": true}))
            }
            "deezer.pageProfile" => {
                self.state.page_profile_calls.fetch_add(1, Ordering::SeqCst);
                if self.state.expire_page_profile.load(Ordering::SeqCst) {
                    status_response(401, "{}")
                } else {
                    json_ok(json!({
                        "results": {"TAB": {"playlists": {"data": []}}}
                    }))
                }
            }
            "playlist.getSongs" => json_ok(json!({"results": {"data": []}})),
            _ => json_ok(json!({
                "error": {"code": "UNKNOWN_METHOD", "message": "unknown"}
            })),
        }
    }

    fn handle_media(&self, seen: &Seen) -> HttpMockResponse {
        let body = seen.json_body();
        let requested = body
            .pointer("/media/0/formats/0/format")
            .and_then(Value::as_str)
            .unwrap_or("FLAC");
        let source_url = format!("{}/media/1?sig={MEDIA_SIGNATURE}", self.base);
        json_ok(json!({
            "data": [{
                "media": [{
                    "media_type": "FULL",
                    "type": "FULL",
                    "format": requested,
                    "cipher": {"type": "BF_CBC_STRIPE", "format": requested},
                    "nbf": 0,
                    "exp": 4_102_444_800_i64,
                    "sources": [{"url": source_url}]
                }]
            }]
        }))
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

fn handle_cdn(stream: &[u8], seen: &Seen) -> HttpMockResponse {
    let Some((start, end)) = seen.header("range").and_then(parse_range_header) else {
        return status_response(400, "");
    };
    let total = stream.len() as u64;
    if end >= total {
        return status_response(416, "");
    }
    let start_usize = usize::try_from(start).expect("range start");
    let end_usize = usize::try_from(end).expect("range end");
    let body = stream[start_usize..=end_usize].to_vec();
    HttpMockResponse::builder()
        .status(206)
        .header("content-range", format!("bytes {start}-{end}/{total}"))
        .body(body)
        .build()
}

pub(crate) struct TestHarness {
    _server: MockServer,
    pub(crate) state: Arc<HarnessState>,
    pub(crate) config: DeezerConfig,
    pub(crate) credentials: Arc<MemoryCredentialStore>,
    pub(crate) master: [u8; 16],
    pub(crate) track_key: [u8; 16],
    pub(crate) plain: Vec<u8>,
    pub(crate) encrypted: Vec<u8>,
    pub(crate) base_url: String,
}

impl TestHarness {
    pub(crate) fn new(plain_len: usize) -> Self {
        Self::new_with_plain(plain_stream(plain_len))
    }

    /// Builds a harness serving `plain` as the decrypted stream bytes.
    pub(crate) fn new_with_plain(plain: Vec<u8>) -> Self {
        let server = MockServer::start();
        let base = server.base_url();
        let master = synthetic_master(b"deezly-app-test-seed");
        let track_key = track_key_for(TRACK_ID, &master);
        let encrypted = encrypt_stream(&plain, &track_key);
        let state = Arc::new(HarnessState::default());
        let router = Arc::new(Router {
            base: base.clone(),
            state: Arc::clone(&state),
            cdn_stream: encrypted.clone(),
        });
        let get_router = Arc::clone(&router);
        server.mock(|when, then| {
            when.method(GET);
            then.respond_with(move |request| get_router.handle(request));
        });
        let post_router = router;
        server.mock(|when, then| {
            when.method(POST);
            then.respond_with(move |request| post_router.handle(request));
        });
        let config = DeezerConfig::new(
            &format!("{base}/ajax/gw-light.php"),
            &base,
            &format!("{base}/v1/get_url"),
        )
        .expect("loopback config")
        .with_timeouts(Duration::from_millis(300), Duration::from_secs(5));
        let credentials = Arc::new(MemoryCredentialStore::new());
        credentials
            .store(
                &credential_key(),
                &SecretBytes::new(ARL.as_bytes().to_vec()),
            )
            .expect("store synthetic ARL");
        Self {
            _server: server,
            state,
            config,
            credentials,
            master,
            track_key,
            plain,
            encrypted,
            base_url: base,
        }
    }

    pub(crate) fn credential_store(&self) -> Arc<dyn CredentialStore> {
        Arc::clone(&self.credentials) as Arc<dyn CredentialStore>
    }

    pub(crate) async fn wait_for_listen_report(&self) {
        for _ in 0..300 {
            if self.state.log_listen_calls.load(Ordering::SeqCst) >= 1 {
                sleep(Duration::from_millis(30)).await;
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let reached = self.state.log_listen_calls.load(Ordering::SeqCst);
        assert!(reached >= 1, "listen report was not sent (calls={reached})");
    }
}

/// Thread-safe in-memory writer for captured tracing output.
#[derive(Clone, Default)]
pub(crate) struct SharedCapture {
    pub(crate) buffer: Arc<Mutex<Vec<u8>>>,
}

impl SharedCapture {
    pub(crate) fn text(&self) -> String {
        String::from_utf8(self.buffer.lock().expect("capture lock").clone())
            .expect("captured logs are UTF-8")
    }
}

pub(crate) struct CaptureWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for CaptureWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("capture lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedCapture {
    type Writer = CaptureWriter;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureWriter(Arc::clone(&self.buffer))
    }
}
