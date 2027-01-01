//! Integration tests for the Deezer playback path (M3 increment 5).
//!
//! Every test runs against local httpmock servers with synthetic encrypted
//! streams, synthetic web-player bundles and runtime-derived synthetic keys.
//! No real Deezer call, credential, key or signed URL is used.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "integration tests unwrap synthetic fixtures and mock handles"
)]

mod support;

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deezly_domain::error::ProviderErrorKind;
use deezly_domain::ids::TrackId;
use deezly_domain::provider::MusicProvider;
use deezly_provider_contract::{ContractFixtures, FaultSpec, run_contract, run_fault_contract};
use deezly_provider_deezer::{QUALITY_FLAC, QUALITY_MP3_128, QUALITY_MP3_320};
use serde_json::json;
use support::*;
use tokio::sync::Barrier;
use tokio_util::sync::CancellationToken;

fn track() -> TrackId {
    TrackId::new(TRACK_ID_STR)
}

fn unix_now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_secs(),
    )
    .expect("timestamp fits i64")
}

async fn wait_for_gateway_method(env: &Harness, method: &str) {
    let mut found = false;
    for _ in 0..400 {
        if env
            .gateway_requests()
            .iter()
            .any(|seen| seen.query_value("method") == Some(method))
        {
            found = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(found, "gateway method {method} was not requested");
}

async fn wait_for_deauth(env: &Harness) {
    let mut cleared = false;
    for _ in 0..200 {
        if !env.provider.is_authenticated() {
            cleared = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(cleared, "session was not cleared");
}

async fn wait_for_listen_calls(env: &Harness, expected: usize) {
    for _ in 0..400 {
        if env
            .gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls
            >= expected
        {
            tokio::time::sleep(Duration::from_millis(30)).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let reached = env
        .gateway_state
        .lock()
        .expect("gateway state")
        .log_listen_calls;
    assert!(
        reached >= expected,
        "listen report count did not reach {expected}"
    );
}

#[tokio::test]
async fn synthetic_stream_resolves_and_round_trips_with_runtime_key() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve audio");
    assert_eq!(source.length(), Some(env.plain.len() as u64));
    assert!(source.seekable());
    assert_eq!(source.codec_hint(), Some("flac"));
    assert!(!format!("{source:?}").contains(SYNTHETIC_MEDIA_SIGNATURE));

    let full = source
        .read_range(0, env.plain.len(), &cancel)
        .await
        .expect("full read");
    assert_eq!(full, env.plain);
    let tail = source
        .read_range(env.plain.len() as u64, 8, &cancel)
        .await
        .expect("read at end");
    assert_eq!(tail, Vec::<u8>::new());

    let gateway_methods: Vec<String> = env
        .gateway_requests()
        .iter()
        .filter_map(|seen| seen.query_value("method").map(str::to_owned))
        .collect();
    assert_eq!(gateway_methods, vec!["deezer.getUserData", "song.getData"]);
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        0
    );

    let media = env.medium_requests();
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].method, "POST");
    assert_eq!(media[0].path, "/v1/get_url");
    assert!(media[0].header("cookie").is_none());
    let body = media[0].json_body();
    assert_eq!(body["license_token"], json!(SYNTHETIC_LICENSE));
    assert_eq!(body["track_tokens"], json!([SYNTHETIC_TRACK_TOKEN]));
    assert_eq!(body["media"][0]["type"], json!("FULL"));
    assert_eq!(
        body["media"][0]["formats"][0]["cipher"],
        json!("BF_CBC_STRIPE")
    );
    assert_eq!(
        body["media"][0]["formats"][0]["format"],
        json!(QUALITY_FLAC)
    );
    assert_eq!(
        body.as_object().map(serde_json::Map::len),
        Some(3),
        "media request body carries only licence fields"
    );

    let assets = env.asset_requests();
    assert_eq!(assets.len(), 2);
    assert_eq!(assets[0].path, "/explore/");
    assert_eq!(assets[1].path, "/app-web.synthetic.js");
    assert!(assets.iter().all(|seen| seen.header("cookie").is_none()));

    let cdn = env.cdn_requests();
    assert_eq!(cdn.len(), 2);
    assert_eq!(cdn[0].header("range"), Some("bytes=0-0"));
    assert_eq!(
        cdn[1].header("range"),
        Some(format!("bytes=0-{}", env.plain.len() - 1).as_str())
    );
    for request in &cdn {
        assert_eq!(request.path, "/media/1");
        assert_eq!(request.query_value("sig"), Some(SYNTHETIC_MEDIA_SIGNATURE));
        assert_eq!(request.header("accept-encoding"), Some("identity"));
        assert!(request.header("cookie").is_none());
        assert!(request.header("authorization").is_none());
    }
}

#[tokio::test]
async fn seek_reads_align_across_blocks_and_match_full_plaintext() {
    let env = Harness::new(EnvOptions {
        stream_len: 4 * BLOCK_SIZE + 333,
        ..EnvOptions::default()
    });
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_MP3_320), &cancel)
        .await
        .expect("resolve audio");
    assert_eq!(source.codec_hint(), Some("mp3"));
    let full = source
        .read_range(0, env.plain.len(), &cancel)
        .await
        .expect("full read");
    assert_eq!(full, env.plain);

    let total = env.plain.len() as u64;
    for offset in [
        0u64, 1, 7, 2047, 2048, 2049, 4095, 4096, 6143, 6144, 6145, 7000,
    ] {
        for length in [1usize, 7, 129, 2048] {
            let bytes = source
                .read_range(offset, length, &cancel)
                .await
                .expect("seek read");
            let start = usize::try_from(offset).expect("offset");
            let end = (start + length).min(env.plain.len());
            assert_eq!(
                bytes,
                env.plain[start..end],
                "offset {offset} length {length}"
            );
            assert!(bytes.len() <= length);
        }
    }
    let tail = source
        .read_range(total - 3, 8, &cancel)
        .await
        .expect("tail");
    assert_eq!(tail, env.plain[env.plain.len() - 3..]);
    assert_eq!(
        source.read_range(total, 8, &cancel).await.expect("at end"),
        Vec::<u8>::new()
    );
    assert_eq!(
        source
            .read_range(total + 16, 8, &cancel)
            .await
            .expect("past end"),
        Vec::<u8>::new()
    );
    assert_eq!(
        source.read_range(0, 0, &cancel).await.expect("zero length"),
        Vec::<u8>::new()
    );

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let error = source
        .read_range(0, 4, &cancelled)
        .await
        .expect_err("cancelled read");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("cancel"));

    for request in env.cdn_requests().iter().skip(1) {
        let range = request.header("range").expect("range header");
        let (start, _) = parse_range_for_test(range);
        assert_eq!(
            start % BLOCK_SIZE as u64,
            0,
            "range {range} must be aligned"
        );
    }
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        0
    );
}

fn parse_range_for_test(range: &str) -> (u64, u64) {
    let rest = range.strip_prefix("bytes=").expect("bytes range");
    let (start, end) = rest.split_once('-').expect("range dash");
    (
        start.parse().expect("range start"),
        end.parse().expect("range end"),
    )
}

#[tokio::test]
async fn truncated_or_malformed_cdn_responses_return_invalid_content() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve audio");

    env.cdn_state.truncate_data.store(true, Ordering::SeqCst);
    let error = source
        .read_range(0, 100, &cancel)
        .await
        .expect_err("truncated cdn body");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert!(std::error::Error::source(&error).is_some());
    assert!(!error.to_string().contains(SYNTHETIC_MEDIA_SIGNATURE));

    env.cdn_state.truncate_data.store(false, Ordering::SeqCst);
    env.cdn_state
        .malformed_content_range
        .store(true, Ordering::SeqCst);
    let error = source
        .read_range(0, 100, &cancel)
        .await
        .expect_err("malformed content range");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);

    env.cdn_state
        .malformed_content_range
        .store(false, Ordering::SeqCst);
    env.cdn_state.ignore_range.store(true, Ordering::SeqCst);
    let error = source
        .read_range(0, 100, &cancel)
        .await
        .expect_err("ignored range");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
}

#[tokio::test]
async fn runtime_key_fingerprint_mismatch_is_unavailable_without_stream_requests() {
    let env = Harness::new(EnvOptions::default());
    let other = synthetic_master(b"deezly playback other synthetic seed");
    env.assets_state.lock().expect("assets").bundle = synthetic_bundle(&other);
    let cancel = CancellationToken::new();
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("fingerprint mismatch");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    let text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert!(
        text.to_lowercase().contains("key"),
        "unexpected text: {text}"
    );
    assert!(!text.contains(&hex(&env.master)));
    assert!(!text.contains(&hex(&other)));
    assert!(env.medium_requests().is_empty());
    assert!(env.cdn_requests().is_empty());
    let gateway_methods: Vec<String> = env
        .gateway_requests()
        .iter()
        .filter_map(|seen| seen.query_value("method").map(str::to_owned))
        .collect();
    assert_eq!(gateway_methods, vec!["deezer.getUserData"]);
    assert_eq!(env.asset_requests().len(), 2);
    assert!(env.provider.is_authenticated());
}

#[tokio::test]
async fn runtime_key_matcher_miss_is_unavailable() {
    let env = Harness::new(EnvOptions::default());
    env.assets_state.lock().expect("assets").bundle = "const noKey = 1;".to_owned();
    let cancel = CancellationToken::new();
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("matcher miss");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(
        format!("{error}: {:?}", std::error::Error::source(&error))
            .to_lowercase()
            .contains("key")
    );
    assert!(env.medium_requests().is_empty());
    assert!(env.cdn_requests().is_empty());
    assert_eq!(env.asset_requests().len(), 2);
}

#[tokio::test]
async fn runtime_key_download_failures_are_unavailable() {
    let cancel = CancellationToken::new();
    let env = Harness::new(EnvOptions::default());
    env.assets_state.lock().expect("assets").explore_status = Some(500);
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("explore download failure");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(
        format!("{error}: {:?}", std::error::Error::source(&error))
            .to_lowercase()
            .contains("key")
    );
    assert_eq!(env.asset_requests().len(), 1);
    assert!(env.medium_requests().is_empty());
    assert!(env.cdn_requests().is_empty());

    let env = Harness::new(EnvOptions::default());
    env.assets_state.lock().expect("assets").bundle_status = Some(403);
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("bundle download failure");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert_eq!(env.asset_requests().len(), 2);
    assert!(env.medium_requests().is_empty());
}

#[tokio::test]
async fn runtime_key_is_fetched_once_per_session_and_reused() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    let first = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("first resolve");
    drop(first);
    let second = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("second resolve");
    drop(second);
    assert_eq!(env.asset_requests().len(), 2);
    assert_eq!(env.medium_requests().len(), 2);
    let song_calls = env
        .gateway_requests()
        .iter()
        .filter(|seen| seen.query_value("method") == Some("song.getData"))
        .count();
    assert_eq!(song_calls, 2);
}

#[tokio::test]
async fn manual_session_key_skips_assets_and_is_cleared_with_the_session() {
    let env = Harness::new(EnvOptions::default());
    env.assets_state.lock().expect("assets").explore_status = Some(500);
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("manual key resolve");
    let full = source
        .read_range(0, env.plain.len(), &cancel)
        .await
        .expect("full read");
    assert_eq!(full, env.plain);
    assert!(env.asset_requests().is_empty());

    let error = env
        .provider
        .set_session_key(&[0u8; 15], &cancel)
        .await
        .expect_err("short key");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert!(!error.to_string().contains("000000"));
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let error = env
        .provider
        .set_session_key(&env.master, &cancelled)
        .await
        .expect_err("cancelled key entry");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("cancel"));

    let anonymous = Harness::new(EnvOptions {
        credential: false,
        ..EnvOptions::default()
    });
    let error = anonymous
        .provider
        .set_session_key(&anonymous.master, &cancel)
        .await
        .expect_err("anonymous cannot set key");
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert!(anonymous.gateway_requests().is_empty());

    env.provider.clear_session().await;
    assert!(!env.provider.is_authenticated());
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &CancellationToken::new())
        .await
        .expect_err("manual key must be cleared with session");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert_eq!(env.asset_requests().len(), 1);
}

#[tokio::test]
async fn default_quality_uses_highest_entitled_and_unentitled_quality_is_refused() {
    let cancel = CancellationToken::new();
    let env = Harness::new(EnvOptions::default());
    env.gateway_state.lock().expect("gateway").options = (true, true, false);
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let default_source = env
        .provider
        .resolve_audio(&track(), None, &cancel)
        .await
        .expect("default quality");
    assert_eq!(default_source.codec_hint(), Some("mp3"));
    drop(default_source);
    assert_eq!(
        env.medium_requests()[0].json_body()["media"][0]["formats"][0]["format"],
        json!(QUALITY_MP3_320)
    );

    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("unentitled quality");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().to_lowercase().contains("entitled"));
    assert_eq!(env.medium_requests().len(), 1);

    let low_source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_MP3_128), &cancel)
        .await
        .expect("entitled lower quality");
    assert_eq!(low_source.codec_hint(), Some("mp3"));
    assert_eq!(
        env.medium_requests()[1].json_body()["media"][0]["formats"][0]["format"],
        json!(QUALITY_MP3_128)
    );
}

#[tokio::test]
async fn media_refusal_or_downgrade_is_refused_without_cdn_requests() {
    let cancel = CancellationToken::new();
    let env = Harness::new(EnvOptions::default());
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");

    env.media_state.lock().expect("media").format_override = Some(QUALITY_MP3_128);
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("downgraded format");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().contains("format_mismatch"));
    assert!(env.cdn_requests().is_empty());
    assert!(env.provider.is_authenticated());

    {
        let mut media = env.media_state.lock().expect("media");
        media.format_override = None;
        media.refuse = true;
    }
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("media refusal");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    let text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert!(!text.contains("synthetic-secret"));
    assert!(!text.contains("raw message"));
    assert!(text.contains("DATA_ERROR"));
    assert!(env.cdn_requests().is_empty());

    {
        let mut media = env.media_state.lock().expect("media");
        media.refuse = false;
        media.bad_source = true;
    }
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("host outside cdn allowlist");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    let text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert!(!text.contains("evil.test"));
    assert!(!text.contains(SYNTHETIC_MEDIA_SIGNATURE));
    assert!(env.cdn_requests().is_empty());
}

#[tokio::test]
async fn cdn_403_triggers_one_re_resolution_and_second_failure_is_unavailable() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    assert_eq!(env.medium_requests().len(), 1);

    env.cdn_state
        .reject_data
        .lock()
        .expect("reject")
        .push_back(403);
    let bytes = source
        .read_range(0, 16, &cancel)
        .await
        .expect("re-resolved read");
    assert_eq!(bytes, env.plain[..16]);
    assert_eq!(env.medium_requests().len(), 2);
    let cdn = env.cdn_requests();
    let data_paths: Vec<&str> = cdn.iter().skip(1).map(|seen| seen.path.as_str()).collect();
    assert_eq!(data_paths, vec!["/media/1", "/media/2"]);

    {
        let mut reject = env.cdn_state.reject_data.lock().expect("reject");
        reject.push_back(403);
        reject.push_back(410);
    }
    let error = source
        .read_range(0, 16, &cancel)
        .await
        .expect_err("second 403/410");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert_eq!(env.medium_requests().len(), 3);
    let text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert!(!text.contains(SYNTHETIC_MEDIA_SIGNATURE));
    assert!(!text.contains("/media/"));
    assert!(env.provider.is_authenticated());

    env.cdn_state
        .reject_data
        .lock()
        .expect("reject")
        .push_back(410);
    let bytes = source
        .read_range(0, 16, &cancel)
        .await
        .expect("410 re-resolution");
    assert_eq!(bytes, env.plain[..16]);
    assert_eq!(env.medium_requests().len(), 4);
}

#[tokio::test]
async fn cdn_concurrency_is_bounded_to_two_requests() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut sources = Vec::new();
    for _ in 0..3 {
        sources.push(
            env.provider
                .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
                .await
                .expect("resolve"),
        );
    }
    *env.cdn_state.delay_data.lock().expect("delay") = Some(Duration::from_millis(150));
    let barrier = Arc::new(Barrier::new(3));
    let expected = env.plain[..BLOCK_SIZE].to_vec();
    let mut tasks = Vec::new();
    for mut source in sources {
        let barrier = barrier.clone();
        let cancel = cancel.clone();
        let expected = expected.clone();
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            let bytes = source
                .read_range(0, BLOCK_SIZE, &cancel)
                .await
                .expect("concurrent read");
            assert_eq!(bytes, expected);
        }));
    }
    for task in tasks {
        task.await.expect("read task");
    }
    let max_active = env.cdn_state.max_active.load(Ordering::SeqCst);
    assert!(max_active <= 2, "max active CDN requests was {max_active}");
    let data_requests = env.cdn_requests().iter().skip(3).count();
    assert_eq!(data_requests, 3);
}

#[expect(
    clippy::too_many_lines,
    reason = "one scenario walks the report threshold, duplicate suppression and a new play"
)]
#[tokio::test]
async fn listen_report_is_sent_once_after_threshold_and_new_play_reports_again() {
    let env = Harness::new(EnvOptions {
        stream_len: LISTEN_THRESHOLD_READ,
        ..EnvOptions::default()
    });
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    let first = source.read_range(0, 1024, &cancel).await.expect("first");
    assert_eq!(first, env.plain[..1024]);
    let middle = source
        .read_range(1024, 60 * 1024, &cancel)
        .await
        .expect("middle");
    assert_eq!(middle, env.plain[1024..1024 + 60 * 1024]);
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        0
    );
    let crossing = source
        .read_range(1024 + 60 * 1024, 4096, &cancel)
        .await
        .expect("crossing threshold");
    assert_eq!(
        crossing,
        env.plain[1024 + 60 * 1024..1024 + 60 * 1024 + 4096]
    );
    wait_for_listen_calls(&env, 1).await;
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        1
    );

    let body = env
        .gateway_state
        .lock()
        .expect("gateway state")
        .log_listen_bodies[0]
        .clone();
    let params = &body["params"];
    assert_eq!(params["type"], json!(0));
    assert_eq!(params["lt"], json!(1));
    assert_eq!(params["media"]["id"], json!(TRACK_ID));
    assert_eq!(params["media"]["type"], json!("song"));
    assert_eq!(params["media"]["format"], json!(QUALITY_FLAC));
    assert_eq!(params["stat"]["next"], json!(true));
    let stream_id = params["stream_id"].as_str().expect("stream id").to_owned();
    assert_eq!(stream_id.len(), 36);
    assert_eq!(params["timestamp"], params["ts_listen"]);
    let timestamp = params["ts_listen"].as_i64().expect("timestamp");
    let now = unix_now();
    assert!(
        ((now - timestamp) - 1).abs() <= 3,
        "timestamp {timestamp} should be about one second before {now}"
    );

    let first_listen_request = env
        .gateway_requests()
        .into_iter()
        .find(|seen| seen.query_value("method") == Some("log.listen"))
        .expect("log.listen request");
    assert_eq!(first_listen_request.method, "POST");
    assert!(
        first_listen_request
            .header("cookie")
            .is_some_and(|cookie| cookie.contains(&format!("arl={ARL}")))
    );

    let again = source
        .read_range(0, 1024, &cancel)
        .await
        .expect("seek read");
    assert_eq!(again, env.plain[..1024]);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        1
    );

    let mut second_source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("new play");
    let second_full = second_source
        .read_range(0, LISTEN_THRESHOLD_READ, &cancel)
        .await
        .expect("new play read");
    assert_eq!(second_full, env.plain);
    wait_for_listen_calls(&env, 2).await;
    let bodies = env
        .gateway_state
        .lock()
        .expect("gateway state")
        .log_listen_bodies
        .clone();
    assert_eq!(bodies.len(), 2);
    let second_stream_id = bodies[1]["params"]["stream_id"]
        .as_str()
        .expect("stream id");
    assert_ne!(stream_id, second_stream_id);
    let listens = env
        .gateway_requests()
        .iter()
        .filter(|seen| seen.query_value("method") == Some("log.listen"))
        .count();
    assert_eq!(listens, 2);
}

#[tokio::test(flavor = "current_thread")]
async fn listen_report_failure_is_logged_without_identifiers_and_never_retried() {
    let env = Harness::new(EnvOptions {
        stream_len: LISTEN_THRESHOLD_READ,
        ..EnvOptions::default()
    });
    let cancel = CancellationToken::new();
    env.gateway_state.lock().expect("gateway").log_listen_status = Some(429);
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    let (capture, ()) = capture_logs();
    let full = source
        .read_range(0, LISTEN_THRESHOLD_READ, &cancel)
        .await
        .expect("playback continues");
    assert_eq!(full, env.plain);
    wait_for_listen_calls(&env, 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        1,
        "failed listen report must not be retried"
    );
    let again = source.read_range(0, 16, &cancel).await.expect("seek read");
    assert_eq!(again, env.plain[..16]);
    let logs = capture.text();
    assert!(
        logs.contains("listen report"),
        "expected a sanitised warning, got: {logs}"
    );
    for needle in [
        "3135556",
        "FLAC",
        ARL,
        API_TOKEN,
        SESSION_ID,
        SYNTHETIC_LICENSE,
        SYNTHETIC_TRACK_TOKEN,
        SYNTHETIC_MEDIA_SIGNATURE,
    ] {
        assert!(!logs.contains(needle), "logs leaked {needle}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn errors_and_logs_redact_key_signed_urls_arl_and_tokens() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    let (capture, ()) = capture_logs();
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    let debug_source = format!("{source:?}");
    let head = source.read_range(0, 100, &cancel).await.expect("read");
    assert_eq!(head, env.plain[..100]);
    env.cdn_state
        .malformed_content_range
        .store(true, Ordering::SeqCst);
    let error = source
        .read_range(0, 100, &cancel)
        .await
        .expect_err("corrupt stream");
    let error_text = format!("{error}: {:?}", std::error::Error::source(&error));
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);

    let logs = capture.text();
    assert!(
        logs.contains("deezer request"),
        "expected sanitised logs: {logs}"
    );
    assert!(
        logs.contains("deezer cdn request"),
        "expected cdn logs: {logs}"
    );
    for needle in [
        ARL,
        API_TOKEN,
        SESSION_ID,
        SYNTHETIC_LICENSE,
        SYNTHETIC_TRACK_TOKEN,
        SYNTHETIC_MEDIA_SIGNATURE,
        &hex(&env.master),
        &hex(&env.track_key),
        &env.cdn_base,
        &env.assets_base,
        "/media/1",
        "/app-web.synthetic.js",
    ] {
        assert!(!logs.contains(needle), "logs leaked {needle}");
        assert!(!error_text.contains(needle), "error leaked {needle}");
        assert!(
            !debug_source.contains(needle),
            "source debug leaked {needle}"
        );
    }
    assert!(!error_text.contains("127.0.0.1"));
}

#[tokio::test]
async fn auth_expiry_during_song_data_clears_session_without_retry() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    env.gateway_state.lock().expect("gateway").song_status = Some(401);
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("expired session");
    assert_eq!(error.kind(), ProviderErrorKind::AuthExpired);
    assert!(!error.to_string().contains(ARL));
    let methods: Vec<String> = env
        .gateway_requests()
        .iter()
        .filter_map(|seen| seen.query_value("method").map(str::to_owned))
        .collect();
    assert_eq!(methods, vec!["deezer.getUserData", "song.getData"]);
    assert!(env.medium_requests().is_empty());
    assert!(env.cdn_requests().is_empty());
    assert!(!env.provider.is_authenticated());
    assert!(
        env.store.has_credential(),
        "expiry keeps the stored credential"
    );

    env.gateway_state.lock().expect("gateway").song_status = None;
    let account = env
        .provider
        .account(&cancel)
        .await
        .expect("re-opened session from stored credential");
    assert_eq!(account.id, "4242");

    env.gateway_state
        .lock()
        .expect("gateway")
        .missing_song_token = true;
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("missing track token");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert!(env.medium_requests().is_empty());
}

#[tokio::test]
async fn media_auth_failure_is_unavailable_without_clearing_session_and_license_missing_is_refused()
{
    let cancel = CancellationToken::new();
    let env = Harness::new(EnvOptions::default());
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    env.media_state.lock().expect("media").status = Some(401);
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("media 401");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert_eq!(env.medium_requests().len(), 1);
    assert!(env.cdn_requests().is_empty());
    assert!(env.provider.is_authenticated());
    assert!(!error.to_string().contains("127.0.0.1"));

    env.media_state.lock().expect("media").status = None;
    let source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("media recovers");
    drop(source);
    assert_eq!(env.medium_requests().len(), 2);

    let env = Harness::new(EnvOptions::default());
    env.gateway_state.lock().expect("gateway").license_token = None;
    let error = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect_err("missing license token");
    assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
    assert!(error.to_string().to_lowercase().contains("licence"));
    let methods: Vec<String> = env
        .gateway_requests()
        .iter()
        .filter_map(|seen| seen.query_value("method").map(str::to_owned))
        .collect();
    assert_eq!(methods, vec!["deezer.getUserData"]);
    assert!(env.medium_requests().is_empty());
    assert!(env.cdn_requests().is_empty());
}

#[tokio::test]
async fn cdn_416_is_invalid_content_without_re_resolution() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    env.cdn_state
        .reject_data
        .lock()
        .expect("reject")
        .push_back(416);
    let error = source
        .read_range(0, 16, &cancel)
        .await
        .expect_err("416 range");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert_eq!(env.medium_requests().len(), 1);
    assert_eq!(env.cdn_requests().len(), 2);
    assert!(env.provider.is_authenticated());
}

#[tokio::test]
async fn stream_total_change_between_reads_is_invalid_content() {
    let env = Harness::new(EnvOptions::default());
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    env.cdn_state
        .total_override
        .store(env.plain.len() as u64 + 4096, Ordering::SeqCst);
    let error = source
        .read_range(0, 16, &cancel)
        .await
        .expect_err("changed total");
    assert_eq!(error.kind(), ProviderErrorKind::InvalidContent);
    assert!(error.to_string().contains("length changed"));
    assert_eq!(env.medium_requests().len(), 1);
}

#[tokio::test]
async fn unaligned_read_larger_than_chunk_limit_matches_plaintext() {
    let env = Harness::new(EnvOptions {
        stream_len: 140 * 1024 + 333,
        ..EnvOptions::default()
    });
    let cancel = CancellationToken::new();
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    let offset = 100usize;
    let length = 120 * 1024;
    let bytes = source
        .read_range(offset as u64, length, &cancel)
        .await
        .expect("multi-chunk read");
    assert_eq!(bytes, env.plain[offset..offset + length]);
    let cdn = env.cdn_requests();
    assert_eq!(cdn.len(), 3, "probe plus two bounded chunks");
    for request in cdn.iter().skip(1) {
        let range = request.header("range").expect("range header");
        let (start, end) = parse_range_for_test(range);
        assert_eq!(
            start % BLOCK_SIZE as u64,
            0,
            "range {range} must be aligned"
        );
        assert!(
            end - start < 64 * 1024,
            "range {range} exceeds the chunk bound"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn stalled_listen_report_does_not_block_clear_session() {
    let env = Harness::new(EnvOptions {
        stream_len: LISTEN_THRESHOLD_READ,
        ..EnvOptions::default()
    });
    let cancel = CancellationToken::new();
    env.gateway_state.lock().expect("gateway").log_listen_delay = Some(Duration::from_millis(400));
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    let full = source
        .read_range(0, LISTEN_THRESHOLD_READ, &cancel)
        .await
        .expect("playback");
    assert_eq!(full, env.plain);
    wait_for_gateway_method(&env, "log.listen").await;
    tokio::time::timeout(Duration::from_millis(150), env.provider.clear_session())
        .await
        .expect("clear session must not wait for the listen report");
    assert!(!env.provider.is_authenticated());
    wait_for_listen_calls(&env, 1).await;
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        1
    );
    assert!(!env.provider.is_authenticated());
}

#[tokio::test]
async fn listen_report_auth_failure_clears_session_via_epoch() {
    let env = Harness::new(EnvOptions {
        stream_len: LISTEN_THRESHOLD_READ,
        ..EnvOptions::default()
    });
    let cancel = CancellationToken::new();
    env.gateway_state.lock().expect("gateway").log_listen_status = Some(401);
    env.provider
        .set_session_key(&env.master, &cancel)
        .await
        .expect("manual key");
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("resolve");
    let full = source
        .read_range(0, LISTEN_THRESHOLD_READ, &cancel)
        .await
        .expect("playback");
    assert_eq!(full, env.plain);
    wait_for_listen_calls(&env, 1).await;
    wait_for_deauth(&env).await;
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        1
    );
    assert!(
        env.store.has_credential(),
        "auth expiry of a listen report keeps the stored credential"
    );
}

#[tokio::test]
async fn runtime_key_matcher_skips_decoy_arrays_before_pinned_key() {
    let env = Harness::new(EnvOptions::default());
    let decoy = synthetic_master(b"deezly playback decoy synthetic seed");
    let bundle = format!(
        "{}{}",
        synthetic_bundle(&decoy),
        synthetic_bundle(&env.master)
    );
    env.assets_state.lock().expect("assets").bundle = bundle;
    let cancel = CancellationToken::new();
    let mut source = env
        .provider
        .resolve_audio(&track(), Some(QUALITY_FLAC), &cancel)
        .await
        .expect("pinned key among decoys");
    let head = source.read_range(0, 64, &cancel).await.expect("read");
    assert_eq!(head, env.plain[..64]);
    assert_eq!(env.asset_requests().len(), 2);
}

fn contract_fixtures() -> ContractFixtures {
    ContractFixtures {
        search_query: "synthetic".to_owned(),
        track_id: track(),
        album_id: deezly_domain::ids::AlbumId::new("7"),
        artist_id: deezly_domain::ids::ArtistId::new("8"),
        playlist_id: deezly_domain::ids::PlaylistId::new("9"),
        quality_id: QUALITY_FLAC.to_owned(),
    }
}

#[tokio::test]
async fn deezer_provider_passes_the_shared_contract_against_httpmock() {
    let env = Harness::new(EnvOptions::default());
    let fixtures = contract_fixtures();
    run_contract(&env.provider, &fixtures)
        .await
        .expect("shared contract");

    let allowed_gateway: BTreeSet<&str> = [
        "deezer.getUserData",
        "deezer.pageProfile",
        "playlist.getSongs",
        "playlist.create",
        "playlist.update",
        "playlist.delete",
        "favorite_song.add",
        "favorite_song.remove",
        "song.getData",
        "log.listen",
    ]
    .into_iter()
    .collect();
    for seen in env.gateway_requests() {
        let method = seen.query_value("method").expect("gateway method");
        assert!(
            allowed_gateway.contains(method),
            "unexpected gateway method {method}"
        );
        assert_eq!(seen.path, "/ajax/gw-light.php");
    }
    let allowed_public: BTreeSet<&str> = [
        "/search",
        "/artist/8",
        "/album/7",
        "/track/3135556",
        "/playlist/9",
        "/playlist/9/tracks",
    ]
    .into_iter()
    .collect();
    let public = env.seen_public.lock().expect("public log").clone();
    assert!(!public.is_empty());
    for seen in &public {
        assert!(
            allowed_public.contains(seen.path.as_str()),
            "unexpected public path {}",
            seen.path
        );
        assert!(seen.header("cookie").is_none());
    }
    let media = env.medium_requests();
    assert_eq!(media.len(), 1);
    for seen in &media {
        assert_eq!(seen.path, "/v1/get_url");
        assert!(seen.header("cookie").is_none());
        let body = seen.json_body();
        let keys: BTreeSet<&str> = body
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            ["license_token", "media", "track_tokens"]
                .into_iter()
                .collect()
        );
    }
    for seen in env.asset_requests() {
        assert!(
            matches!(seen.path.as_str(), "/explore/" | "/app-web.synthetic.js"),
            "unexpected asset path {}",
            seen.path
        );
        assert!(seen.header("cookie").is_none());
    }
    for seen in env.cdn_requests() {
        assert!(seen.path.starts_with("/media/"));
        assert!(seen.header("cookie").is_none());
        assert!(seen.header("authorization").is_none());
    }
    assert_eq!(
        env.gateway_state
            .lock()
            .expect("gateway state")
            .log_listen_calls,
        0
    );
}

#[tokio::test]
async fn deezer_provider_passes_the_fault_contract_against_httpmock() {
    let fixtures = contract_fixtures();
    let keepers: Arc<Mutex<Vec<ServerGuard>>> = Arc::new(Mutex::new(Vec::new()));
    let factory_keepers = keepers.clone();
    let result = run_fault_contract(
        move |spec| {
            let harness = Harness::new(EnvOptions {
                connect_timeout: Duration::from_millis(100),
                request_timeout: Duration::from_millis(150),
                ..EnvOptions::default()
            });
            match spec {
                FaultSpec::Timeout => {
                    harness.public_state.lock().expect("public").fault = Some(PublicFault::Timeout);
                }
                FaultSpec::RateLimit { .. } => {
                    harness.public_state.lock().expect("public").fault =
                        Some(PublicFault::RateLimit);
                }
                FaultSpec::AuthExpired => {
                    harness.public_state.lock().expect("public").fault =
                        Some(PublicFault::AuthExpired);
                }
                FaultSpec::InvalidContent => {
                    harness.public_state.lock().expect("public").fault =
                        Some(PublicFault::InvalidJson);
                }
                FaultSpec::StreamFailure => {
                    harness
                        .cdn_state
                        .malformed_content_range
                        .store(true, Ordering::SeqCst);
                }
            }
            let (provider, guard) = harness.split();
            factory_keepers.lock().expect("keepers").push(guard);
            let provider: Box<dyn MusicProvider> = Box::new(provider);
            provider
        },
        &fixtures,
    )
    .await;
    result.expect("fault contract");
    assert_eq!(keepers.lock().expect("keepers").len(), 5);
}
