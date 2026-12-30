//! Manual macOS `Keychain` verification (ADR 0007).
//!
//! These tests are ignored in CI because they touch the real login `Keychain`.
//! Run them on the reference Mac with:
//!
//! `cargo test -p deezly-keychain --test manual_keychain -- --ignored --exact manual_keychain_round_trip --nocapture`
//!
//! The synthetic values below are test fixtures, not real credentials. If a
//! step fails before cleanup, remove the leftover item with
//! `security delete-generic-password -s app.deezly.music.credentials -a deezly-checklist.session_cookie`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "manual checklist harness: a failed step must fail the command"
)]

use std::process::Command;

use deezly_domain::credential::{CredentialKey, CredentialKind, CredentialStore, SecretBytes};
use deezly_domain::ids::ProviderId;
use deezly_keychain::{KEYCHAIN_SERVICE, KeychainCredentialStore};

const SYNTHETIC_SECRET_ONE: &[u8] = b"deezly-keychain-checklist-synthetic-0001";
const SYNTHETIC_SECRET_TWO: &[u8] = b"deezly-keychain-checklist-synthetic-0002";
const CHILD_ENV: &str = "DEEZLY_KEYCHAIN_MANUAL_CHILD_SECRET";

fn manual_key() -> CredentialKey {
    CredentialKey::new(
        ProviderId::new("deezly-checklist"),
        CredentialKind::SessionCookie,
    )
}

#[test]
#[ignore = "touches the real macOS Keychain; manual checklist only"]
fn manual_keychain_round_trip() {
    let store = KeychainCredentialStore::new();
    let key = manual_key();
    let provider = key.provider.clone();
    store.delete_provider(&provider).unwrap();
    assert!(store.load(&key).unwrap().is_none());

    store
        .store(&key, &SecretBytes::new(SYNTHETIC_SECRET_ONE.to_vec()))
        .unwrap();
    let loaded = store.load(&key).unwrap().expect("stored item loads");
    assert_eq!(loaded.expose(), SYNTHETIC_SECRET_ONE);

    let listing = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            &key.account(),
        ])
        .output()
        .unwrap();
    assert!(
        listing.status.success(),
        "item must be visible in the login keychain"
    );
    let text = String::from_utf8_lossy(&listing.stdout);
    assert!(text.contains(KEYCHAIN_SERVICE));
    assert!(text.contains(&key.account()));
    assert!(text.contains("class: \"genp\""));
    let synthetic = String::from_utf8_lossy(SYNTHETIC_SECRET_ONE);
    assert!(!text.contains(synthetic.as_ref()));
    println!(
        "visible item: class genp, service {KEYCHAIN_SERVICE}, account {}",
        key.account()
    );

    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "manual_keychain_child_load"])
        .env(
            CHILD_ENV,
            String::from_utf8_lossy(SYNTHETIC_SECRET_ONE).as_ref(),
        )
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "child process must load the persisted item: {}",
        String::from_utf8_lossy(&child.stdout)
    );
    println!("relaunch persistence: a new process loaded the item");

    store
        .store(&key, &SecretBytes::new(SYNTHETIC_SECRET_TWO.to_vec()))
        .unwrap();
    assert_eq!(
        store
            .load(&key)
            .unwrap()
            .expect("overwritten item loads")
            .expose(),
        SYNTHETIC_SECRET_TWO
    );

    store.delete(&key).unwrap();
    assert!(store.load(&key).unwrap().is_none());
    let missing = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            &key.account(),
        ])
        .output()
        .unwrap();
    assert!(
        !missing.status.success(),
        "item must be absent after delete"
    );

    store
        .store(&key, &SecretBytes::new(SYNTHETIC_SECRET_ONE.to_vec()))
        .unwrap();
    store.delete_provider(&provider).unwrap();
    assert!(store.load(&key).unwrap().is_none());
    store.delete(&key).unwrap();
    println!("delete and delete_provider: item absent");
}

#[test]
#[ignore = "helper run by manual_keychain_round_trip in a child process"]
fn manual_keychain_child_load() {
    let Some(expected) = std::env::var_os(CHILD_ENV) else {
        return;
    };
    let store = KeychainCredentialStore::new();
    let loaded = store
        .load(&manual_key())
        .unwrap()
        .expect("persisted item loads in a new process");
    assert_eq!(loaded.expose(), expected.as_encoded_bytes());
}
