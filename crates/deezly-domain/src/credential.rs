//! Credential storage port and secret wrapper (ADR 0007).

use std::error::Error;
use std::fmt;

use zeroize::Zeroize;

use crate::ids::ProviderId;

/// Credential kinds stored for a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CredentialKind {
    /// Session cookie of the listener's own account (Deezer ARL in v1).
    SessionCookie,
}

impl CredentialKind {
    /// Every known credential kind, used by provider-wide deletion.
    pub const ALL: [Self; 1] = [Self::SessionCookie];

    /// Returns the stable suffix used in the `Keychain` account name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SessionCookie => "session_cookie",
        }
    }
}

/// Key identifying one credential: provider plus kind.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CredentialKey {
    /// Provider that owns the credential.
    pub provider: ProviderId,
    /// Kind of credential.
    pub kind: CredentialKind,
}

impl CredentialKey {
    /// Creates a credential key.
    #[must_use]
    pub const fn new(provider: ProviderId, kind: CredentialKind) -> Self {
        Self { provider, kind }
    }

    /// Returns the account string `<provider-id>.<kind>` used by the store.
    #[must_use]
    pub fn account(&self) -> String {
        format!("{}.{}", self.provider.as_str(), self.kind.as_str())
    }
}

/// Secret bytes that zeroize on drop and never print their content.
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    /// Wraps secret bytes.
    #[must_use]
    pub const fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// Borrows the secret bytes for provider use.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

impl fmt::Display for SecretBytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

/// Closed error set of the credential store port.
#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    /// The credential does not exist; `load` returns `Ok(None)` instead.
    #[error("credential not found")]
    NotFound,
    /// Access was denied by the platform store.
    #[error("credential access denied: {0}")]
    Denied(#[source] Box<dyn Error + Send + Sync>),
    /// The platform store is unavailable.
    #[error("credential store unavailable: {0}")]
    Unavailable(#[source] Box<dyn Error + Send + Sync>),
    /// Any other platform error.
    #[error("credential store error: {0}")]
    Other(#[source] Box<dyn Error + Send + Sync>),
}

impl CredentialError {
    /// Creates a denied error from its cause.
    pub fn denied(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Denied(Box::new(source))
    }

    /// Creates an unavailable error from its cause.
    pub fn unavailable(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Unavailable(Box::new(source))
    }

    /// Creates an other error from its cause.
    pub fn other(source: impl Error + Send + Sync + 'static) -> Self {
        Self::Other(Box::new(source))
    }
}

/// Testable credential store port (ADR 0007).
pub trait CredentialStore: Send + Sync {
    /// Stores or replaces a credential.
    fn store(&self, key: &CredentialKey, secret: &SecretBytes) -> Result<(), CredentialError>;

    /// Loads a credential; returns `Ok(None)` when it does not exist.
    fn load(&self, key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError>;

    /// Deletes one credential; deleting a missing credential is not an error.
    fn delete(&self, key: &CredentialKey) -> Result<(), CredentialError>;

    /// Deletes every credential of a provider (sign-out).
    fn delete_provider(&self, provider: &ProviderId) -> Result<(), CredentialError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_bytes_never_print_their_content() {
        let secret = SecretBytes::new(b"super-secret-arl".to_vec());
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        assert_eq!(secret.expose(), b"super-secret-arl");
    }

    #[test]
    fn credential_key_builds_the_store_account_name() {
        let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
        assert_eq!(key.account(), "deezer.session_cookie");
        assert_eq!(CredentialKind::ALL, [CredentialKind::SessionCookie]);
    }

    #[test]
    fn credential_errors_keep_their_kind_and_cause() {
        let not_found = CredentialError::NotFound;
        assert!(not_found.to_string().contains("not found"));
        let denied = CredentialError::denied(std::io::Error::other("platform denied"));
        assert!(std::error::Error::source(&denied).is_some());
        assert!(denied.to_string().contains("denied"));
        let other = CredentialError::other(std::io::Error::other("boom"));
        assert!(other.to_string().contains("boom"));
    }
}
