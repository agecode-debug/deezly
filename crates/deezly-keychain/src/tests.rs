use std::error::Error as _;

use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::ids::ProviderId;
use security_framework::base::Error as PlatformError;

use crate::{
    ERR_SEC_AUTH_FAILED, ERR_SEC_INTERACTION_NOT_ALLOWED, ERR_SEC_ITEM_NOT_FOUND,
    ERR_SEC_MISSING_ENTITLEMENT, ERR_SEC_NOT_AVAILABLE, ERR_SEC_USER_CANCELED,
    MemoryCredentialStore, delete_all, deleted_result, loaded_secret, map_platform_error,
};

const SECRET_ONE: &[u8] = b"synthetic-secret-one";
const SECRET_TWO: &[u8] = b"synthetic-secret-two";

fn key(provider: &str) -> CredentialKey {
    CredentialKey::new(ProviderId::new(provider), CredentialKind::SessionCookie)
}

#[test]
fn memory_store_round_trips_overwrites_and_deletes_secrets() {
    let store = MemoryCredentialStore::new();
    let credential = key("deezer");
    assert!(store.load(&credential).expect("load cannot fail").is_none());

    store
        .store(&credential, &SecretBytes::new(SECRET_ONE.to_vec()))
        .expect("store cannot fail");
    assert_eq!(
        store
            .load(&credential)
            .expect("load cannot fail")
            .expect("stored secret")
            .expose(),
        SECRET_ONE
    );

    store
        .store(&credential, &SecretBytes::new(SECRET_TWO.to_vec()))
        .expect("store cannot fail");
    assert_eq!(
        store
            .load(&credential)
            .expect("load cannot fail")
            .expect("overwritten secret")
            .expose(),
        SECRET_TWO
    );

    store.delete(&credential).expect("delete cannot fail");
    assert!(store.load(&credential).expect("load cannot fail").is_none());
    store
        .delete(&credential)
        .expect("deleting a missing secret is not an error");
}

#[test]
fn memory_delete_provider_removes_only_that_provider() {
    let store = MemoryCredentialStore::new();
    let deezer = key("deezer");
    let local = key("local");
    store
        .store(&deezer, &SecretBytes::new(SECRET_ONE.to_vec()))
        .expect("store cannot fail");
    store
        .store(&local, &SecretBytes::new(SECRET_TWO.to_vec()))
        .expect("store cannot fail");

    store
        .delete_provider(&ProviderId::new("deezer"))
        .expect("delete_provider cannot fail");

    assert!(store.load(&deezer).expect("load cannot fail").is_none());
    assert_eq!(
        store
            .load(&local)
            .expect("load cannot fail")
            .expect("other provider secret")
            .expose(),
        SECRET_TWO
    );
    store
        .delete_provider(&ProviderId::new("missing"))
        .expect("deleting a missing provider is not an error");
}

#[test]
fn memory_store_debug_redacts_stored_secrets() {
    let store = MemoryCredentialStore::new();
    store
        .store(&key("deezer"), &SecretBytes::new(SECRET_ONE.to_vec()))
        .expect("store cannot fail");
    let debug = format!("{store:?}");
    assert!(!debug.contains("synthetic-secret-one"));
    assert!(debug.contains("[REDACTED]"));
}

#[test]
fn keychain_errors_map_to_closed_kinds_with_platform_cause() {
    let cases = [
        (ERR_SEC_AUTH_FAILED, "denied"),
        (ERR_SEC_USER_CANCELED, "denied"),
        (ERR_SEC_MISSING_ENTITLEMENT, "denied"),
        (ERR_SEC_NOT_AVAILABLE, "unavailable"),
        (ERR_SEC_INTERACTION_NOT_ALLOWED, "unavailable"),
        (-50, "credential store error"),
    ];
    for (code, expected_message) in cases {
        let mapped = map_platform_error(PlatformError::from_code(code));
        assert!(
            mapped.to_string().contains(expected_message),
            "code {code} mapped to {mapped}"
        );
        let source = mapped.source().expect("platform cause is preserved");
        assert_eq!(
            source
                .downcast_ref::<PlatformError>()
                .map(|error| error.code()),
            Some(code)
        );
    }
}

#[test]
fn load_converts_missing_item_to_none_and_keeps_other_errors() {
    let missing = loaded_secret(Err(PlatformError::from_code(ERR_SEC_ITEM_NOT_FOUND)))
        .expect("missing item maps to Ok(None)");
    assert!(missing.is_none());

    let loaded = loaded_secret(Ok(SECRET_ONE.to_vec()))
        .expect("successful load maps to Ok(Some)")
        .expect("secret is present");
    assert_eq!(loaded.expose(), SECRET_ONE);

    let denied = loaded_secret(Err(PlatformError::from_code(ERR_SEC_AUTH_FAILED)))
        .expect_err("other errors are preserved");
    assert!(denied.to_string().contains("denied"));
    assert_eq!(
        denied
            .source()
            .and_then(|cause| cause.downcast_ref::<PlatformError>())
            .map(|error| error.code()),
        Some(ERR_SEC_AUTH_FAILED)
    );
}

#[test]
fn delete_accepts_missing_item_and_keeps_other_errors() {
    assert!(
        deleted_result(Err(PlatformError::from_code(ERR_SEC_ITEM_NOT_FOUND))).is_ok(),
        "deleting a missing item succeeds"
    );
    assert!(deleted_result(Ok(())).is_ok());

    let unavailable = deleted_result(Err(PlatformError::from_code(
        ERR_SEC_INTERACTION_NOT_ALLOWED,
    )))
    .expect_err("other errors are preserved");
    assert!(unavailable.to_string().contains("unavailable"));
    assert_eq!(
        unavailable
            .source()
            .and_then(|cause| cause.downcast_ref::<PlatformError>())
            .map(|error| error.code()),
        Some(ERR_SEC_INTERACTION_NOT_ALLOWED)
    );
}

#[test]
fn delete_all_attempts_every_key_and_returns_first_error() {
    let keys = [
        CredentialKey::new(ProviderId::new("first"), CredentialKind::SessionCookie),
        CredentialKey::new(ProviderId::new("second"), CredentialKind::SessionCookie),
    ];
    let mut seen = Vec::new();
    let result = delete_all(keys, |key| {
        seen.push(key.provider.as_str().to_owned());
        if key.provider.as_str() == "first" {
            Err(CredentialError::denied(std::io::Error::other(
                "first failure",
            )))
        } else {
            Err(CredentialError::unavailable(std::io::Error::other(
                "second failure",
            )))
        }
    });
    assert_eq!(
        seen,
        vec!["first".to_owned(), "second".to_owned()],
        "every key is attempted"
    );
    let error = result.expect_err("the first error is returned");
    assert!(error.to_string().contains("denied"));
    assert!(error.to_string().contains("first failure"));
}
