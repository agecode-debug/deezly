//! Live verification workflow for the isolated M3 Deezer probe.
//! Every transcript line is built from whitelisted, non-secret values:
//! statuses, booleans, field names, lengths, counts, host names, error codes
//! and the public SHA-256 fingerprint of the runtime key. No ARL, token,
//! user id, e-mail, title, signed URL, audio byte or key byte is printed.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::audio::{self, SecretBuffer};
use crate::crypto::{self, MasterKey};
use crate::gateway::{
    CdnResponse, Gateway, GwError, MAX_CDN_BYTES, MEDIA_URL, MediaCallError, MediaGrant,
    MediaUrlCheck, SignedSource, classify_media_url, envelope_error, sanitize_host, value_as_bool,
    value_to_i64,
};
use crate::http::{allowed_cdn_host, build_client, probe_rate_limiter};
use crate::key;
use crate::report::Recorder;

/// Probe options parsed from the command line.
pub struct Config {
    /// M3-R2 approval for the bounded account writes.
    pub allow_writes: bool,
    /// Known track used for metadata, playback and favourites checks.
    pub track_id: i64,
    /// Also fetch, decrypt and strictly decode the complete track in memory
    /// (M3-R1 full-track live check; read-only, bounded to 64 MiB).
    pub full_track: bool,
}

struct Session {
    user_id: i64,
    loved_tracks_id: Option<i64>,
    license_token: Option<Zeroizing<String>>,
    web_streaming: bool,
    web_hq: bool,
    web_lossless: bool,
}

/// Runs every live check, stopping early on a guardrail finding or a
/// cancellation request at a safe boundary.
pub async fn run(
    recorder: &mut Recorder,
    config: &Config,
    arl: Zeroizing<String>,
    cancel: &AtomicBool,
) {
    if is_cancelled(cancel) {
        return;
    }
    let client = match build_client() {
        Ok(client) => client,
        Err(detail) => {
            recorder.fail("http.client", &detail);
            return;
        }
    };
    let arl_length = arl.len();
    let arl_hex = arl.bytes().all(|byte| byte.is_ascii_hexdigit());
    let limiter = probe_rate_limiter();
    let mut gateway = Gateway::new(client, limiter, arl);

    recorder.section("Environment");
    recorder.info(
        "credential.shape",
        &format!(
            "arl_length={arl_length} expected_length_ok={} arl_hex={arl_hex}",
            arl_length == 192
        ),
    );
    recorder.info(
        "probe",
        &format!(
            "track_id={} allow_writes={} rate_limit=1_per_s burst=5",
            config.track_id, config.allow_writes
        ),
    );
    recorder.gap(
        "rate_limit.responses",
        "not provoked: guardrail forbids deliberately triggering HTTP 429/503",
    );

    recorder.section("Public API");
    public_api_checks(&gateway, recorder, config.track_id).await;
    if is_cancelled(cancel) {
        return;
    }

    recorder.section("Session");
    let Some(session) = session_checks(&mut gateway, recorder).await else {
        return;
    };
    if is_cancelled(cancel) {
        return;
    }

    recorder.section("Account library reads");
    let (favourites, track_token) =
        library_checks(&mut gateway, recorder, &session, config.track_id).await;
    if is_cancelled(cancel) {
        return;
    }

    recorder.section("Playback path");
    let master = key_checks(&gateway, recorder).await;
    if recorder.findings() > 0 || is_cancelled(cancel) {
        return;
    }
    let track_token = track_token.as_ref().map(|token| token.as_str());
    let grant = media_checks(&mut gateway, recorder, &session, track_token).await;
    if recorder.findings() > 0 || is_cancelled(cancel) {
        if config.full_track {
            recorder.fail(
                "playback.full_track",
                "skipped: run stopped before playback checks",
            );
        }
        return;
    }
    let listen_format = grant.as_ref().map(|media| media.format.clone());
    if let Some(grant) = grant.as_ref() {
        playback_checks(
            &gateway,
            recorder,
            master.as_ref(),
            grant,
            config.track_id,
            config.full_track,
        )
        .await;
    } else {
        recorder.gap("cdn.range", "skipped: no media grant available");
        recorder.gap("decrypt.layout", "skipped: no media grant available");
        recorder.gap("decrypt.seek_align", "skipped: no media grant available");
        if config.full_track {
            recorder.fail("playback.full_track", "skipped: no media grant available");
        }
    }
    if recorder.findings() > 0 || is_cancelled(cancel) {
        return;
    }

    recorder.section("Account writes (M3-R2)");
    writes_checks(
        &mut gateway,
        recorder,
        config,
        &session,
        favourites.as_ref(),
        listen_format.as_deref(),
        cancel,
    )
    .await;
}

fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::SeqCst)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn tri(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "unknown",
    }
}

/// Keeps a short alphanumeric label from server data (never a message/URL).
fn safe_token(value: &str) -> String {
    let cleaned: String = value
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

async fn public_api_checks(gateway: &Gateway, recorder: &mut Recorder, track_id: i64) {
    match gateway.public_get_json(&format!("/track/{track_id}")).await {
        Ok(value) => {
            if let Some((code, kind)) = envelope_error(&value) {
                recorder.gap(
                    "public.track",
                    &format!("unavailable error_present=true error_code={code} error_kind={kind}"),
                );
            } else {
                let id_matches = value.get("id").and_then(value_to_i64) == Some(track_id);
                let title_present = value
                    .get("title")
                    .and_then(Value::as_str)
                    .is_some_and(|title| !title.is_empty());
                if id_matches && title_present {
                    recorder.ok(
                        "public.track",
                        "host=api.deezer.com status=200 id_matches=true title_present=true",
                    );
                } else {
                    recorder.fail(
                        "public.track",
                        &format!(
                            "host=api.deezer.com id_matches={id_matches} title_present={title_present}"
                        ),
                    );
                }
            }
        }
        Err(error) => recorder.gap("public.track", &format!("unavailable {}", error.detail())),
    }
    match gateway.public_get_json("/search?q=deezer&limit=1").await {
        Ok(value) => {
            if let Some((code, kind)) = envelope_error(&value) {
                recorder.gap(
                    "public.search",
                    &format!("unavailable error_present=true error_code={code} error_kind={kind}"),
                );
            } else {
                match value.get("data").and_then(Value::as_array) {
                    Some(items) => recorder.ok(
                        "public.search",
                        &format!(
                            "host=api.deezer.com status=200 data_array=true count={}",
                            items.len()
                        ),
                    ),
                    None => recorder.fail("public.search", "host=api.deezer.com data_array=false"),
                }
            }
        }
        Err(error) => recorder.gap("public.search", &format!("unavailable {}", error.detail())),
    }
}

fn positive_user_id(value: &Value) -> Option<i64> {
    value
        .pointer("/results/USER/USER_ID")
        .and_then(value_to_i64)
        .filter(|id| *id > 0)
}

fn should_retry_user_data(value: &Value, session_cookie_count: usize) -> bool {
    positive_user_id(value).is_none() && envelope_error(value).is_none() && session_cookie_count > 0
}

async fn session_checks(gateway: &mut Gateway, recorder: &mut Recorder) -> Option<Session> {
    match gateway.login_surface().await {
        Ok(value) => {
            let error = envelope_error(&value);
            let error_present = error.is_some();
            let error_code = error
                .as_ref()
                .map_or("none".to_string(), |(code, _)| code.clone());
            let error_kind = error
                .as_ref()
                .map_or("none".to_string(), |(_, kind)| kind.clone());
            let anonymous_id = value
                .pointer("/results/USER/USER_ID")
                .and_then(value_to_i64);
            let anonymous_id_zero = anonymous_id.is_some_and(|id| id <= 0);
            let auth_error = error_present && (error_code == "4" || error_kind == "auth");
            if anonymous_id_zero || auth_error {
                recorder.ok(
                    "session.expiry_signal",
                    &format!(
                        "anonymous_error_present={error_present} anonymous_error_code={error_code} anonymous_error_kind={error_kind} anonymous_user_id_zero={anonymous_id_zero}"
                    ),
                );
            } else {
                recorder.gap(
                    "session.expiry_signal",
                    &format!(
                        "anonymous observation is neither a zero user id nor an auth error: anonymous_error_present={error_present} anonymous_error_code={error_code} anonymous_error_kind={error_kind} anonymous_user_id_present={}",
                        anonymous_id.is_some()
                    ),
                );
            }
        }
        Err(GwError::Status(status)) if status == 401 || status == 403 => {
            recorder.ok(
                "session.expiry_signal",
                &format!("anonymous_http_status={status} anonymous_error_present=true"),
            );
        }
        Err(GwError::Status(status)) => {
            recorder.fail(
                "session.expiry_signal",
                &format!("anonymous_http_status={status} not an auth signal"),
            );
        }
        Err(error) => {
            recorder.fail("session.expiry_signal", &error.detail());
        }
    }

    let mut value = match gateway.get_user_data().await {
        Ok(value) => value,
        Err(error) => {
            recorder.fail("session.user_data", &error.detail());
            return None;
        }
    };
    let mut user_id = positive_user_id(&value);
    if should_retry_user_data(&value, gateway.session_cookie_count()) {
        recorder.info(
            "session.retry",
            "reason=anonymous_user_id retried_with_session_cookie=true retries=1",
        );
        value = match gateway.get_user_data().await {
            Ok(value) => value,
            Err(error) => {
                recorder.fail("session.user_data", &error.detail());
                return None;
            }
        };
        user_id = positive_user_id(&value);
    }
    if let Some((code, kind)) = envelope_error(&value) {
        recorder.fail(
            "session.user_data",
            &format!("authenticated=false error_present=true error_code={code} error_kind={kind}"),
        );
        return None;
    }
    let results = value.get("results");
    let user = results.and_then(|results| results.get("USER"));
    let Some(user_id) = user_id else {
        let check_form_present = results
            .and_then(|results| results.get("checkForm"))
            .and_then(Value::as_str)
            .is_some_and(|token| !token.is_empty());
        recorder.fail(
            "session.user_data",
            &format!(
                "authenticated=false error_present=false user_id_positive=false results_present={} user_present={} check_form_present={check_form_present} gateway_session_cookies={} sid_cookie_present={}",
                results.is_some(),
                user.is_some(),
                gateway.session_cookie_count(),
                gateway.has_session_cookie("sid")
            ),
        );
        return None;
    };

    let options = user.and_then(|user| user.get("OPTIONS"));
    let bool_option = |name: &str| {
        options
            .and_then(|options| options.get(name))
            .and_then(value_as_bool)
    };
    let web_streaming_flag = bool_option("web_streaming");
    let web_hq_flag = bool_option("web_hq");
    let web_lossless_flag = bool_option("web_lossless");
    let ads_audio_flag = bool_option("ads_audio");
    let too_many_devices_flag = bool_option("too_many_devices");

    let check_form = results
        .and_then(|results| results.get("checkForm"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty());
    if let Some(token) = check_form {
        gateway.set_api_token(token);
    }
    let user_token_present = user
        .and_then(|user| user.get("USER_TOKEN"))
        .and_then(Value::as_str)
        .is_some_and(|token| !token.is_empty());
    let loved_tracks_id = user
        .and_then(|user| user.get("LOVEDTRACKS_ID"))
        .and_then(value_to_i64)
        .filter(|id| *id > 0);
    let url_media = results
        .and_then(|results| results.get("URL_MEDIA"))
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty());
    recorder.ok(
        "session.user_data",
        &format!(
            "authenticated=true user_id_positive=true user_token_present={user_token_present} check_form_present={} loved_tracks_present={} url_media_present={}",
            check_form.is_some(),
            loved_tracks_id.is_some(),
            url_media.is_some()
        ),
    );

    let offer = results
        .and_then(|results| results.get("OFFER_NAME"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|offer| !offer.is_empty());
    let offer_class = match offer {
        Some(offer) => {
            let lower = offer.to_ascii_lowercase();
            if lower.contains("free") || lower.contains("ads") {
                "free"
            } else {
                "paid"
            }
        }
        None => "unknown",
    };
    if offer_class == "paid" {
        recorder.ok("plan.paid", "offer_class=paid offer_name_present=true");
    } else {
        recorder.fail(
            "plan.paid",
            &format!(
                "offer_class={offer_class} offer_name_present={}",
                offer.is_some()
            ),
        );
        return None;
    }

    match url_media {
        Some(raw) => match classify_media_url(raw) {
            MediaUrlCheck::Accepted { shape, host } => {
                let endpoint = MEDIA_URL.trim_start_matches("https://");
                recorder.ok(
                    "endpoint.media_url",
                    &format!(
                        "host={host} scheme_https=true url_media_path_kind={} media_call_endpoint={endpoint}",
                        shape.label()
                    ),
                );
            }
            MediaUrlCheck::Rejected {
                host,
                https,
                host_matches,
                path_kind,
            } => {
                recorder.finding(
                    "endpoint.media_url",
                    &format!(
                        "observed host={host} scheme_https={https} host_matches={host_matches} path_kind={path_kind} differs from the allowed {MEDIA_URL}"
                    ),
                );
                return None;
            }
        },
        None => recorder.gap(
            "endpoint.media_url",
            "URL_MEDIA absent; default media.deezer.com/v1/get_url used",
        ),
    }

    let field_names = [
        "web_streaming",
        "web_hq",
        "web_lossless",
        "license_token",
        "expiration_timestamp",
        "license_country",
        "audio_quality_default_preset",
        "too_many_devices",
        "ads_audio",
    ];
    let mut present = Vec::new();
    let mut missing = Vec::new();
    for name in field_names {
        let field = options.and_then(|options| options.get(name));
        let is_present = field.is_some_and(|value| match value {
            Value::Null => false,
            Value::String(text) => !text.is_empty(),
            _ => true,
        });
        if is_present {
            present.push(name);
        } else {
            missing.push(name);
        }
    }
    if missing.is_empty() {
        recorder.ok(
            "entitlement.fields",
            &format!("present={}", present.join(",")),
        );
    } else {
        recorder.fail(
            "entitlement.fields",
            &format!(
                "present={} missing={}",
                present.join(","),
                missing.join(",")
            ),
        );
    }

    let license_token = options
        .and_then(|options| options.get("license_token"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(|token| Zeroizing::new(token.to_string()));
    let expiration = options
        .and_then(|options| options.get("expiration_timestamp"))
        .and_then(value_to_i64);
    let now = unix_now();
    let expiry_future = expiration.map(|timestamp| timestamp > now);
    recorder.info(
        "entitlement.values",
        &format!(
            "web_streaming={} web_hq={} web_lossless={} ads_audio={} too_many_devices={} license_expiry_future={}",
            tri(web_streaming_flag),
            tri(web_hq_flag),
            tri(web_lossless_flag),
            tri(ads_audio_flag),
            tri(too_many_devices_flag),
            tri(expiry_future)
        ),
    );
    if expiry_future == Some(false) {
        recorder.gap(
            "entitlement.expiry",
            "license expiration_timestamp is not in the future; media call may refuse",
        );
    }

    let web_streaming = web_streaming_flag.unwrap_or(false);
    let web_hq = web_hq_flag.unwrap_or(false);
    let web_lossless = web_lossless_flag.unwrap_or(false);
    if !(web_streaming || web_hq || web_lossless) {
        recorder.fail(
            "entitlement.playback",
            "web_streaming=false web_hq=false web_lossless=false",
        );
        return None;
    }
    recorder.ok(
        "entitlement.playback",
        &format!("web_streaming={web_streaming} web_hq={web_hq} web_lossless={web_lossless}"),
    );

    Some(Session {
        user_id,
        loved_tracks_id,
        license_token,
        web_streaming,
        web_hq,
        web_lossless,
    })
}

fn parse_song_ids(results: &Value) -> Result<BTreeSet<i64>, String> {
    let items = results
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "shape_expected=results.data".to_string())?;
    let mut ids = BTreeSet::new();
    for item in items {
        let id = item
            .get("SNG_ID")
            .and_then(value_to_i64)
            .ok_or_else(|| "shape_expected=data[].SNG_ID".to_string())?;
        ids.insert(id);
    }
    Ok(ids)
}

async fn read_favourite_ids(gateway: &mut Gateway, loved_id: i64) -> Result<BTreeSet<i64>, String> {
    let value = gateway
        .playlist_songs(loved_id, -1)
        .await
        .map_err(|error| error.detail())?;
    if let Some((code, kind)) = envelope_error(&value) {
        return Err(format!(
            "error_present=true error_code={code} error_kind={kind}"
        ));
    }
    let results = value.get("results").cloned().unwrap_or(Value::Null);
    parse_song_ids(&results)
}

async fn library_checks(
    gateway: &mut Gateway,
    recorder: &mut Recorder,
    session: &Session,
    track_id: i64,
) -> (Option<BTreeSet<i64>>, Option<Zeroizing<String>>) {
    let mut favourite_ids = None;
    let mut track_token = None;

    for tab in ["playlists", "artists"] {
        let item = format!("library.{tab}");
        match gateway.page_profile(session.user_id, tab, -1).await {
            Ok(value) => {
                if let Some((code, kind)) = envelope_error(&value) {
                    recorder.fail(
                        &item,
                        &format!("error_present=true error_code={code} error_kind={kind}"),
                    );
                } else {
                    let pointer = format!("/results/TAB/{tab}/data");
                    match value.pointer(&pointer).and_then(Value::as_array) {
                        Some(items) => recorder.ok(
                            &item,
                            &format!("tab={tab} data_array=true count={}", items.len()),
                        ),
                        None => recorder.fail(
                            &item,
                            &format!(
                                "tab={tab} data_array=false shape_expected=results.TAB.{tab}.data"
                            ),
                        ),
                    }
                }
            }
            Err(error) => recorder.fail(&item, &error.detail()),
        }
    }

    match session.loved_tracks_id {
        Some(loved_id) => match gateway.playlist_songs(loved_id, -1).await {
            Ok(value) => {
                if let Some((code, kind)) = envelope_error(&value) {
                    recorder.fail(
                        "library.favourites",
                        &format!("error_present=true error_code={code} error_kind={kind}"),
                    );
                } else {
                    let results = value.get("results").cloned().unwrap_or(Value::Null);
                    match parse_song_ids(&results) {
                        Ok(ids) => {
                            recorder.ok(
                                "library.favourites",
                                &format!("data_array=true count={} ids_parsed=true", ids.len()),
                            );
                            favourite_ids = Some(ids);
                        }
                        Err(error) => recorder.fail("library.favourites", &error),
                    }
                }
            }
            Err(error) => recorder.fail("library.favourites", &error.detail()),
        },
        None => recorder.fail("library.favourites", "loved_tracks_id_present=false"),
    }

    match gateway.song_data(track_id).await {
        Ok(value) => {
            if let Some((code, kind)) = envelope_error(&value) {
                recorder.fail(
                    "library.song_data",
                    &format!("error_present=true error_code={code} error_kind={kind}"),
                );
            } else {
                let results = value.get("results");
                let token = results
                    .and_then(|results| results.get("TRACK_TOKEN"))
                    .and_then(Value::as_str)
                    .filter(|token| !token.is_empty());
                let fallback_present = results
                    .and_then(|results| results.get("FALLBACK"))
                    .is_some_and(|value| !value.is_null());
                let gain_present = results
                    .and_then(|results| results.get("GAIN"))
                    .is_some_and(|value| !value.is_null());
                match token {
                    Some(token) => {
                        track_token = Some(Zeroizing::new(token.to_string()));
                        recorder.ok(
                            "library.song_data",
                            &format!(
                                "track_token_present=true fallback_present={fallback_present} gain_present={gain_present}"
                            ),
                        );
                    }
                    None => recorder.fail(
                        "library.song_data",
                        &format!(
                            "track_token_present=false fallback_present={fallback_present} gain_present={gain_present}"
                        ),
                    ),
                }
            }
        }
        Err(error) => recorder.fail("library.song_data", &error.detail()),
    }

    (favourite_ids, track_token)
}

async fn key_checks(gateway: &Gateway, recorder: &mut Recorder) -> Option<MasterKey> {
    let html = match gateway
        .fetch_text(crate::gateway::EXPLORE_URL, 4 * 1024 * 1024)
        .await
    {
        Ok(html) => html,
        Err(detail) => {
            recorder.fail(
                "key.bundle",
                &format!("explore_fetch_failed detail={detail}"),
            );
            return None;
        }
    };
    let urls = key::find_app_web_bundle_urls(&html);
    if urls.is_empty() {
        recorder.fail("key.bundle", "app_web_bundle_urls_found=0");
        return None;
    }
    let mut allowed = Vec::new();
    let mut skipped_hosts = Vec::new();
    let mut skipped = 0usize;
    for url in &urls {
        match reqwest::Url::parse(url) {
            Ok(parsed) => match allowed_cdn_host(&parsed) {
                Some(host) => allowed.push((url.clone(), host)),
                None => {
                    skipped += 1;
                    if let Some(host) = parsed.host_str() {
                        skipped_hosts.push(sanitize_host(host));
                    }
                }
            },
            Err(_) => skipped += 1,
        }
    }
    if allowed.is_empty() {
        recorder.fail(
            "key.bundle",
            &format!(
                "app_web_bundle_urls_found={} allowed_https_deezer_asset_hosts=0 skipped={skipped} skipped_hosts={}",
                urls.len(),
                skipped_hosts.join(",")
            ),
        );
        return None;
    }
    let mut errors = Vec::new();
    for (index, (url, host)) in allowed.iter().take(8).enumerate() {
        match gateway.fetch_text(url, 64 * 1024 * 1024).await {
            Ok(bundle) => match key::extract_master_key(&bundle) {
                Ok(extraction) => {
                    let fingerprint = extraction.master.fingerprint_sha256();
                    recorder.ok(
                        "key.extraction",
                        &format!(
                            "fingerprint_sha256={fingerprint} first_half_matches={} second_half_matches={} bundle_host={} bundle_bytes={} candidate_index={} candidates={} skipped_outside_hosts={skipped}",
                            extraction.first_half_matches,
                            extraction.second_half_matches,
                            host,
                            bundle.len(),
                            index + 1,
                            allowed.len()
                        ),
                    );
                    return Some(extraction.master);
                }
                Err(error) => errors.push(format!("candidate_{}=match_miss:{error}", index + 1)),
            },
            Err(detail) => errors.push(format!("candidate_{}=fetch:{detail}", index + 1)),
        }
    }
    recorder.fail(
        "key.extraction",
        &format!(
            "bundle_candidates={} skipped_outside_hosts={skipped} attempts=[{}]",
            allowed.len(),
            errors.join("; ")
        ),
    );
    None
}

async fn media_checks(
    gateway: &mut Gateway,
    recorder: &mut Recorder,
    session: &Session,
    track_token: Option<&str>,
) -> Option<MediaGrant> {
    let Some(license_token) = session.license_token.as_ref().map(|token| token.as_str()) else {
        recorder.fail("media.get_url", "license_token_present=false");
        return None;
    };
    let Some(track_token) = track_token else {
        recorder.fail("media.get_url", "track_token_present=false");
        return None;
    };

    let mut qualities = Vec::new();
    if session.web_streaming {
        qualities.push("MP3_128");
    }
    if session.web_hq {
        qualities.push("MP3_320");
    }
    if session.web_lossless {
        qualities.push("FLAC");
    }
    if qualities.is_empty() {
        recorder.fail("media.get_url", "entitled_formats=0");
        return None;
    }

    let now = unix_now();
    let mut chosen: Option<MediaGrant> = None;
    let mut granted = 0usize;
    let mut refusals = Vec::new();

    for format in &qualities {
        let item = format!("media.get_url.{format}");
        match gateway.get_media(license_token, track_token, format).await {
            Ok(grant) => {
                if grant.cipher != "BF_CBC_STRIPE" || grant.media_type != "FULL" {
                    recorder.finding(
                        &item,
                        &format!(
                            "media_type={} cipher={} format={} differs from FULL/BF_CBC_STRIPE",
                            safe_token(&grant.media_type),
                            safe_token(&grant.cipher),
                            safe_token(&grant.format)
                        ),
                    );
                    return None;
                }
                let mut invalid_sources = 0usize;
                let mut rejected_hosts = Vec::new();
                let mut first_host = String::from("none");
                for source in &grant.sources {
                    match source.inspect() {
                        Ok(host) => {
                            if first_host == "none" {
                                first_host = host;
                            }
                        }
                        Err(rejection) => {
                            invalid_sources += 1;
                            rejected_hosts
                                .push(format!("{}({})", rejection.host, rejection.reason));
                        }
                    }
                }
                if invalid_sources > 0 {
                    recorder.finding(
                        &item,
                        &format!(
                            "sources_outside_https_deezer_cdn={invalid_sources} total_sources={} observed_hosts={}",
                            grant.sources.len(),
                            rejected_hosts.join(",")
                        ),
                    );
                    return None;
                }
                let expires_future = grant.exp.map(|expiry| expiry > now);
                let nbf_allows_now = grant.nbf.map(|not_before| not_before <= now + 60);
                let format_matches = grant.format == *format;
                let usable = format_matches
                    && expires_future != Some(false)
                    && nbf_allows_now != Some(false);
                let details = format!(
                    "media_type=FULL cipher=BF_CBC_STRIPE requested_format={format} returned_format={} format_matches={format_matches} sources={} source_host={first_host} nbf_present={} nbf_allows_now={} exp_present={} expires_future={}",
                    safe_token(&grant.format),
                    grant.sources.len(),
                    grant.nbf.is_some(),
                    tri(nbf_allows_now),
                    grant.exp.is_some(),
                    tri(expires_future)
                );
                if usable {
                    granted += 1;
                    recorder.ok(&item, &details);
                    chosen = Some(grant);
                } else {
                    recorder.fail(&item, &format!("{details} usable=false"));
                }
            }
            Err(MediaCallError::Refused(error)) => {
                refusals.push(format!(
                    "{format}=refused(code={},kind={})",
                    error.code, error.kind
                ));
                recorder.gap(
                    &item,
                    &format!(
                        "refused_by_media_endpoint code={} kind={}",
                        error.code, error.kind
                    ),
                );
            }
            Err(error) => {
                recorder.fail(&item, &error.detail());
            }
        }
    }
    if granted == 0 {
        recorder.fail(
            "media.get_url",
            &format!(
                "granted_formats=0 requested_formats={} refusals={}",
                qualities.len(),
                refusals.join(",")
            ),
        );
    }
    chosen
}

async fn playback_checks(
    gateway: &Gateway,
    recorder: &mut Recorder,
    master: Option<&MasterKey>,
    grant: &MediaGrant,
    track_id: i64,
    full_track: bool,
) {
    const PREFIX_LEN: usize = 128 * 1024;
    const REQUESTED_SEEK: u64 = 6_144;
    let (aligned_start, aligned_block, dropped_prefix) = crypto::stripe_align(REQUESTED_SEEK);
    let seek_end = aligned_start + crypto::STRIPE_SPAN - 1;

    let Some(source) = grant.sources.first() else {
        recorder.fail("cdn.range", "source_count=0");
        if full_track {
            recorder.fail("playback.full_track", "skipped: source_count=0");
        }
        return;
    };
    let prefix_end = (PREFIX_LEN as u64) - 1;
    let prefix = match gateway.cdn_range(source, 0, prefix_end).await {
        Ok(response) => response,
        Err(detail) => {
            recorder.fail("cdn.range", &format!("request_failed detail={detail}"));
            recorder.gap("decrypt.layout", "skipped: CDN range failed");
            recorder.gap("decrypt.seek_align", "skipped: CDN range failed");
            if full_track {
                recorder.fail("playback.full_track", "skipped: CDN range failed");
            }
            return;
        }
    };
    record_range(recorder, "cdn.range", &prefix);
    let prefix_total = prefix.total;
    let received = prefix.bytes.len();
    if received < seek_end as usize + 1 {
        recorder.gap(
            "decrypt.layout",
            &format!(
                "prefix_too_short bytes={received} needed_at_least={}",
                seek_end + 1
            ),
        );
        recorder.gap("decrypt.seek_align", "skipped: prefix too short");
        if full_track {
            recorder.fail(
                "playback.full_track",
                &format!("skipped: prefix_too_short bytes={received}"),
            );
        }
        return;
    }
    let mut cipher_prefix = prefix.bytes;
    if cipher_prefix.len() > PREFIX_LEN {
        cipher_prefix.truncate(PREFIX_LEN);
    }

    let seek = gateway.cdn_range(source, aligned_start, seek_end).await;
    let mut seek_bytes: Option<Vec<u8>> = None;
    match seek {
        Ok(response) => {
            let matches = response.range_matches();
            let length = response.bytes.len();
            if matches && length == crypto::STRIPE_SPAN as usize {
                recorder.ok(
                    "cdn.seek_range",
                    &format!(
                        "host={} status={} requested={aligned_start}-{seek_end} content_range_present=true range_matches=true received_bytes={length} cookie_sent=false",
                        response.host, response.status
                    ),
                );
                seek_bytes = Some(response.bytes);
            } else {
                recorder.fail(
                    "cdn.seek_range",
                    &format!(
                        "host={} status={} requested={aligned_start}-{seek_end} range_ignored={} range_matches={matches} content_range_present={} received_bytes={length} cookie_sent=false",
                        response.host,
                        response.status,
                        response.range_ignored,
                        response.returned_start.is_some()
                    ),
                );
                recorder.gap("decrypt.seek_align", "skipped: seek range failed");
            }
        }
        Err(detail) => {
            recorder.fail("cdn.seek_range", &format!("request_failed detail={detail}"));
            recorder.gap("decrypt.seek_align", "skipped: seek range failed");
        }
    }

    let Some(master) = master else {
        recorder.gap("decrypt.layout", "skipped: runtime master key unavailable");
        recorder.gap(
            "decrypt.seek_align",
            "skipped: runtime master key unavailable",
        );
        if full_track {
            recorder.fail(
                "playback.full_track",
                "skipped: runtime master key unavailable",
            );
        }
        return;
    };
    let track_key = crypto::derive_track_key(&track_id.to_string(), master);
    let prefix_plain = match crypto::decrypt_striped(&cipher_prefix, 0, 0, &track_key) {
        Ok(plain) => SecretBuffer::new(plain),
        Err(error) => {
            recorder.fail("decrypt.layout", &format!("decrypt_failed detail={error}"));
            if full_track {
                recorder.fail("playback.full_track", "skipped: prefix decrypt failed");
            }
            return;
        }
    };

    if let Some(bytes) = seek_bytes {
        match crypto::decrypt_striped(&bytes, aligned_block, 0, &track_key) {
            Ok(plain) => {
                let seek_plain = SecretBuffer::new(plain);
                let equal = prefix_plain.as_slice().len() > seek_end as usize
                    && seek_plain.as_slice()
                        == &prefix_plain.as_slice()[aligned_start as usize..=seek_end as usize];
                if equal {
                    recorder.ok(
                        "decrypt.seek_align",
                        &format!(
                            "requested_offset={REQUESTED_SEEK} aligned_start={aligned_start} block_index={aligned_block} drop_prefix={dropped_prefix} slice_len={} equal=true",
                            crypto::STRIPE_SPAN
                        ),
                    );
                } else {
                    recorder.fail(
                        "decrypt.seek_align",
                        &format!(
                            "requested_offset={REQUESTED_SEEK} aligned_start={aligned_start} block_index={aligned_block} drop_prefix={dropped_prefix} slice_len={} equal=false prefix_bytes={} seek_bytes={}",
                            crypto::STRIPE_SPAN,
                            prefix_plain.len(),
                            seek_plain.len()
                        ),
                    );
                }
            }
            Err(error) => recorder.fail(
                "decrypt.seek_align",
                &format!("decrypt_failed detail={error}"),
            ),
        }
    }

    let hint = if grant.format.starts_with("FLAC") {
        "flac"
    } else {
        "mp3"
    };
    match audio::decode_in_memory(prefix_plain, hint, audio::EofPolicy::AcceptTruncatedPrefix) {
        Ok(summary) => recorder.ok(
            "decrypt.layout",
            &format!(
                "block_size=2048 stripe=3 iv=0001020304050607 md5_role=track_id reset_per_block=true format_hint={hint} prefix_truncated_eof={} codec={} packets={} samples={} sample_rate={} channels={} duration_s={:.2}",
                summary.prefix_truncated,
                safe_token(&summary.codec),
                summary.packets,
                summary.samples,
                summary
                    .sample_rate
                    .map_or_else(|| "unknown".to_string(), |value| value.to_string()),
                summary
                    .channels
                    .map_or_else(|| "unknown".to_string(), |value| value.to_string()),
                summary.duration_seconds.unwrap_or(0.0)
            ),
        ),
        Err(error) => recorder.fail(
            "decrypt.layout",
            &format!("decoded=false detail={error}"),
        ),
    }

    if full_track {
        full_track_check(
            gateway,
            recorder,
            FullTrackCheck {
                source,
                track_key: &track_key,
                hint,
                grant_format: &grant.format,
                prefix_cipher: &cipher_prefix,
                prefix_total,
            },
        )
        .await;
    }
}

struct FullTrackCheck<'a> {
    source: &'a SignedSource,
    track_key: &'a crypto::TrackKey,
    hint: &'a str,
    grant_format: &'a str,
    prefix_cipher: &'a [u8],
    prefix_total: Option<u64>,
}

async fn full_track_check(gateway: &Gateway, recorder: &mut Recorder, check: FullTrackCheck<'_>) {
    const PREFIX_LEN: u64 = 128 * 1024;
    let FullTrackCheck {
        source,
        track_key,
        hint,
        grant_format,
        prefix_cipher,
        prefix_total,
    } = check;
    let Some(total) = prefix_total else {
        recorder.fail("playback.full_track", "detail=total_bytes_missing");
        return;
    };
    let ranges = match full_track_ranges(total, PREFIX_LEN) {
        Ok(ranges) => ranges,
        Err(detail) => {
            recorder.fail("playback.full_track", &format!("detail={detail}"));
            return;
        }
    };
    let Ok(total_usize) = usize::try_from(total) else {
        recorder.fail("playback.full_track", "detail=total_bytes_too_large");
        return;
    };
    if prefix_cipher.len() != PREFIX_LEN as usize {
        recorder.fail(
            "playback.full_track",
            &format!(
                "detail=prefix_len_mismatch prefix_bytes={}",
                prefix_cipher.len()
            ),
        );
        return;
    }
    let mut cipher_full = Vec::with_capacity(total_usize);
    cipher_full.extend_from_slice(prefix_cipher);
    for (index, (start, end)) in ranges.iter().enumerate() {
        match gateway.cdn_range(source, *start, *end).await {
            Ok(response) => {
                if !response.range_matches() {
                    recorder.fail(
                        "playback.full_track",
                        &format!(
                            "detail=range_mismatch range_index={} requested_start={start} requested_end={end}",
                            index + 1
                        ),
                    );
                    return;
                }
                if response.total != Some(total) {
                    recorder.fail(
                        "playback.full_track",
                        &format!("detail=total_changed range_index={}", index + 1),
                    );
                    return;
                }
                cipher_full.extend_from_slice(&response.bytes);
            }
            Err(error) => {
                recorder.fail(
                    "playback.full_track",
                    &format!(
                        "detail=range_failed range_index={} error={error}",
                        index + 1
                    ),
                );
                return;
            }
        }
    }
    if cipher_full.len() != total_usize {
        recorder.fail(
            "playback.full_track",
            &format!(
                "detail=length_mismatch expected={total_usize} actual={}",
                cipher_full.len()
            ),
        );
        return;
    }
    let plain = match crypto::decrypt_striped(&cipher_full, 0, 0, track_key) {
        Ok(plain) => SecretBuffer::new(plain),
        Err(_) => {
            recorder.fail("playback.full_track", "detail=decrypt_failed");
            return;
        }
    };
    drop(cipher_full);
    match audio::decode_in_memory(plain, hint, audio::EofPolicy::RejectTruncated) {
        Ok(summary) => recorder.ok(
            "playback.full_track",
            &format!(
                "format={} total_bytes={total} ranges={} cipher=BF_CBC_STRIPE decrypt=ok full_decode=ok strict_eof=true codec={} packets={} samples={} sample_rate={} channels={} duration_s={:.2}",
                safe_token(grant_format),
                ranges.len(),
                safe_token(&summary.codec),
                summary.packets,
                summary.samples,
                summary
                    .sample_rate
                    .map_or_else(|| "unknown".to_string(), |value| value.to_string()),
                summary
                    .channels
                    .map_or_else(|| "unknown".to_string(), |value| value.to_string()),
                summary.duration_seconds.unwrap_or(0.0)
            ),
        ),
        Err(error) => recorder.fail(
            "playback.full_track",
            &format!("detail=decode_failed error={error}"),
        ),
    }
}

fn full_track_ranges(total: u64, prefix_len: u64) -> Result<Vec<(u64, u64)>, &'static str> {
    const CHUNK_BYTES: u64 = 256 * 1024;
    if total <= prefix_len {
        return Err("total_not_larger_than_prefix");
    }
    if total > MAX_CDN_BYTES as u64 {
        return Err("track_exceeds_64_mib_bound");
    }
    let mut ranges = Vec::new();
    let mut start = prefix_len;
    while start < total {
        let end = (start + CHUNK_BYTES - 1).min(total - 1);
        ranges.push((start, end));
        start = end + 1;
    }
    Ok(ranges)
}

fn record_range(recorder: &mut Recorder, item: &str, response: &CdnResponse) {
    let total = response
        .total
        .map_or_else(|| "none".to_string(), |value| value.to_string());
    if response.range_matches() {
        recorder.ok(
            item,
            &format!(
                "host={} status={} content_range_present=true range_matches=true total_bytes={total} received_bytes={} cookie_sent=false",
                response.host,
                response.status,
                response.bytes.len()
            ),
        );
    } else {
        recorder.fail(
            item,
            &format!(
                "host={} status={} range_ignored={} range_matches=false content_range_present={} total_bytes={total} received_bytes={} cookie_sent=false",
                response.host,
                response.status,
                response.range_ignored,
                response.returned_start.is_some(),
                response.bytes.len()
            ),
        );
    }
}

fn gateway_outcome(result: Result<Value, GwError>) -> Result<(), String> {
    match result {
        Ok(value) => match envelope_error(&value) {
            Some((code, kind)) => Err(format!("error(code={code},kind={kind})")),
            None => Ok(()),
        },
        Err(error) => Err(error.detail()),
    }
}

async fn call_favourite(gateway: &mut Gateway, method: &str, track_id: i64) -> Result<(), String> {
    gateway_outcome(gateway.favorite_song(method, track_id).await)
}

fn op_label(method: &str) -> &str {
    method.strip_prefix("favorite_song.").unwrap_or(method)
}

fn outcome_label(outcome: &Result<(), String>) -> String {
    match outcome {
        Ok(()) => "ok".to_string(),
        Err(detail) => detail.clone(),
    }
}

fn parse_created_playlist_id(value: &Value) -> Option<i64> {
    let results = value.get("results")?;
    if let Some(id) = value_to_i64(results).filter(|id| *id > 0) {
        return Some(id);
    }
    results
        .get("id")
        .or_else(|| results.get("PLAYLIST_ID"))
        .and_then(value_to_i64)
        .filter(|id| *id > 0)
}

fn page_playlist_ids(value: &Value) -> Option<BTreeSet<i64>> {
    if envelope_error(value).is_some() {
        return None;
    }
    let items = value.pointer("/results/TAB/playlists/data")?.as_array()?;
    let mut ids = BTreeSet::new();
    for item in items {
        let id = item
            .get("PLAYLIST_ID")
            .and_then(value_to_i64)
            .or_else(|| item.get("id").and_then(value_to_i64))?;
        ids.insert(id);
    }
    Some(ids)
}

async fn writes_checks(
    gateway: &mut Gateway,
    recorder: &mut Recorder,
    config: &Config,
    session: &Session,
    favourites: Option<&BTreeSet<i64>>,
    listen_format: Option<&str>,
    cancel: &AtomicBool,
) {
    if !config.allow_writes {
        recorder.gap(
            "writes.playlist",
            "skipped: --allow-writes not given (M3-R2)",
        );
        recorder.gap(
            "writes.favourites",
            "skipped: --allow-writes not given (M3-R2)",
        );
        recorder.gap("listen.report", "skipped: --allow-writes not given (M3-R2)");
        return;
    }
    // A started write phase always finishes its cleanup and restoration
    // before a cancellation request is honoured; no new mutation starts after it.
    if is_cancelled(cancel) {
        return;
    }
    playlist_write_check(gateway, recorder, config, session).await;
    if recorder.findings() > 0 || is_cancelled(cancel) {
        return;
    }
    favourites_write_check(gateway, recorder, config, session, favourites).await;
    if recorder.findings() > 0 || is_cancelled(cancel) {
        return;
    }
    listen_write_check(gateway, recorder, config.track_id, listen_format).await;
}

async fn playlist_write_check(
    gateway: &mut Gateway,
    recorder: &mut Recorder,
    config: &Config,
    session: &Session,
) {
    let mut steps: Vec<String> = Vec::new();
    let create = gateway
        .playlist_create(
            "Deezly probe",
            "Temporary playlist created and deleted by the Deezly M3 verification probe",
        )
        .await;
    let playlist_id = match create {
        Ok(value) => match envelope_error(&value) {
            Some((code, kind)) => {
                steps.push(format!("create=error(code={code},kind={kind})"));
                recorder.fail("writes.playlist", &steps.join(" "));
                return;
            }
            None => match parse_created_playlist_id(&value) {
                Some(id) => {
                    steps.push("create=ok".to_string());
                    id
                }
                None => {
                    recorder.finding(
                        "writes.playlist",
                        "create returned no usable id; check the account for a leftover 'Deezly probe' playlist and delete it manually",
                    );
                    return;
                }
            },
        },
        Err(error) => {
            steps.push(format!("create={}", error.detail()));
            recorder.fail("writes.playlist", &steps.join(" "));
            recorder.finding(
                "writes.playlist",
                "create outcome unknown; check the account for a leftover 'Deezly probe' playlist",
            );
            return;
        }
    };

    let mut all_ok = true;
    let update = gateway_outcome(
        gateway
            .playlist_update(
                playlist_id,
                "Temporary playlist updated and deleted by the Deezly M3 verification probe",
            )
            .await,
    );
    match update {
        Ok(()) => steps.push("update=ok".to_string()),
        Err(detail) => {
            all_ok = false;
            steps.push(format!("update={detail}"));
        }
    }

    let add = gateway_outcome(
        gateway
            .playlist_add_songs(playlist_id, &[[config.track_id, 0]])
            .await,
    );
    match add {
        Ok(()) => steps.push("add_songs=ok".to_string()),
        Err(detail) => {
            all_ok = false;
            steps.push(format!("add_songs={detail}"));
        }
    }

    match gateway.playlist_songs(playlist_id, -1).await {
        Ok(value) => {
            if let Some((code, kind)) = envelope_error(&value) {
                all_ok = false;
                steps.push(format!("read=error(code={code},kind={kind})"));
            } else {
                let results = value.get("results").cloned().unwrap_or(Value::Null);
                match parse_song_ids(&results) {
                    Ok(ids) => {
                        let contains = ids.contains(&config.track_id);
                        if !contains {
                            all_ok = false;
                        }
                        steps.push(format!(
                            "read_songs={} read_contains_track={contains}",
                            ids.len()
                        ));
                    }
                    Err(detail) => {
                        all_ok = false;
                        steps.push(format!("read={detail}"));
                    }
                }
            }
        }
        Err(error) => {
            all_ok = false;
            steps.push(format!("read={}", error.detail()));
        }
    }

    let remove = gateway_outcome(
        gateway
            .playlist_delete_songs(playlist_id, &[[config.track_id, 0]])
            .await,
    );
    match remove {
        Ok(()) => steps.push("remove_songs=ok".to_string()),
        Err(detail) => {
            all_ok = false;
            steps.push(format!("remove_songs={detail}"));
        }
    }

    let delete = gateway_outcome(gateway.playlist_delete(playlist_id).await);
    let delete_ok = delete.is_ok();
    match delete {
        Ok(()) => steps.push("delete=ok".to_string()),
        Err(detail) => {
            all_ok = false;
            steps.push(format!("delete={detail}"));
        }
    }

    let absent = match gateway.page_profile(session.user_id, "playlists", -1).await {
        Ok(value) => page_playlist_ids(&value).map(|ids| !ids.contains(&playlist_id)),
        Err(_) => None,
    };
    steps.push(format!("absent_after_delete={}", tri(absent)));
    let details = steps.join(" ");

    if absent == Some(false) {
        recorder.fail("writes.playlist", &details);
        recorder.finding(
            "writes.playlist.cleanup",
            "temporary playlist 'Deezly probe' is still listed; delete it manually",
        );
        return;
    }
    if all_ok && absent == Some(true) {
        recorder.ok("writes.playlist", &details);
    } else {
        recorder.fail("writes.playlist", &details);
    }
    if absent.is_none() {
        if delete_ok {
            recorder.gap(
                "writes.playlist.cleanup",
                "delete reported ok but absence could not be verified from the playlists tab shape",
            );
        } else {
            recorder.finding(
                "writes.playlist.cleanup",
                "delete failed and absence could not be confirmed; check the account for 'Deezly probe' and delete it manually",
            );
        }
    }
}

async fn favourites_write_check(
    gateway: &mut Gateway,
    recorder: &mut Recorder,
    config: &Config,
    session: &Session,
    favourites: Option<&BTreeSet<i64>>,
) {
    let Some(loved_id) = session.loved_tracks_id else {
        recorder.gap(
            "writes.favourites",
            "skipped: loved tracks id unavailable; prior state cannot be restored",
        );
        return;
    };
    let Some(prior) = favourites else {
        recorder.gap(
            "writes.favourites",
            "skipped: prior favourites state unavailable; no write performed",
        );
        return;
    };
    let was_favourite = prior.contains(&config.track_id);
    let first_method = if was_favourite {
        "favorite_song.remove"
    } else {
        "favorite_song.add"
    };
    let second_method = if was_favourite {
        "favorite_song.add"
    } else {
        "favorite_song.remove"
    };
    let mut details = vec![format!("prior_favourite={was_favourite}")];

    let first = call_favourite(gateway, first_method, config.track_id).await;
    details.push(format!(
        "first_op={}={}",
        op_label(first_method),
        outcome_label(&first)
    ));
    let mid = read_favourite_ids(gateway, loved_id).await;
    let mid_ok = mid
        .as_ref()
        .ok()
        .map(|ids| ids.contains(&config.track_id) == !was_favourite);
    details.push(format!("after_first_contains_match={}", tri(mid_ok)));

    let second = call_favourite(gateway, second_method, config.track_id).await;
    details.push(format!(
        "second_op={}={}",
        op_label(second_method),
        outcome_label(&second)
    ));

    let mut final_read = read_favourite_ids(gateway, loved_id).await;
    if final_read.is_err() {
        final_read = read_favourite_ids(gateway, loved_id).await;
    }
    let mut restored = final_read
        .as_ref()
        .ok()
        .map(|ids| ids.contains(&config.track_id) == was_favourite);
    if restored == Some(false) {
        let currently = final_read
            .as_ref()
            .ok()
            .is_some_and(|ids| ids.contains(&config.track_id));
        let fix_method = if currently {
            "favorite_song.remove"
        } else {
            "favorite_song.add"
        };
        let fix = call_favourite(gateway, fix_method, config.track_id).await;
        details.push(format!(
            "restore_op={}={}",
            op_label(fix_method),
            outcome_label(&fix)
        ));
        let after = read_favourite_ids(gateway, loved_id).await;
        let after_ok = after
            .as_ref()
            .ok()
            .map(|ids| ids.contains(&config.track_id));
        details.push(format!("after_restore_contains_track={}", tri(after_ok)));
        restored = after_ok.map(|contains| contains == was_favourite);
    }
    details.push(format!("state_restored={}", tri(restored)));

    match restored {
        Some(true) => {
            let calls_ok = first.is_ok() && second.is_ok() && mid_ok == Some(true);
            if calls_ok {
                recorder.ok("writes.favourites", &details.join(" "));
            } else {
                recorder.fail("writes.favourites", &details.join(" "));
            }
        }
        Some(false) => {
            recorder.fail("writes.favourites", &details.join(" "));
            recorder.finding(
                "writes.favourites.cleanup",
                "favourites prior state was not restored; check the track in the account manually",
            );
        }
        None => {
            recorder.fail("writes.favourites", &details.join(" "));
            recorder.finding(
                "writes.favourites.cleanup",
                "final favourites state could not be read; check the track in the account manually",
            );
        }
    }
}

async fn listen_write_check(
    gateway: &mut Gateway,
    recorder: &mut Recorder,
    track_id: i64,
    listen_format: Option<&str>,
) {
    let Some(format) = listen_format.filter(|format| !format.is_empty()) else {
        recorder.gap(
            "listen.report",
            "skipped: no granted format available; server qualification threshold remains unverified",
        );
        return;
    };
    let stream_id = Uuid::now_v7().to_string();
    let now = unix_now();
    let outcome = gateway_outcome(gateway.log_listen(track_id, format, &stream_id, now).await);
    let label = safe_token(format);
    match outcome {
        Ok(()) => {
            recorder.ok(
                "listen.report",
                &format!("transition=skip format={label} timestamp_offset_s=1 error_present=false"),
            );
            recorder.gap(
                "listen.threshold",
                "server qualification threshold is not observable from one transition report",
            );
        }
        Err(detail) => recorder.fail(
            "listen.report",
            &format!("transition=skip format={label} timestamp_offset_s=1 {detail}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn song_id_parser_accepts_expected_shape_and_rejects_missing_ids() {
        let ok = parse_song_ids(&json!({"data": [{"SNG_ID": 1}, {"SNG_ID": "2"}]})).expect("ids");
        assert!(ok.contains(&1));
        assert!(ok.contains(&2));
        assert!(parse_song_ids(&json!({})).is_err());
        assert!(parse_song_ids(&json!({"data": [{"title": "x"}]})).is_err());
    }

    #[test]
    fn created_playlist_id_parser_handles_bare_and_wrapped_ids() {
        assert_eq!(parse_created_playlist_id(&json!({"results": 42})), Some(42));
        assert_eq!(
            parse_created_playlist_id(&json!({"results": {"id": "43"}})),
            Some(43)
        );
        assert_eq!(
            parse_created_playlist_id(&json!({"results": {"PLAYLIST_ID": 44}})),
            Some(44)
        );
        assert_eq!(parse_created_playlist_id(&json!({"results": 0})), None);
        assert_eq!(parse_created_playlist_id(&json!({"results": {}})), None);
    }

    #[test]
    fn playlist_ids_parser_reads_both_id_shapes_and_refuses_errors() {
        let value = json!({
            "results": {"TAB": {"playlists": {"data": [
                {"id": 10}, {"PLAYLIST_ID": "11"}
            ]}}}
        });
        let ids = page_playlist_ids(&value).expect("ids");
        assert!(ids.contains(&10));
        assert!(ids.contains(&11));
        let empty = json!({"results": {"TAB": {"playlists": {"data": []}}}});
        assert_eq!(page_playlist_ids(&empty).map(|set| set.len()), Some(0));
        let error = json!({"error": {"code": 4, "message": "auth"}});
        assert!(page_playlist_ids(&error).is_none());
        assert!(page_playlist_ids(&json!({"results": {}})).is_none());
    }

    #[test]
    fn gateway_outcome_keeps_only_sanitized_error_codes() {
        let ok = gateway_outcome(Ok(json!({"results": true, "error": []})));
        assert!(ok.is_ok());
        let refused = gateway_outcome(Ok(json!({
            "error": {"code": 7, "message": "License token invalid"}
        })));
        let detail = refused.expect_err("refused");
        assert!(detail.contains("code=7"));
        assert!(detail.contains("kind=license"));
    }

    #[test]
    fn positive_user_id_accepts_only_positive_numbers_or_strings() {
        assert_eq!(
            positive_user_id(&json!({"results": {"USER": {"USER_ID": 42}}})),
            Some(42)
        );
        assert_eq!(
            positive_user_id(&json!({"results": {"USER": {"USER_ID": "42"}}})),
            Some(42)
        );
        assert_eq!(
            positive_user_id(&json!({"results": {"USER": {"USER_ID": 0}}})),
            None
        );
        assert_eq!(positive_user_id(&json!({"results": {}})), None);
        assert_eq!(positive_user_id(&json!({})), None);
    }

    #[test]
    fn user_data_retry_requires_anonymous_answer_and_session_cookies() {
        let anonymous = json!({"results": {"USER": {"USER_ID": 0}, "SESSION_ID": "synthetic"}});
        assert!(should_retry_user_data(&anonymous, 1));
        assert!(!should_retry_user_data(&anonymous, 0));
        let authenticated = json!({"results": {"USER": {"USER_ID": 42}}});
        assert!(!should_retry_user_data(&authenticated, 1));
        let refused = json!({"error": {"code": 4, "message": "auth"}});
        assert!(!should_retry_user_data(&refused, 1));
    }

    #[test]
    fn safe_token_limits_output_to_short_identifiers() {
        assert_eq!(safe_token("MP3_128"), "MP3_128");
        assert_eq!(safe_token("a-b_c"), "a-b_c");
        assert_eq!(safe_token("!"), "unknown");
        assert_eq!(safe_token(&"a".repeat(64)).len(), 24);
    }

    #[test]
    fn full_track_ranges_cover_the_stream_in_bounded_chunks() {
        const PREFIX: u64 = 128 * 1024;
        assert_eq!(
            full_track_ranges(PREFIX, PREFIX),
            Err("total_not_larger_than_prefix")
        );
        assert_eq!(
            full_track_ranges(MAX_CDN_BYTES as u64 + 1, PREFIX),
            Err("track_exceeds_64_mib_bound")
        );
        let total = PREFIX + 300 * 1024;
        let ranges = full_track_ranges(total, PREFIX).expect("ranges");
        assert_eq!(ranges.len(), 2);
        let mut next = PREFIX;
        for (start, end) in &ranges {
            assert_eq!(*start, next);
            assert!(end >= start);
            assert!(end - start < 256 * 1024);
            next = end + 1;
        }
        assert_eq!(next, total);
        assert_eq!(ranges[0], (PREFIX, PREFIX + 256 * 1024 - 1));
        assert_eq!(ranges[1], (PREFIX + 256 * 1024, total - 1));
    }
}
