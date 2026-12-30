use std::error::Error as _;

use deezly_domain::credential::{CredentialKey, CredentialKind, CredentialStore, SecretBytes};
use deezly_domain::ids::ProviderId;
use security_framework::base::Error as PlatformError;

use crate::{
    ERR_SEC_AUTH_FAILED, ERR_SEC_INTERACTION_NOT_ALLOWED, ERR_SEC_MISSING_ENTITLEMENT,
    ERR_SEC_NOT_AVAILABLE, ERR_SEC_USER_CANCELED, KeychainCredentialStore, MemoryCredentialStore,
    map_platform_error,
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
fn keychain_store_is_constructible_without_touching_the_keychain() {
    let store = KeychainCredentialStore::new();
    let copied = store;
    assert_eq!(format!("{copied:?}"), "KeychainCredentialStore");
}
