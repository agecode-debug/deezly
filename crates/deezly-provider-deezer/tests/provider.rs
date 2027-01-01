//! Integration tests for the Deezer provider (M3 increment 4).
//!
//! All network traffic is served by local `httpmock` servers. Credentials,
//! cookies and tokens in this file are synthetic; no live Deezer call is made.

#![allow(
    clippy::expect_used,
    reason = "integration test helpers unwrap synthetic fixtures and mock handles"
)]

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deezly_domain::capability::Support;
use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::error::ProviderErrorKind;
use deezly_domain::ids::{AlbumId, ArtistId, PlaylistId, ProviderId, TrackId};
use deezly_domain::model::{AuthKind, RateBudget, SearchItem};
use deezly_domain::page::Cursor;
use deezly_domain::provider::MusicProvider;
use deezly_provider_contract::EMPTY_QUERY;
use deezly_provider_deezer::{
    DeezerConfig, DeezerProvider, QUALITY_FLAC, QUALITY_LABEL_BETTER, QUALITY_LABEL_HIFI,
    QUALITY_LABEL_STANDARD, QUALITY_MP3_128, QUALITY_MP3_320, declared_capabilities,
};
use httpmock::prelude::*;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;

const ARL: &str = "synthetic-arl-value";
const API_TOKEN: &str = "synthetic-check-form";
const SESSION_ID: &str = "synthetic-sid";
const LOVED_ID: i64 = 777;
const USER_ID: i64 = 4242;

#[derive(Default)]
struct MemoryStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryStore {
    fn store_credential(&self, value: &[u8]) {
        let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
        self.store(&key, &SecretBytes::new(value.to_vec()))
            .expect("store synthetic credential");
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
struct Seen {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body: String,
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

    fn query_value(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn json_body(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "test call sites build JSON fixtures inline; taking Value keeps them concise"
)]
fn json_ok(value: Value) -> HttpMockResponse {
    json_ok_with_headers(&value, &[])
}

fn json_ok_with_headers(value: &Value, headers: &[(String, String)]) -> HttpMockResponse {
    let mut builder = HttpMockResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .body(value.to_string());
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    builder.build()
}

fn status_response(status: u16, headers: Vec<(String, String)>, body: &str) -> HttpMockResponse {
    let mut builder = HttpMockResponse::builder().status(status).body(body);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    builder.build()
}

struct TestEnv {
    _gateway: MockServer,
    _public: MockServer,
    provider: DeezerProvider,
    seen_gateway: Arc<Mutex<Vec<Seen>>>,
    seen_public: Arc<Mutex<Vec<Seen>>>,
    store: Arc<MemoryStore>,
}

impl TestEnv {
    fn standard() -> Self {
        let state = Arc::new(Mutex::new(GatewayState::default()));
        Self::with_handlers(
            standard_gateway_handler(state),
            standard_public_handler(),
            true,
        )
    }

    fn with_handlers<G, P>(gateway_handler: G, public_handler: P, with_credential: bool) -> Self
    where
        G: Fn(&Seen) -> HttpMockResponse + Send + Sync + 'static,
        P: Fn(&Seen) -> HttpMockResponse + Send + Sync + 'static,
    {
        let gateway = MockServer::start();
        let public = MockServer::start();
        let seen_gateway = Arc::new(Mutex::new(Vec::new()));
        let seen_public = Arc::new(Mutex::new(Vec::new()));
        let gateway_recorder = seen_gateway.clone();
        let public_recorder = seen_public.clone();
        let _gateway_mock = gateway.mock(|when, then| {
            when.method(POST).path("/ajax/gw-light.php");
            then.respond_with(move |request| {
                let seen = Seen::from_request(request);
                gateway_recorder
                    .lock()
                    .expect("gateway log")
                    .push(seen.clone());
                gateway_handler(&seen)
            });
        });
        let _public_mock = public.mock(|when, then| {
            when.method(GET);
            then.respond_with(move |request| {
                let seen = Seen::from_request(request);
                public_recorder
                    .lock()
                    .expect("public log")
                    .push(seen.clone());
                public_handler(&seen)
            });
        });
        let store = Arc::new(MemoryStore::default());
        if with_credential {
            store.store_credential(ARL.as_bytes());
        }
        let gateway_url = format!("{}/ajax/gw-light.php", gateway.base_url());
        let public_url = public.base_url();
        let media_url = format!("{}/v1/get_url", gateway.base_url());
        let config = DeezerConfig::new(&gateway_url, &public_url, &media_url)
            .expect("loopback config")
            .with_timeouts(Duration::from_millis(500), Duration::from_secs(5));
        let credentials: Arc<dyn CredentialStore> = store.clone();
        let provider = DeezerProvider::new(config, credentials).expect("provider");
        Self {
            _gateway: gateway,
            _public: public,
            provider,
            seen_gateway,
            seen_public,
            store,
        }
    }

    fn gateway_requests(&self) -> Vec<Seen> {
        self.seen_gateway.lock().expect("gateway log").clone()
    }

    fn public_requests(&self) -> Vec<Seen> {
        self.seen_public.lock().expect("public log").clone()
    }
}

#[derive(Clone)]
struct GatewayState {
    user_calls: usize,
    anonymous_first: bool,
    offer: &'static str,
    options: (bool, bool, bool),
    loved_tracks_id: Option<i64>,
    playlists: Vec<Value>,
    favourites: Vec<Value>,
    next_playlist_id: i64,
}

impl Default for GatewayState {
    fn default() -> Self {
        Self {
            user_calls: 0,
            anonymous_first: false,
            offer: "Premium",
            options: (true, true, true),
            loved_tracks_id: Some(LOVED_ID),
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
    let mut user = json!({
        "USER_ID": USER_ID,
        "BLOG_NAME": "Synthetic Listener",
        "OPTIONS": {
            "web_streaming": state.options.0,
            "web_hq": state.options.1,
            "web_lossless": state.options.2
        }
    });
    if let Some(loved) = state.loved_tracks_id {
        user["LOVEDTRACKS_ID"] = json!(loved);
    }
    json!({
        "results": {
            "SESSION_ID": SESSION_ID,
            "checkForm": API_TOKEN,
            "OFFER_NAME": state.offer,
            "USER": user
        }
    })
}

fn standard_gateway_handler(
    state: Arc<Mutex<GatewayState>>,
) -> impl Fn(&Seen) -> HttpMockResponse + Send + Sync + 'static {
    move |seen| handle_standard_gateway(&state, seen)
}

#[expect(
    clippy::significant_drop_tightening,
    reason = "test handler holds the synthetic fixture mutex until the response is built"
)]
fn handle_standard_gateway(state: &Mutex<GatewayState>, seen: &Seen) -> HttpMockResponse {
    let method = seen.query_value("method").unwrap_or_default().to_owned();
    let body = seen.json_body();
    let mut guard = state.lock().expect("gateway state");
    match method.as_str() {
        "deezer.getUserData" => {
            guard.user_calls += 1;
            if guard.anonymous_first && guard.user_calls == 1 {
                return json_ok_with_headers(
                    &json!({
                        "results": {
                            "SESSION_ID": SESSION_ID,
                            "USER": {"USER_ID": 0}
                        }
                    }),
                    &[(
                        "set-cookie".to_owned(),
                        format!("sid={SESSION_ID}; Path=/; HttpOnly"),
                    )],
                );
            }
            json_ok(user_data_value(&guard))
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

fn public_track_value(id: i64) -> Value {
    json!({
        "id": id,
        "title": format!("Public Track {id}"),
        "artist": {"name": "Public Artist"},
        "album": {"title": "Public Album"},
        "duration": 180
    })
}

fn standard_public_handler() -> impl Fn(&Seen) -> HttpMockResponse + Send + Sync + 'static {
    move |seen| match seen.path.as_str() {
        "/search" => {
            let query = seen.query_value("q").unwrap_or_default();
            if query == EMPTY_QUERY {
                return json_ok(json!({"data": [], "total": 0}));
            }
            let index: i64 = seen
                .query_value("index")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let total = 30;
            let data: Vec<Value> = if index == 0 {
                (1..=25).map(public_track_value).collect()
            } else if index == 25 {
                (26..=30).map(public_track_value).collect()
            } else {
                Vec::new()
            };
            json_ok(json!({"data": data, "total": total}))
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
            "id": 3_135_556,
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

#[tokio::test]
async fn authenticate_reuses_anonymous_cookie_and_sends_verified_requests() {
    let state = Arc::new(Mutex::new(GatewayState {
        anonymous_first: true,
        ..GatewayState::default()
    }));
    let env = TestEnv::with_handlers(
        standard_gateway_handler(state),
        standard_public_handler(),
        true,
    );
    let cancel = CancellationToken::new();
    let account = env
        .provider
        .authenticate(ARL, &cancel)
        .await
        .expect("authenticate");
    assert_eq!(account.id, "4242");
    assert_eq!(account.display_name, "Synthetic Listener");
    assert!(env.provider.is_authenticated());
    let entitlement = env.provider.entitlement().expect("entitlement");
    assert!(entitlement.has_streaming());
    assert_eq!(
        env.provider.entitled_quality_ids(),
        vec![QUALITY_MP3_128, QUALITY_MP3_320, QUALITY_FLAC]
    );

    let page = env
        .provider
        .account_playlists(None, &cancel)
        .await
        .expect("account playlists");
    assert_eq!(page.items.len(), 0);

    let requests = env.gateway_requests();
    assert_eq!(requests.len(), 3);
    let first = &requests[0];
    assert_eq!(first.method, "POST");
    assert_eq!(first.path, "/ajax/gw-light.php");
    assert_eq!(first.query_value("method"), Some("deezer.getUserData"));
    assert_eq!(first.query_value("input"), Some("3"));
    assert_eq!(first.query_value("api_version"), Some("1.0"));
    assert_eq!(first.query_value("api_token"), Some("null"));
    assert_eq!(first.header("content-type"), Some("application/json"));
    assert_eq!(first.header("content-language"), Some("en"));
    assert_eq!(first.header("accept-language"), Some("en"));
    assert_eq!(first.header("cookie"), Some(format!("arl={ARL}").as_str()));
    assert!(
        first
            .header("user-agent")
            .is_some_and(|value| value.starts_with("Mozilla/5.0"))
    );
    let second = &requests[1];
    assert_eq!(second.query_value("api_token"), Some("null"));
    let second_cookie = second.header("cookie").expect("second cookie");
    assert!(second_cookie.contains("sid=synthetic-sid"));
    assert!(second_cookie.contains(&format!("arl={ARL}")));
    let third = &requests[2];
    assert_eq!(third.query_value("method"), Some("deezer.pageProfile"));
    assert_eq!(third.query_value("api_token"), Some(API_TOKEN));
    let body = third.json_body();
    assert_eq!(body["USER_ID"], USER_ID);
    assert_eq!(body["tab"], "playlists");
    assert_eq!(body["nb"], -1);
}

#[tokio::test]
async fn authenticate_rejects_free_or_unentitled_accounts_without_session() {
    for (offer, options) in [
        ("Free", (true, true, true)),
        ("Premium", (false, false, false)),
    ] {
        let state = Arc::new(Mutex::new(GatewayState {
            offer,
            options,
            ..GatewayState::default()
        }));
        let env = TestEnv::with_handlers(
            standard_gateway_handler(state),
            standard_public_handler(),
            true,
        );
        let cancel = CancellationToken::new();
        let error = env
            .provider
            .authenticate(ARL, &cancel)
            .await
            .expect_err("refused account");
        assert_eq!(error.kind(), ProviderErrorKind::Unsupported);
        assert!(!env.provider.is_authenticated());
        assert!(env.provider.entitlement().is_none());
        assert_eq!(env.gateway_requests().len(), 1);
    }
}

#[tokio::test]
async fn paid_account_with_single_entitled_tier_exposes_that_quality() {
    let state = Arc::new(Mutex::new(GatewayState {
        options: (false, true, false),
        ..GatewayState::default()
    }));
    let env = TestEnv::with_handlers(
        standard_gateway_handler(state),
        standard_public_handler(),
        true,
    );
    let cancel = CancellationToken::new();
    env.provider
        .authenticate(ARL, &cancel)
        .await
        .expect("authenticate");
    let entitlement = env.provider.entitlement().expect("entitlement");
    assert_eq!(
        entitlement,
        deezly_provider_deezer::DeezerEntitlement {
            web_streaming: false,
            web_hq: true,
            web_lossless: false,
        }
    );
    assert_eq!(env.provider.entitled_quality_ids(), vec![QUALITY_MP3_320]);
}

#[tokio::test]
async fn missing_or_malformed_credentials_fail_without_network() {
    let env = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        standard_public_handler(),
        false,
    );
    let cancel = CancellationToken::new();
    let error = env
        .provider
        .account(&cancel)
        .await
        .expect_err("no credential");
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert_eq!(env.gateway_requests().len(), 0);

    let error = env
        .provider
        .authenticate("   ", &cancel)
        .await
        .expect_err("blank credential");
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert_eq!(env.gateway_requests().len(), 0);
}

#[tokio::test]
async fn anonymous_response_without_cookie_is_not_retried() {
    let handler = |_seen: &Seen| json_ok(json!({"results": {"USER": {"USER_ID": 0}}}));
    let env = TestEnv::with_handlers(handler, standard_public_handler(), true);
    let cancel = CancellationToken::new();
    let error = env
        .provider
        .authenticate(ARL, &cancel)
        .await
        .expect_err("anonymous");
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert_eq!(env.gateway_requests().len(), 1);
    assert!(!env.provider.is_authenticated());
}

#[tokio::test]
async fn expired_session_is_cleared_without_retry_for_http_and_envelope_errors() {
    let failure_modes = [
        ("http-401", 401_u16, format!("arl={ARL}")),
        ("http-403", 403_u16, "forbidden".to_owned()),
        (
            "envelope-code-4",
            200_u16,
            "{\"error\":{\"code\":4,\"message\":\"You need to be authenticated\"}}".to_owned(),
        ),
    ];
    for (label, status, response_body) in failure_modes {
        let users = Arc::new(AtomicUsize::new(0));
        let users_handler = users.clone();
        let handler = move |seen: &Seen| {
            if seen.query_value("method") == Some("deezer.getUserData") {
                users_handler.fetch_add(1, Ordering::SeqCst);
                let state = GatewayState::default();
                return json_ok(user_data_value(&state));
            }
            status_response(status, Vec::new(), &response_body)
        };
        let env = TestEnv::with_handlers(handler, standard_public_handler(), true);
        let cancel = CancellationToken::new();
        env.provider
            .authenticate(ARL, &cancel)
            .await
            .expect("authenticate");
        let error = env
            .provider
            .account_playlists(None, &cancel)
            .await
            .expect_err("expired session");
        assert_eq!(
            error.kind(),
            ProviderErrorKind::AuthExpired,
            "failure mode {label}"
        );
        assert!(!env.provider.is_authenticated(), "failure mode {label}");
        assert!(env.provider.entitlement().is_none(), "failure mode {label}");
        assert_eq!(env.gateway_requests().len(), 2, "failure mode {label}");
        let display = error.to_string();
        assert!(!display.contains(ARL), "failure mode {label}");
        assert!(!display.contains(API_TOKEN), "failure mode {label}");
        assert!(!display.contains("api_token"), "failure mode {label}");
        assert_eq!(users.load(Ordering::SeqCst), 1, "failure mode {label}");
    }
}

#[tokio::test]
async fn catalogue_search_paginates_and_sends_no_cookies() {
    let env = TestEnv::standard();
    let cancel = CancellationToken::new();
    let first = env
        .provider
        .search("synthetic", None, &cancel)
        .await
        .expect("first page");
    assert_eq!(first.items.len(), 25);
    assert_eq!(
        first.next.as_ref().map(Cursor::as_str),
        Some("deezer:search:25")
    );
    let first_track = first
        .items
        .iter()
        .find_map(|item| match item {
            SearchItem::Track(track) => Some(track),
            _ => None,
        })
        .expect("track search item");
    assert_eq!(first_track.id.as_str(), "1");
    assert_eq!(first_track.title, "Public Track 1");
    assert_eq!(first_track.duration_ms, Some(180_000));

    let second = env
        .provider
        .search("synthetic", first.next.clone(), &cancel)
        .await
        .expect("second page");
    assert_eq!(second.items.len(), 5);
    assert!(second.next.is_none());

    let foreign = env
        .provider
        .search("synthetic", Some(Cursor::new("foreign:0")), &cancel)
        .await
        .expect_err("foreign cursor");
    assert_eq!(foreign.kind(), ProviderErrorKind::InvalidContent);
    let empty = env
        .provider
        .search(EMPTY_QUERY, None, &cancel)
        .await
        .expect("empty query");
    assert_eq!(empty.items.len(), 0);
    assert!(empty.next.is_none());

    let requests = env.public_requests();
    assert_eq!(requests.len(), 3, "unexpected requests: {requests:?}");
    for (request, expected_index) in requests[..2].iter().zip(["0", "25"]) {
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/search");
        assert_eq!(request.query_value("q"), Some("synthetic"));
        assert_eq!(request.query_value("limit"), Some("25"));
        assert_eq!(request.query_value("index"), Some(expected_index));
        assert!(request.header("cookie").is_none());
    }
    assert_eq!(requests[2].query_value("q"), Some(EMPTY_QUERY));
    assert!(
        requests
            .iter()
            .all(|request| request.header("cookie").is_none())
    );
}

#[tokio::test]
async fn catalogue_metadata_fetches_entities_and_playlist_tracks() {
    let env = TestEnv::standard();
    let cancel = CancellationToken::new();
    let artist = env
        .provider
        .artist(&ArtistId::new("8"), &cancel)
        .await
        .expect("artist");
    assert_eq!(artist.name, "Synthetic Artist");
    let album = env
        .provider
        .album(&AlbumId::new("7"), &cancel)
        .await
        .expect("album");
    assert_eq!(album.title, "Synthetic Album");
    assert_eq!(album.year, Some(2024));
    assert_eq!(album.track_count, Some(10));
    let track = env
        .provider
        .track(&TrackId::new("3135556"), &cancel)
        .await
        .expect("track");
    assert_eq!(track.title, "Synthetic Track");
    let playlist = env
        .provider
        .playlist(&PlaylistId::new("9"), &cancel)
        .await
        .expect("playlist");
    assert_eq!(playlist.title, "Synthetic Playlist");
    assert_eq!(
        playlist.description.as_deref(),
        Some("Synthetic description")
    );
    assert_eq!(playlist.track_count, Some(2));
    let tracks = env
        .provider
        .playlist_tracks(&PlaylistId::new("9"), None, &cancel)
        .await
        .expect("playlist tracks");
    assert_eq!(tracks.items.len(), 2);
    assert!(tracks.next.is_none());
    assert_eq!(tracks.items[1].id.as_str(), "101");

    let bad = env
        .provider
        .track(&TrackId::new("bad id"), &cancel)
        .await
        .expect_err("bad id");
    assert_eq!(bad.kind(), ProviderErrorKind::InvalidContent);
    let bad_cursor = env
        .provider
        .playlist_tracks(
            &PlaylistId::new("9"),
            Some(Cursor::new("deezer:playlist-tracks:10:25")),
            &cancel,
        )
        .await
        .expect_err("foreign playlist cursor");
    assert_eq!(bad_cursor.kind(), ProviderErrorKind::InvalidContent);
    let requests = env.public_requests();
    assert_eq!(requests.len(), 5);
    for request in &requests {
        assert!(request.header("cookie").is_none());
    }
    assert_eq!(requests[4].path, "/playlist/9/tracks");
    assert_eq!(requests[4].query_value("limit"), Some("25"));
    assert_eq!(requests[4].query_value("index"), Some("0"));
}

#[tokio::test]
async fn public_retries_rate_limits_three_times_and_exposes_retry_after() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let handler_attempts = attempts.clone();
    let handler = move |seen: &Seen| {
        let query = seen.query_value("q").unwrap_or_default();
        if query == "retry" {
            let hit = handler_attempts.fetch_add(1, Ordering::SeqCst);
            if hit == 0 {
                return status_response(429, vec![("retry-after".to_owned(), "0".to_owned())], "");
            }
            return json_ok(json!({
                "data": [public_track_value(1)],
                "total": 1
            }));
        }
        status_response(429, vec![("retry-after".to_owned(), "0".to_owned())], "")
    };
    let env = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        handler,
        true,
    );
    let cancel = CancellationToken::new();
    let page = env
        .provider
        .search("retry", None, &cancel)
        .await
        .expect("retry succeeds");
    assert_eq!(page.items.len(), 1);
    assert!(page.next.is_none());

    let error = env
        .provider
        .search("exhaust", None, &cancel)
        .await
        .expect_err("rate limited");
    assert_eq!(error.kind(), ProviderErrorKind::RateLimited);
    assert_eq!(error.retry_after(), Some(Duration::from_secs(0)));
    let requests = env.public_requests();
    assert_eq!(requests.len(), 5);
}

#[tokio::test]
async fn public_retries_service_unavailable_and_bounds_attempts() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let handler_attempts = attempts.clone();
    let handler = move |seen: &Seen| {
        if seen.query_value("q") == Some("retry503") {
            let hit = handler_attempts.fetch_add(1, Ordering::SeqCst);
            if hit == 0 {
                return status_response(503, vec![("retry-after".to_owned(), "0".to_owned())], "");
            }
            return json_ok(json!({"data": [public_track_value(1)], "total": 1}));
        }
        status_response(503, vec![("retry-after".to_owned(), "0".to_owned())], "")
    };
    let env = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        handler,
        true,
    );
    let cancel = CancellationToken::new();
    let page = env
        .provider
        .search("retry503", None, &cancel)
        .await
        .expect("503 retry succeeds");
    assert_eq!(page.items.len(), 1);
    let error = env
        .provider
        .search("exhaust503", None, &cancel)
        .await
        .expect_err("503 exhausted");
    assert_eq!(error.kind(), ProviderErrorKind::RateLimited);
    assert_eq!(error.retry_after(), Some(Duration::from_secs(0)));
    assert_eq!(env.public_requests().len(), 5);
}

#[tokio::test]
async fn public_oversized_response_is_invalid_content() {
    let handler = |_seen: &Seen| {
        let body = format!("\"{}\"", "a".repeat(2 * 1024 * 1024 + 1));
        status_response(200, Vec::new(), &body)
    };
    let env = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        handler,
        true,
    );
    let cancel = CancellationToken::new();
    let error = env
        .provider
        .search("synthetic", None, &cancel)
        .await
        .expect_err("oversized response");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert_eq!(env.public_requests().len(), 1);
}

#[tokio::test]
async fn public_redirects_are_not_followed() {
    let handler = |_seen: &Seen| {
        status_response(
            302,
            vec![("location".to_owned(), "/search?q=followed".to_owned())],
            "{}",
        )
    };
    let env = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        handler,
        true,
    );
    let cancel = CancellationToken::new();
    let error = env
        .provider
        .search("synthetic", None, &cancel)
        .await
        .expect_err("redirect refused");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    let requests = env.public_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].query_value("q"), Some("synthetic"));
    assert!(!error.to_string().contains("followed"));
}

#[tokio::test]
async fn public_timeout_maps_to_network_without_leaking_url() {
    let public = MockServer::start();
    let gateway = MockServer::start();
    let public_mock = public.mock(|when, then| {
        when.method(GET).path("/search");
        then.status(200)
            .header("content-type", "application/json")
            .body("{\"data\":[],\"total\":0}")
            .delay(Duration::from_millis(500));
    });
    let _gateway_mock = gateway.mock(|when, then| {
        when.method(POST).path("/ajax/gw-light.php");
        then.status(200).body("{}");
    });
    let store = Arc::new(MemoryStore::default());
    let credentials: Arc<dyn CredentialStore> = store;
    let config = DeezerConfig::new(
        &format!("{}/ajax/gw-light.php", gateway.base_url()),
        &public.base_url(),
        "https://media.deezer.com/v1/get_url",
    )
    .expect("loopback config")
    .with_timeouts(Duration::from_millis(200), Duration::from_millis(100));
    let provider = DeezerProvider::new(config, credentials).expect("provider");
    let cancel = CancellationToken::new();
    let started = std::time::Instant::now();
    let error = provider
        .search("synthetic", None, &cancel)
        .await
        .expect_err("timeout");
    assert_eq!(error.kind(), ProviderErrorKind::Network);
    assert!(started.elapsed() < Duration::from_millis(450));
    let text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert!(!text.contains("synthetic"));
    assert!(!text.contains("127.0.0.1"));
    public_mock.assert_calls(1);
}

#[tokio::test]
async fn non_idempotent_gateway_writes_are_not_retried() {
    let handler = |seen: &Seen| {
        if seen.query_value("method") == Some("deezer.getUserData") {
            return json_ok(user_data_value(&GatewayState::default()));
        }
        status_response(503, vec![("retry-after".to_owned(), "0".to_owned())], "")
    };
    let env = TestEnv::with_handlers(handler, standard_public_handler(), true);
    let cancel = CancellationToken::new();
    env.provider.authenticate(ARL, &cancel).await.expect("auth");
    let error = env
        .provider
        .playlist_create("Retry test", &cancel)
        .await
        .expect_err("503 write");
    assert_eq!(error.kind(), ProviderErrorKind::RateLimited);
    assert_eq!(error.retry_after(), Some(Duration::from_secs(0)));
    assert_eq!(env.gateway_requests().len(), 2);
    assert!(env.provider.is_authenticated());
}

#[tokio::test]
async fn public_errors_map_to_the_closed_error_set() {
    let handler = |seen: &Seen| match seen.query_value("q").unwrap_or_default() {
        "notfound" => status_response(404, Vec::new(), "{}"),
        "badjson" => status_response(200, Vec::new(), "{not json"),
        "server" => status_response(500, Vec::new(), "{}"),
        "envelope" => json_ok(json!({
            "error": {"code": "DATA_ERROR", "message": "No data found"}
        })),
        _ => status_response(401, Vec::new(), "{}"),
    };
    let env = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        handler,
        true,
    );
    let cancel = CancellationToken::new();
    env.provider.authenticate(ARL, &cancel).await.expect("auth");
    for (query, expected) in [
        ("notfound", ProviderErrorKind::Unavailable),
        ("badjson", ProviderErrorKind::InvalidContent),
        ("server", ProviderErrorKind::Unavailable),
        ("envelope", ProviderErrorKind::Unavailable),
        ("unauthorized", ProviderErrorKind::AuthExpired),
    ] {
        let error = env
            .provider
            .search(query, None, &cancel)
            .await
            .expect_err("public error");
        assert_eq!(error.kind(), expected, "query {query}");
        let text = error.to_string();
        assert!(!text.contains(query), "query {query}");
        assert!(!text.contains("api.deezer.com"), "query {query}");
    }
    assert_eq!(env.public_requests().len(), 5);
    assert!(
        env.provider.is_authenticated(),
        "public errors must not clear the Deezer session"
    );
}

#[tokio::test]
async fn connection_refused_maps_to_network_without_leaking_the_url() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("ephemeral port");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    let store = Arc::new(MemoryStore::default());
    let credentials: Arc<dyn CredentialStore> = store;
    let config = DeezerConfig::new(
        &format!("http://127.0.0.1:{port}/ajax/gw-light.php"),
        &format!("http://127.0.0.1:{port}"),
        "https://media.deezer.com/v1/get_url",
    )
    .expect("loopback config")
    .with_timeouts(Duration::from_millis(200), Duration::from_millis(800));
    let provider = DeezerProvider::new(config, credentials).expect("provider");
    let cancel = CancellationToken::new();
    let error = provider
        .search("synthetic", None, &cancel)
        .await
        .expect_err("connection refused");
    assert_eq!(error.kind(), ProviderErrorKind::Network);
    let text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert!(!text.contains(&port.to_string()));
    assert!(!text.contains("api_token"));
}

#[tokio::test]
async fn cancellation_interrupts_a_delayed_public_request() {
    let public = MockServer::start();
    let gateway = MockServer::start();
    let public_mock = public.mock(|when, then| {
        when.method(GET).path("/search");
        then.status(200)
            .header("content-type", "application/json")
            .body("{\"data\":[],\"total\":0}")
            .delay(Duration::from_millis(1500));
    });
    let _gateway_mock = gateway.mock(|when, then| {
        when.method(POST).path("/ajax/gw-light.php");
        then.status(200).body("{}");
    });
    let store = Arc::new(MemoryStore::default());
    let credentials: Arc<dyn CredentialStore> = store;
    let config = DeezerConfig::new(
        &format!("{}/ajax/gw-light.php", gateway.base_url()),
        &public.base_url(),
        "https://media.deezer.com/v1/get_url",
    )
    .expect("loopback config")
    .with_timeouts(Duration::from_millis(300), Duration::from_secs(3));
    let provider = DeezerProvider::new(config, credentials).expect("provider");

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let error = provider
        .search("synthetic", None, &cancelled)
        .await
        .expect_err("pre-cancelled");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("cancel"));

    let cancel = CancellationToken::new();
    let stop_token = cancel.clone();
    let stop_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop_token.cancel();
    });
    let started = std::time::Instant::now();
    let error = provider
        .search("synthetic", None, &cancel)
        .await
        .expect_err("cancelled in flight");
    stop_task.await.expect("canceller join");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("cancel"));
    assert!(started.elapsed() < Duration::from_secs(1));
    public_mock.assert_calls(1);
}

#[tokio::test]
async fn account_playlists_paginate_locally_and_reject_foreign_cursors() {
    let playlists: Vec<Value> = (1..=30)
        .map(|id| playlist_value(id, &format!("Playlist {id}"), 0))
        .collect();
    let state = Arc::new(Mutex::new(GatewayState {
        playlists,
        ..GatewayState::default()
    }));
    let env = TestEnv::with_handlers(
        standard_gateway_handler(state),
        standard_public_handler(),
        true,
    );
    let cancel = CancellationToken::new();
    env.provider.authenticate(ARL, &cancel).await.expect("auth");
    let first = env
        .provider
        .account_playlists(None, &cancel)
        .await
        .expect("first page");
    assert_eq!(first.items.len(), 25);
    assert_eq!(
        first.next.as_ref().map(Cursor::as_str),
        Some("deezer:playlists:25")
    );
    let second = env
        .provider
        .account_playlists(first.next.clone(), &cancel)
        .await
        .expect("second page");
    assert_eq!(second.items.len(), 5);
    assert!(second.next.is_none());
    let before = env.gateway_requests().len();
    let error = env
        .provider
        .account_playlists(Some(Cursor::new("foreign:0")), &cancel)
        .await
        .expect_err("foreign cursor");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert_eq!(env.gateway_requests().len(), before);
}

#[tokio::test]
async fn playlist_crud_validates_inputs_and_calls_verified_gateway_methods() {
    let state = Arc::new(Mutex::new(GatewayState::default()));
    let env = TestEnv::with_handlers(
        standard_gateway_handler(state),
        standard_public_handler(),
        true,
    );
    let cancel = CancellationToken::new();
    env.provider.authenticate(ARL, &cancel).await.expect("auth");
    let invalid_title = env
        .provider
        .playlist_create("   ", &cancel)
        .await
        .expect_err("blank title");
    assert_eq!(invalid_title.kind(), ProviderErrorKind::InvalidContent);
    let created = env
        .provider
        .playlist_create("  Road trip  ", &cancel)
        .await
        .expect("create");
    assert_eq!(created.title, "Road trip");
    assert_eq!(created.id.as_str(), "9000");
    assert_eq!(created.track_count, Some(0));
    let updated = env
        .provider
        .playlist_update(&created.id, "Renamed", &cancel)
        .await
        .expect("update");
    assert_eq!(updated.id, created.id);
    assert_eq!(updated.title, "Renamed");
    let invalid_id = env
        .provider
        .playlist_delete(&PlaylistId::new("bad"), &cancel)
        .await
        .expect_err("bad id");
    assert_eq!(invalid_id.kind(), ProviderErrorKind::InvalidContent);
    env.provider
        .playlist_delete(&created.id, &cancel)
        .await
        .expect("delete");
    let page = env
        .provider
        .account_playlists(None, &cancel)
        .await
        .expect("account playlists");
    assert_eq!(page.items.len(), 0);

    let requests = env.gateway_requests();
    assert_eq!(requests.len(), 5);
    let create_body = requests[1].json_body();
    assert_eq!(requests[1].query_value("method"), Some("playlist.create"));
    assert_eq!(create_body["title"], "Road trip");
    assert_eq!(create_body["status"], 1);
    assert_eq!(create_body["description"], "");
    assert_eq!(create_body["songs"], json!([]));
    let update_body = requests[2].json_body();
    assert_eq!(requests[2].query_value("method"), Some("playlist.update"));
    assert_eq!(update_body["PLAYLIST_ID"], 9000);
    assert_eq!(update_body["title"], "Renamed");
    let delete_body = requests[3].json_body();
    assert_eq!(requests[3].query_value("method"), Some("playlist.delete"));
    assert_eq!(delete_body["PLAYLIST_ID"], 9000);
}

#[tokio::test]
async fn favourites_flow_adds_and_removes_tracks_and_handles_missing_list() {
    let state = Arc::new(Mutex::new(GatewayState::default()));
    let env = TestEnv::with_handlers(
        standard_gateway_handler(state),
        standard_public_handler(),
        true,
    );
    let cancel = CancellationToken::new();
    env.provider.authenticate(ARL, &cancel).await.expect("auth");
    let track = TrackId::new("3135556");
    let initial = env
        .provider
        .favourites(None, &cancel)
        .await
        .expect("favourites");
    assert_eq!(initial.items.len(), 0);
    let bad_track = env
        .provider
        .set_favourite(&TrackId::new("bad"), true, &cancel)
        .await
        .expect_err("bad track");
    assert_eq!(bad_track.kind(), ProviderErrorKind::InvalidContent);
    env.provider
        .set_favourite(&track, true, &cancel)
        .await
        .expect("add favourite");
    let with_track = env
        .provider
        .favourites(None, &cancel)
        .await
        .expect("favourites after add");
    assert_eq!(with_track.items.len(), 1);
    assert_eq!(with_track.items[0].id, track);
    assert_eq!(with_track.items[0].title, "Track 3135556");
    env.provider
        .set_favourite(&track, false, &cancel)
        .await
        .expect("remove favourite");
    let without = env
        .provider
        .favourites(None, &cancel)
        .await
        .expect("favourites after remove");
    assert_eq!(without.items.len(), 0);

    let requests = env.gateway_requests();
    assert_eq!(requests.len(), 6);
    let add = &requests[2];
    assert_eq!(add.query_value("method"), Some("favorite_song.add"));
    assert_eq!(add.json_body()["SNG_ID"], 3_135_556);
    let remove = &requests[4];
    assert_eq!(remove.query_value("method"), Some("favorite_song.remove"));
    assert_eq!(remove.json_body()["SNG_ID"], 3_135_556);
    let songs = &requests[1];
    assert_eq!(songs.query_value("method"), Some("playlist.getSongs"));
    assert_eq!(songs.json_body()["PLAYLIST_ID"], LOVED_ID);
    assert_eq!(songs.json_body()["nb"], -1);

    let no_loved_state = Arc::new(Mutex::new(GatewayState {
        loved_tracks_id: None,
        ..GatewayState::default()
    }));
    let no_loved = TestEnv::with_handlers(
        standard_gateway_handler(no_loved_state),
        standard_public_handler(),
        true,
    );
    no_loved
        .provider
        .authenticate(ARL, &cancel)
        .await
        .expect("auth without loved list");
    let error = no_loved
        .provider
        .favourites(None, &cancel)
        .await
        .expect_err("missing loved list");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
}

#[expect(
    clippy::too_many_lines,
    reason = "capability, quality and local error checks share one synthetic provider setup"
)]
#[tokio::test]
async fn capabilities_qualities_and_unsupported_playback_errors_are_consistent() {
    let env = TestEnv::standard();
    let capabilities = env.provider.capabilities();
    assert_eq!(capabilities, declared_capabilities());
    assert_eq!(env.provider.id(), "deezer");
    assert_eq!(
        env.provider.rate_budget(),
        Some(RateBudget {
            sustained_per_second: 1,
            burst: 5
        })
    );
    assert_eq!(capabilities.rate_budget_limit, env.provider.rate_budget());
    assert_eq!(capabilities.auth_kind, AuthKind::SessionCookie);
    for supported in [
        capabilities.catalogue,
        capabilities.search,
        capabilities.full_playback,
        capabilities.playlists,
        capabilities.favourites,
        capabilities.audio_quality,
        capabilities.pagination,
        capabilities.rate_budget,
        capabilities.authentication,
    ] {
        assert_eq!(supported, Support::Supported);
    }
    for unsupported in [
        capabilities.previews,
        capabilities.lyrics,
        capabilities.radio,
    ] {
        assert_eq!(unsupported, Support::Unsupported);
    }
    let qualities: Vec<(&str, &str, bool)> = capabilities
        .qualities
        .iter()
        .map(|quality| {
            (
                quality.id.as_str(),
                quality.label_key.as_str(),
                quality.lossless,
            )
        })
        .collect();
    assert_eq!(
        qualities,
        vec![
            (QUALITY_MP3_128, QUALITY_LABEL_STANDARD, false),
            (QUALITY_MP3_320, QUALITY_LABEL_BETTER, false),
            (QUALITY_FLAC, QUALITY_LABEL_HIFI, true),
        ]
    );
    let cancel = CancellationToken::new();
    let track = TrackId::new("3135556");
    let error = env
        .provider
        .lyrics(&track, &cancel)
        .await
        .expect_err("lyrics unsupported");
    assert_eq!(error.kind(), ProviderErrorKind::Unsupported);
    let anonymous = TestEnv::with_handlers(
        standard_gateway_handler(Arc::new(Mutex::new(GatewayState::default()))),
        standard_public_handler(),
        false,
    );
    let playback = anonymous
        .provider
        .resolve_audio(&track, Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("missing credential");
    assert_eq!(playback.kind(), ProviderErrorKind::AuthExpired);
    assert_eq!(anonymous.gateway_requests().len(), 0);
    let bad_id = env
        .provider
        .resolve_audio(&TrackId::new(""), None, &cancel)
        .await
        .expect_err("bad track");
    assert_eq!(bad_id.kind(), ProviderErrorKind::InvalidContent);
    let bad_quality = env
        .provider
        .resolve_audio(&track, Some("UNKNOWN"), &cancel)
        .await
        .expect_err("bad quality");
    assert_eq!(bad_quality.kind(), ProviderErrorKind::InvalidContent);
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let cancelled_error = env
        .provider
        .resolve_audio(&track, None, &cancelled)
        .await
        .expect_err("cancelled");
    assert_eq!(cancelled_error.kind(), ProviderErrorKind::Unavailable);
    assert!(cancelled_error.to_string().contains("cancel"));
    let cancel_account = env
        .provider
        .account(&cancelled)
        .await
        .expect_err("cancelled account");
    assert_eq!(cancel_account.kind(), ProviderErrorKind::Unavailable);
    assert!(cancel_account.to_string().contains("cancel"));
    assert_eq!(env.gateway_requests().len(), 0);
    assert_eq!(env.public_requests().len(), 0);
}

#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("capture lock")
            .extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn logs_and_errors_never_contain_secrets_queries_or_cookies() {
    let handler = |seen: &Seen| {
        if seen.query_value("method") == Some("deezer.getUserData") {
            return json_ok(user_data_value(&GatewayState::default()));
        }
        status_response(401, Vec::new(), "")
    };
    let public_handler = |_seen: &Seen| status_response(500, Vec::new(), "{}");
    let env = TestEnv::with_handlers(handler, public_handler, true);
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let filter = Targets::new().with_target("deezly_provider_deezer", tracing::Level::TRACE);
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(Capture(buffer.clone()))
        .with_ansi(false)
        .with_filter(filter);
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::set_global_default(subscriber).expect("global tracing subscriber");

    let cancel = CancellationToken::new();
    env.provider.authenticate(ARL, &cancel).await.expect("auth");
    let error = env
        .provider
        .account_playlists(None, &cancel)
        .await
        .expect_err("expired");
    let error_text = format!("{error}: {:?}", std::error::Error::source(&error));
    let public_error = env
        .provider
        .search("synthetic secret query", None, &cancel)
        .await;
    assert!(public_error.is_err());

    let logs = String::from_utf8(buffer.lock().expect("capture lock").clone()).expect("utf8 logs");
    for needle in [
        ARL,
        API_TOKEN,
        SESSION_ID,
        "api_token",
        "synthetic secret query",
        "cookie",
        "/search?",
        "gw-light.php?",
    ] {
        assert!(!logs.contains(needle), "logs leaked {needle}");
        assert!(!error_text.contains(needle), "error leaked {needle}");
    }
    assert!(
        logs.contains("deezer request"),
        "expected sanitised logs, got: {logs}"
    );
    assert!(!env.store.entries.lock().expect("store lock").is_empty());
}
