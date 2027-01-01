//! Verified Deezer web gateway calls.
//!
//! Only the minimal methods of ADR 0015 are exposed. Query strings and cookies
//! stay in request templates and are never logged or copied into errors.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal gateway client in a private module; pub would trip unreachable_pub"
)]

use std::time::{SystemTime, UNIX_EPOCH};

use deezly_domain::credential::SecretBytes;
use deezly_domain::error::ProviderError;
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderValue};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::config::DeezerConfig;
use crate::error::DeezerError;
use crate::http::{
    ErrorDomain, HttpRequestTemplate, Transport, config_error, ensure_allowed_url,
    read_json_bounded, status_error,
};
use crate::session::{GatewayAuth, Session, envelope_error, is_auth_error, value_i64};

const GATEWAY_LOG_PATH: &str = "/ajax/gw-light.php";
const MAX_GATEWAY_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// Calls the verified gateway methods with a shared transport and session.
pub(crate) struct GatewayClient<'a> {
    config: &'a DeezerConfig,
    transport: &'a Transport,
}

impl<'a> GatewayClient<'a> {
    pub(crate) const fn new(config: &'a DeezerConfig, transport: &'a Transport) -> Self {
        Self { config, transport }
    }

    /// Bootstrap `deezer.getUserData` call with `api_token=null`.
    pub(crate) async fn user_data_bootstrap(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<Value, ProviderError> {
        self.call(
            session,
            "deezer.getUserData",
            json!({}),
            Some("null"),
            true,
            cancel,
        )
        .await
    }

    /// Reads the playlists tab of the signed-in account profile.
    pub(crate) async fn account_playlists(
        &self,
        session: &mut Session,
        cancel: &CancellationToken,
    ) -> Result<Value, ProviderError> {
        self.call(
            session,
            "deezer.pageProfile",
            json!({"USER_ID": session.user_id, "tab": "playlists", "nb": -1}),
            None,
            true,
            cancel,
        )
        .await
    }

    /// Reads all songs of the account's loved-tracks playlist.
    pub(crate) async fn loved_track_songs(
        &self,
        session: &mut Session,
        loved_tracks_id: i64,
        cancel: &CancellationToken,
    ) -> Result<Value, ProviderError> {
        self.call(
            session,
            "playlist.getSongs",
            json!({"PLAYLIST_ID": loved_tracks_id, "nb": -1}),
            None,
            true,
            cancel,
        )
        .await
    }

    /// Creates a private playlist and returns its numeric id.
    pub(crate) async fn playlist_create(
        &self,
        session: &mut Session,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<i64, ProviderError> {
        let value = self
            .call(
                session,
                "playlist.create",
                json!({"title": title, "status": 1, "description": "", "songs": []}),
                None,
                false,
                cancel,
            )
            .await?;
        parse_created_playlist_id(&value).ok_or_else(|| {
            DeezerError::ResponseMismatch {
                detail: "playlist.create id missing",
            }
            .into_invalid()
        })
    }

    /// Renames an account playlist.
    ///
    /// The live probe verified `playlist.update` with `description`; the
    /// `title` parameter sent here is not yet live-verified and is recorded as
    /// an open point in `STATE.md` and `docs/verification/traceability.md`.
    pub(crate) async fn playlist_update(
        &self,
        session: &mut Session,
        playlist_id: i64,
        title: &str,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        self.call(
            session,
            "playlist.update",
            json!({"PLAYLIST_ID": playlist_id, "title": title}),
            None,
            false,
            cancel,
        )
        .await
        .map(|_| ())
    }

    /// Deletes an account playlist.
    pub(crate) async fn playlist_delete(
        &self,
        session: &mut Session,
        playlist_id: i64,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        self.call(
            session,
            "playlist.delete",
            json!({"PLAYLIST_ID": playlist_id}),
            None,
            false,
            cancel,
        )
        .await
        .map(|_| ())
    }

    /// Reads the track token needed for a media licence request.
    pub(crate) async fn song_data(
        &self,
        session: &mut Session,
        track_id: i64,
        cancel: &CancellationToken,
    ) -> Result<SecretBytes, ProviderError> {
        let value = self
            .call(
                session,
                "song.getData",
                json!({"sng_id": track_id}),
                None,
                true,
                cancel,
            )
            .await?;
        let token = value
            .pointer("/results/TRACK_TOKEN")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|token| {
                !token.is_empty()
                    && token.len() <= 8192
                    && token
                        .bytes()
                        .all(|byte| byte.is_ascii_graphic() && byte != b'\\')
            })
            .ok_or_else(|| {
                DeezerError::ResponseMismatch {
                    detail: "track token missing",
                }
                .into_invalid()
            })?;
        Ok(SecretBytes::new(token.as_bytes().to_vec()))
    }

    /// Sends one listen report transition through the gateway (no retry).
    pub(crate) async fn log_listen<S: GatewayAuth + ?Sized>(
        &self,
        session: &mut S,
        track_id: i64,
        format: &str,
        stream_id: &str,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| {
                i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
            });
        let body = listen_report_body(track_id, format, stream_id, now.saturating_sub(1));
        self.call(session, "log.listen", body, None, false, cancel)
            .await
            .map(|_| ())
    }

    /// Adds or removes a track in the account favourites.
    pub(crate) async fn favorite_song(
        &self,
        session: &mut Session,
        favourite: bool,
        track_id: i64,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        let method = if favourite {
            "favorite_song.add"
        } else {
            "favorite_song.remove"
        };
        self.call(
            session,
            method,
            json!({"SNG_ID": track_id}),
            None,
            false,
            cancel,
        )
        .await
        .map(|_| ())
    }

    async fn call<S: GatewayAuth + ?Sized>(
        &self,
        session: &mut S,
        method: &'static str,
        body: Value,
        token_override: Option<&str>,
        idempotent: bool,
        cancel: &CancellationToken,
    ) -> Result<Value, ProviderError> {
        let url = self.gateway_url(
            method,
            token_override.unwrap_or_else(|| session.gateway_token()),
        )?;
        let cookie = session.cookie_header()?;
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
            (reqwest::header::COOKIE, cookie),
        ];
        let template = HttpRequestTemplate {
            method: Method::POST,
            url,
            headers,
            body: Some(Zeroizing::new(body.to_string())),
            log_path: GATEWAY_LOG_PATH,
            idempotent,
        };
        let response = self.transport.send(&template, cancel).await?;
        let response_headers = response.headers().clone();
        session.apply_response_cookies(&response_headers, &Value::Null);
        let status = response.status();
        if !status.is_success() {
            return Err(status_error(
                status,
                &response_headers,
                ErrorDomain::Gateway,
            ));
        }
        let value = read_json_bounded(response, MAX_GATEWAY_RESPONSE_BYTES, cancel).await?;
        session.apply_response_cookies(&response_headers, &value);
        if let Some((code, kind)) = envelope_error(&value) {
            let error = DeezerError::Remote {
                code: code.clone(),
                kind,
            };
            return Err(if is_auth_error(&code, kind) {
                ProviderError::auth_expired(error)
            } else {
                ProviderError::unavailable(error)
            });
        }
        Ok(value)
    }

    fn gateway_url(&self, method: &str, api_token: &str) -> Result<reqwest::Url, ProviderError> {
        let configured = self.config.gateway_url().map_err(config_error)?;
        let mut url = configured.clone();
        url.query_pairs_mut()
            .clear()
            .append_pair("method", method)
            .append_pair("input", "3")
            .append_pair("api_version", "1.0")
            .append_pair("api_token", api_token);
        ensure_allowed_url(&url, &configured)?;
        Ok(url)
    }
}

/// Builds the verified `log.listen` transition body.
pub(crate) fn listen_report_body(
    track_id: i64,
    format: &str,
    stream_id: &str,
    timestamp: i64,
) -> Value {
    json!({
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
            "stream_id": stream_id,
        }
    })
}

fn parse_created_playlist_id(value: &Value) -> Option<i64> {
    let results = value.get("results")?;
    if let Some(id) = value_i64(results).filter(|id| *id > 0) {
        return Some(id);
    }
    results
        .get("id")
        .or_else(|| results.get("PLAYLIST_ID"))
        .and_then(value_i64)
        .filter(|id| *id > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_report_body_matches_the_verified_shape() {
        let body = listen_report_body(3_135_556, "FLAC", "synthetic-stream-id", 1_700_000_000);
        let params = &body["params"];
        assert_eq!(params["type"], json!(0));
        assert_eq!(params["lt"], json!(1));
        assert_eq!(params["timestamp"], json!(1_700_000_000));
        assert_eq!(params["ts_listen"], json!(1_700_000_000));
        assert_eq!(params["media"]["id"], json!(3_135_556));
        assert_eq!(params["media"]["type"], json!("song"));
        assert_eq!(params["media"]["format"], json!("FLAC"));
        assert_eq!(params["stat"]["next"], json!(true));
        assert_eq!(params["stream_id"], json!("synthetic-stream-id"));
    }

    #[test]
    fn created_playlist_id_accepts_number_and_object_shapes() {
        assert_eq!(
            parse_created_playlist_id(&json!({"results": 9001})),
            Some(9001)
        );
        assert_eq!(
            parse_created_playlist_id(&json!({"results": {"PLAYLIST_ID": "9002"}})),
            Some(9002)
        );
        assert_eq!(parse_created_playlist_id(&json!({"results": {}})), None);
        assert_eq!(parse_created_playlist_id(&json!({"results": 0})), None);
    }
}
