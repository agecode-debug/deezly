//! Listener settings stored through the key/value settings port (M4-R2).
//!
//! The service owns validation, defaults, and typed access to the settings
//! listed by the M4 plan: theme, language, volume, window size and position,
//! last provider, notice acknowledgement, and selected audio quality.

use std::fmt;
use std::sync::Arc;

use deezly_domain::store::{SettingsStore, StoreError};

use crate::presentation::ERROR_KEY_SETTING_INVALID;

/// Setting keys persisted in the `settings` table.
pub const KEY_THEME: &str = "theme";
/// Listener language setting key.
pub const KEY_LANGUAGE: &str = "language";
/// Playback volume setting key (`0.0` to `1.0`).
pub const KEY_VOLUME: &str = "volume";
/// Window size setting key (JSON object with `width` and `height`).
pub const KEY_WINDOW_SIZE: &str = "window_size";
/// Window position setting key (JSON object with `x` and `y`).
pub const KEY_WINDOW_POSITION: &str = "window_position";
/// Last selected provider setting key.
pub const KEY_LAST_PROVIDER: &str = "last_provider";
/// Unofficial notice acknowledgement setting key (`true` or `false`).
pub const KEY_NOTICE_ACKNOWLEDGED: &str = "notice_acknowledged";
/// Selected audio quality setting key.
pub const KEY_QUALITY: &str = "quality";

/// Largest accepted window dimension in points.
pub const MAX_WINDOW_DIMENSION: u32 = 16_384;
/// Largest absolute accepted window coordinate in points.
pub const MAX_WINDOW_COORDINATE: i32 = 100_000;

/// Typed setting keys exposed to the interface and the app core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingKey {
    /// Interface theme (`system`, `light`, or `dark`).
    Theme,
    /// Interface language (`system`, `fr`, or `en`).
    Language,
    /// Playback volume between 0 and 1.
    Volume,
    /// Window size.
    WindowSize,
    /// Window position.
    WindowPosition,
    /// Last selected provider identifier.
    LastProvider,
    /// Whether the unofficial notice was acknowledged.
    NoticeAcknowledged,
    /// Selected audio quality identifier.
    Quality,
}

impl SettingKey {
    /// Every setting key in display order.
    pub const ALL: [Self; 8] = [
        Self::Theme,
        Self::Language,
        Self::Volume,
        Self::WindowSize,
        Self::WindowPosition,
        Self::LastProvider,
        Self::NoticeAcknowledged,
        Self::Quality,
    ];

    /// Stable storage key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Theme => KEY_THEME,
            Self::Language => KEY_LANGUAGE,
            Self::Volume => KEY_VOLUME,
            Self::WindowSize => KEY_WINDOW_SIZE,
            Self::WindowPosition => KEY_WINDOW_POSITION,
            Self::LastProvider => KEY_LAST_PROVIDER,
            Self::NoticeAcknowledged => KEY_NOTICE_ACKNOWLEDGED,
            Self::Quality => KEY_QUALITY,
        }
    }

    /// Parses a storage key.
    #[must_use]
    pub fn from_storage_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.as_str() == key)
    }
}

/// Window size in logical points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    /// Window width in points.
    pub width: u32,
    /// Window height in points.
    pub height: u32,
}

/// Window position in logical points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPosition {
    /// Horizontal coordinate in points.
    pub x: i32,
    /// Vertical coordinate in points.
    pub y: i32,
}

/// Typed listener settings with defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    /// Interface theme.
    pub theme: String,
    /// Interface language.
    pub language: String,
    /// Playback volume between 0 and 1.
    pub volume: f32,
    /// Last saved window size.
    pub window_size: Option<WindowSize>,
    /// Last saved window position.
    pub window_position: Option<WindowPosition>,
    /// Last selected provider identifier.
    pub last_provider: Option<String>,
    /// Whether the listener acknowledged the unofficial notice.
    pub notice_acknowledged: bool,
    /// Selected audio quality identifier.
    pub quality: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "system".to_owned(),
            language: "system".to_owned(),
            volume: 0.8,
            window_size: None,
            window_position: None,
            last_provider: None,
            notice_acknowledged: false,
            quality: None,
        }
    }
}

/// Errors returned when writing a setting.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The value failed validation for the setting key.
    #[error("invalid setting {key}: {reason}")]
    Invalid {
        /// Storage key of the setting.
        key: &'static str,
        /// Reason the value was rejected.
        reason: &'static str,
    },
    /// The store backend failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl SettingsError {
    /// Returns the localisation key for the failure.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => ERROR_KEY_SETTING_INVALID,
            Self::Store(_) => crate::presentation::ERROR_KEY_STORE,
        }
    }
}

/// Reads, validates and writes listener settings over the store port.
pub struct SettingsService {
    store: Arc<dyn SettingsStore>,
}

impl fmt::Debug for SettingsService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SettingsService")
            .finish_non_exhaustive()
    }
}

impl SettingsService {
    /// Creates the service over the settings store port.
    #[must_use]
    pub fn new(store: Arc<dyn SettingsStore>) -> Self {
        Self { store }
    }

    /// Loads every setting, falling back to defaults for absent or invalid
    /// values. Backend errors are returned so the app can surface an event.
    pub async fn load(&self) -> Result<AppSettings, StoreError> {
        let mut settings = AppSettings::default();
        for key in SettingKey::ALL {
            let Some(value) = self.store.get_setting(key.as_str()).await? else {
                continue;
            };
            if let Err(reason) = validate(key, &value) {
                tracing::warn!(
                    setting = key.as_str(),
                    reason,
                    "ignored invalid stored setting"
                );
                continue;
            }
            apply(&mut settings, key, &value);
        }
        Ok(settings)
    }

    /// Reads one raw setting value.
    pub async fn get(&self, key: SettingKey) -> Result<Option<String>, StoreError> {
        self.store.get_setting(key.as_str()).await
    }

    /// Validates and writes one setting value.
    pub async fn set(&self, key: SettingKey, value: &str) -> Result<(), SettingsError> {
        validate(key, value).map_err(|reason| SettingsError::Invalid {
            key: key.as_str(),
            reason,
        })?;
        self.store.set_setting(key.as_str(), value).await?;
        Ok(())
    }

    /// Writes the theme when it is one of `system`, `light`, or `dark`.
    pub async fn set_theme(&self, value: &str) -> Result<(), SettingsError> {
        self.set(SettingKey::Theme, value).await
    }

    /// Writes the language when it is one of `system`, `fr`, or `en`.
    pub async fn set_language(&self, value: &str) -> Result<(), SettingsError> {
        self.set(SettingKey::Language, value).await
    }

    /// Writes a finite volume clamped to `0.0..=1.0`.
    pub async fn set_volume(&self, volume: f32) -> Result<(), SettingsError> {
        if !volume.is_finite() {
            return Err(SettingsError::Invalid {
                key: KEY_VOLUME,
                reason: "volume must be finite",
            });
        }
        let clamped = volume.clamp(0.0, 1.0);
        self.set(SettingKey::Volume, &format!("{clamped:.4}")).await
    }

    /// Writes a validated window size.
    pub async fn set_window_size(&self, size: WindowSize) -> Result<(), SettingsError> {
        let value = format!("{{\"width\":{},\"height\":{}}}", size.width, size.height);
        self.set(SettingKey::WindowSize, &value).await
    }

    /// Writes a validated window position.
    pub async fn set_window_position(&self, position: WindowPosition) -> Result<(), SettingsError> {
        let value = format!("{{\"x\":{},\"y\":{}}}", position.x, position.y);
        self.set(SettingKey::WindowPosition, &value).await
    }

    /// Writes the last selected provider identifier.
    pub async fn set_last_provider(&self, provider_id: &str) -> Result<(), SettingsError> {
        self.set(SettingKey::LastProvider, provider_id).await
    }

    /// Writes the notice acknowledgement flag.
    pub async fn set_notice_acknowledged(&self, acknowledged: bool) -> Result<(), SettingsError> {
        let value = if acknowledged { "true" } else { "false" };
        self.set(SettingKey::NoticeAcknowledged, value).await
    }

    /// Writes the selected quality identifier, or clears it with `None`.
    pub async fn set_quality(&self, quality: Option<&str>) -> Result<(), SettingsError> {
        self.set(SettingKey::Quality, quality.unwrap_or_default())
            .await
    }
}

fn validate(key: SettingKey, value: &str) -> Result<(), &'static str> {
    match key {
        SettingKey::Theme => {
            if matches!(value, "system" | "light" | "dark") {
                Ok(())
            } else {
                Err("theme must be system, light, or dark")
            }
        }
        SettingKey::Language => {
            if matches!(value, "system" | "fr" | "en") {
                Ok(())
            } else {
                Err("language must be system, fr, or en")
            }
        }
        SettingKey::Volume => parse_volume(value).map(|_| ()),
        SettingKey::WindowSize => parse_window_size(value).map(|_| ()),
        SettingKey::WindowPosition => parse_window_position(value).map(|_| ()),
        SettingKey::LastProvider => validate_identifier(value, "provider identifier"),
        SettingKey::NoticeAcknowledged => {
            if matches!(value, "true" | "false") {
                Ok(())
            } else {
                Err("notice acknowledgement must be true or false")
            }
        }
        SettingKey::Quality => {
            if value.is_empty() {
                Ok(())
            } else {
                validate_identifier(value, "quality identifier")
            }
        }
    }
}

fn validate_identifier(value: &str, name: &'static str) -> Result<(), &'static str> {
    if value.is_empty() || value.len() > 128 {
        return Err(match name {
            "provider identifier" => "provider identifier is empty or too long",
            _ => "quality identifier is empty or too long",
        });
    }
    if value.chars().any(char::is_control) {
        return Err(match name {
            "provider identifier" => "provider identifier contains control characters",
            _ => "quality identifier contains control characters",
        });
    }
    Ok(())
}

fn apply(settings: &mut AppSettings, key: SettingKey, value: &str) {
    match key {
        SettingKey::Theme => value.clone_into(&mut settings.theme),
        SettingKey::Language => value.clone_into(&mut settings.language),
        SettingKey::Volume => {
            if let Ok(volume) = parse_volume(value) {
                settings.volume = volume;
            }
        }
        SettingKey::WindowSize => settings.window_size = parse_window_size(value).ok(),
        SettingKey::WindowPosition => settings.window_position = parse_window_position(value).ok(),
        SettingKey::LastProvider => settings.last_provider = Some(value.to_owned()),
        SettingKey::NoticeAcknowledged => settings.notice_acknowledged = value == "true",
        SettingKey::Quality => {
            settings.quality = if value.is_empty() {
                None
            } else {
                Some(value.to_owned())
            };
        }
    }
}

fn parse_volume(value: &str) -> Result<f32, &'static str> {
    let volume: f32 = value
        .trim()
        .parse()
        .map_err(|_| "volume must be a number")?;
    if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
        return Err("volume must be between 0 and 1");
    }
    Ok(volume)
}

fn parse_window_size(value: &str) -> Result<WindowSize, &'static str> {
    let parsed: serde_json::Value =
        serde_json::from_str(value).map_err(|_| "window size must be a JSON object")?;
    let width = parsed
        .get("width")
        .and_then(serde_json::Value::as_u64)
        .and_then(|raw| u32::try_from(raw).ok())
        .ok_or("window width must be an unsigned integer")?;
    let height = parsed
        .get("height")
        .and_then(serde_json::Value::as_u64)
        .and_then(|raw| u32::try_from(raw).ok())
        .ok_or("window height must be an unsigned integer")?;
    if width == 0 || height == 0 || width > MAX_WINDOW_DIMENSION || height > MAX_WINDOW_DIMENSION {
        return Err("window dimensions are outside the accepted range");
    }
    Ok(WindowSize { width, height })
}

fn parse_window_position(value: &str) -> Result<WindowPosition, &'static str> {
    let parsed: serde_json::Value =
        serde_json::from_str(value).map_err(|_| "window position must be a JSON object")?;
    let x = parsed
        .get("x")
        .and_then(serde_json::Value::as_i64)
        .ok_or("window x must be an integer")?;
    let y = parsed
        .get("y")
        .and_then(serde_json::Value::as_i64)
        .ok_or("window y must be an integer")?;
    let limit = u64::from(MAX_WINDOW_COORDINATE.unsigned_abs());
    if x.unsigned_abs() > limit || y.unsigned_abs() > limit {
        return Err("window coordinates are outside the accepted range");
    }
    let x = i32::try_from(x).map_err(|_| "window x must be an integer")?;
    let y = i32::try_from(y).map_err(|_| "window y must be an integer")?;
    Ok(WindowPosition { x, y })
}

#[cfg(test)]
mod tests {
    use super::*;
    use deezly_store::SqliteStore;

    fn memory_store() -> Arc<dyn SettingsStore> {
        Arc::new(SqliteStore::open_in_memory().unwrap().store)
    }

    #[test]
    fn defaults_cover_every_setting_key() {
        let defaults = AppSettings::default();
        assert_eq!(defaults.theme, "system");
        assert_eq!(defaults.language, "system");
        assert!((defaults.volume - 0.8).abs() < f32::EPSILON);
        assert!(defaults.window_size.is_none());
        assert!(defaults.window_position.is_none());
        assert!(defaults.last_provider.is_none());
        assert!(!defaults.notice_acknowledged);
        assert!(defaults.quality.is_none());
        for key in SettingKey::ALL {
            assert_eq!(SettingKey::from_storage_key(key.as_str()), Some(key));
        }
    }

    #[tokio::test]
    async fn empty_store_loads_defaults() {
        let service = SettingsService::new(memory_store());
        let loaded = service.load().await.unwrap();
        assert_eq!(loaded, AppSettings::default());
    }

    #[tokio::test]
    async fn every_setting_round_trips_through_the_store() {
        let service = SettingsService::new(memory_store());
        service.set_theme("dark").await.unwrap();
        service.set_language("fr").await.unwrap();
        service.set_volume(0.5).await.unwrap();
        service
            .set_window_size(WindowSize {
                width: 1280,
                height: 800,
            })
            .await
            .unwrap();
        service
            .set_window_position(WindowPosition { x: -40, y: 120 })
            .await
            .unwrap();
        service.set_last_provider("deezer").await.unwrap();
        service.set_notice_acknowledged(true).await.unwrap();
        service.set_quality(Some("FLAC")).await.unwrap();
        let loaded = service.load().await.unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.language, "fr");
        assert!((loaded.volume - 0.5).abs() < f32::EPSILON);
        assert_eq!(
            loaded.window_size,
            Some(WindowSize {
                width: 1280,
                height: 800
            })
        );
        assert_eq!(
            loaded.window_position,
            Some(WindowPosition { x: -40, y: 120 })
        );
        assert_eq!(loaded.last_provider.as_deref(), Some("deezer"));
        assert!(loaded.notice_acknowledged);
        assert_eq!(loaded.quality.as_deref(), Some("FLAC"));
    }

    #[tokio::test]
    async fn invalid_values_are_rejected_and_leave_the_store_unchanged() {
        let store = memory_store();
        let service = SettingsService::new(Arc::clone(&store));
        let cases = [
            (SettingKey::Theme, "neon"),
            (SettingKey::Language, "de"),
            (SettingKey::Volume, "1.5"),
            (SettingKey::Volume, "NaN"),
            (SettingKey::WindowSize, "{\"width\":0,\"height\":800}"),
            (SettingKey::WindowSize, "{\"width\":99999,\"height\":800}"),
            (SettingKey::WindowPosition, "{\"x\":200000,\"y\":0}"),
            (SettingKey::NoticeAcknowledged, "yes"),
            (SettingKey::LastProvider, ""),
            (SettingKey::Quality, "bad\nquality"),
        ];
        for (key, value) in cases {
            let error = service.set(key, value).await.unwrap_err();
            assert_eq!(error.message_key(), ERROR_KEY_SETTING_INVALID, "{key:?}");
            assert!(store.get_setting(key.as_str()).await.unwrap().is_none());
        }
    }

    #[tokio::test]
    async fn invalid_stored_values_fall_back_to_defaults_on_load() {
        let store = memory_store();
        store.set_setting(KEY_THEME, "neon").await.unwrap();
        store.set_setting(KEY_VOLUME, "2.0").await.unwrap();
        store
            .set_setting(KEY_WINDOW_SIZE, "{\"width\":-4}")
            .await
            .unwrap();
        store
            .set_setting(KEY_WINDOW_POSITION, "{\"x\":-2147483648,\"y\":0}")
            .await
            .unwrap();
        let service = SettingsService::new(Arc::clone(&store));
        let loaded = service.load().await.unwrap();
        assert_eq!(loaded, AppSettings::default());
    }

    #[tokio::test]
    async fn clearing_quality_stores_an_empty_value() {
        let service = SettingsService::new(memory_store());
        service.set_quality(Some("MP3_320")).await.unwrap();
        service.set_quality(None).await.unwrap();
        assert!(service.load().await.unwrap().quality.is_none());
    }
}
