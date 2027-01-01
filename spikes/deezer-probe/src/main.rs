//! Deezer live-verification probe (isolated M3 spike, ADR 0015).
//! Not product code; excluded from the workspace and CI (R9).

#![forbid(unsafe_code)]

mod audio;
mod crypto;
mod gateway;
mod http;
mod key;
mod live;
mod report;

use std::io::Read;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use deezly_domain::credential::{
    CredentialError, CredentialKey, CredentialKind, CredentialStore, SecretBytes,
};
use deezly_domain::ids::ProviderId;
use deezly_keychain::{KEYCHAIN_SERVICE, KeychainCredentialStore};
use zeroize::Zeroizing;

use crate::live::Config;
use crate::report::Recorder;

const DEFAULT_TRACK_ID: i64 = 3_135_556;

enum Parsed {
    Run(Config),
    StoreCredential,
    Help,
    Error(&'static str),
}

fn parse_track_id(raw: &str) -> Option<i64> {
    raw.trim().parse::<i64>().ok().filter(|id| *id > 0)
}

fn parse_args<I: Iterator<Item = String>>(mut args: I) -> Parsed {
    let mut allow_writes = false;
    let mut store_credential = false;
    let mut track_id = DEFAULT_TRACK_ID;
    let mut full_track = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Parsed::Help,
            "--store-credential" => store_credential = true,
            "--allow-writes" => allow_writes = true,
            "--full-track" => full_track = true,
            "--track-id" => {
                let Some(raw) = args.next() else {
                    return Parsed::Error("--track-id requires a value");
                };
                let Some(id) = parse_track_id(&raw) else {
                    return Parsed::Error("--track-id must be a positive integer");
                };
                track_id = id;
            }
            _ => {
                if let Some(raw) = arg.strip_prefix("--track-id=") {
                    let Some(id) = parse_track_id(raw) else {
                        return Parsed::Error("--track-id must be a positive integer");
                    };
                    track_id = id;
                } else {
                    // Never echo an unexpected argument: it could contain a secret.
                    return Parsed::Error("unknown argument (value not echoed)");
                }
            }
        }
    }
    if store_credential {
        if allow_writes || full_track || track_id != DEFAULT_TRACK_ID {
            return Parsed::Error("--store-credential cannot be combined with other options");
        }
        return Parsed::StoreCredential;
    }
    Parsed::Run(Config {
        allow_writes,
        track_id,
        full_track,
    })
}

fn print_usage() {
    println!("deezer-probe - isolated Deezer live verification probe (M3, ADR 0015)");
    println!();
    println!(
        "Usage: deezer-probe [--allow-writes] [--full-track] [--track-id <id>] [--store-credential] [--help]"
    );
    println!();
    println!("Options:");
    println!("  --allow-writes    Run the approved M3-R2 account writes: one temporary private");
    println!("                    playlist 'Deezly probe' (created, modified, deleted), one");
    println!("                    known track added/removed in favourites with prior state");
    println!("                    restored, and one log.listen transition report.");
    println!("  --full-track      Also fetch the complete track in memory (bounded to 64 MiB),");
    println!("                    decrypt it and decode every frame strictly before exit (M3-R1");
    println!(
        "                    full-track live check). Read-only; runs after the 128 KiB prefix"
    );
    println!("                    checks. Prints only lengths, counts and format identifiers.");
    println!("  --track-id <id>   Known Deezer track id (default {DEFAULT_TRACK_ID}).");
    println!("  --store-credential");
    println!("                    Read a 192-character hexadecimal ARL from stdin and store it");
    println!(
        "                    in the macOS Keychain through KeychainCredentialStore. It prints"
    );
    println!("                    only length/hex booleans and never echoes the value. Example:");
    println!(
        "                    read -rs ARL; printf '%s' \"$ARL\" | deezer-probe --store-credential"
    );
    println!("  --help            Show this help.");
    println!();
    println!(
        "Credential: stored and read only through KeychainCredentialStore (service {KEYCHAIN_SERVICE},"
    );
    println!("account deezer.session_cookie). --store-credential keeps the item for the next run;");
    println!("probe runs delete it at exit, including Ctrl+C.");
    println!("The probe never prints the ARL, tokens, key material, signed URLs or user data.");
}

fn print_missing_credential() {
    println!("No usable Deezer session cookie was found in the macOS Keychain.");
    println!(
        "Store it through the probe (hidden input, no command-line argument, no shell history; /usr/bin/security -w truncates input at 128 characters and must not be used):"
    );
    println!("  read -rs ARL");
    println!(
        "  printf '%s' \"$ARL\" | ./spikes/deezer-probe/target/release/deezer-probe --store-credential"
    );
    println!("  unset ARL");
    println!(
        "Paste the ARL after the read command and press Enter; nothing is displayed. --store-credential keeps the item for the next probe run; the probe reads it only through KeychainCredentialStore and each probe run deletes it at exit."
    );
}

fn trim_ascii_whitespace(mut bytes: &[u8]) -> &[u8] {
    while let Some((first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    while let Some((last, rest)) = bytes.split_last() {
        if last.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

fn credential_shape(bytes: &[u8]) -> (usize, bool, bool) {
    let trimmed = trim_ascii_whitespace(bytes);
    let hex = !trimmed.is_empty() && trimmed.iter().all(|byte| byte.is_ascii_hexdigit());
    (trimmed.len(), trimmed.len() == 192, hex)
}

fn store_trimmed_credential(
    store: &dyn CredentialStore,
    key: &CredentialKey,
    trimmed: &[u8],
) -> Result<(), CredentialError> {
    let secret = SecretBytes::new(trimmed.to_vec());
    store.store(key, &secret)
}

fn store_credential_from_stdin(store: &dyn CredentialStore, key: &CredentialKey) -> ExitCode {
    let mut input = Vec::new();
    let read = std::io::stdin().lock().take(4097).read_to_end(&mut input);
    if read.is_err() {
        eprintln!("error: could not read the credential from stdin");
        return ExitCode::from(2);
    }
    let input = Zeroizing::new(input);
    let trimmed = trim_ascii_whitespace(&input);
    let (length, length_ok, hex) = credential_shape(trimmed);
    println!(
        "INFO | keychain.store | arl_length={length} expected_length_ok={length_ok} arl_hex={hex}"
    );
    if !length_ok || !hex {
        eprintln!(
            "error: credential not stored; expected exactly 192 hexadecimal characters on stdin"
        );
        return ExitCode::from(2);
    }
    match store_trimmed_credential(store, key, trimmed) {
        Ok(()) => {
            println!(
                "INFO | keychain.store | stored=true service={KEYCHAIN_SERVICE} account=deezer.session_cookie"
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!(
                "INFO | keychain.store | stored=false kind={}",
                credential_error_kind(&error)
            );
            ExitCode::from(1)
        }
    }
}

fn credential_error_kind(error: &CredentialError) -> &'static str {
    match error {
        CredentialError::NotFound => "not_found",
        CredentialError::Denied(_) => "denied",
        CredentialError::Unavailable(_) => "unavailable",
        CredentialError::Other(_) => "other",
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let store = KeychainCredentialStore::new();
    let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
    let config = match parse_args(std::env::args().skip(1)) {
        Parsed::Help => {
            print_usage();
            return ExitCode::SUCCESS;
        }
        Parsed::Error(message) => {
            eprintln!("error: {message}");
            print_usage();
            return ExitCode::from(2);
        }
        Parsed::StoreCredential => return store_credential_from_stdin(&store, &key),
        Parsed::Run(config) => config,
    };
    let secret = match store.load(&key) {
        Ok(Some(secret)) => secret,
        Ok(None) => {
            print_missing_credential();
            return ExitCode::from(2);
        }
        Err(error) => {
            println!(
                "INFO | keychain.load | FAIL | kind={}",
                credential_error_kind(&error)
            );
            print_missing_credential();
            return ExitCode::from(2);
        }
    };
    let arl = match std::str::from_utf8(secret.expose()) {
        Ok(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                drop(secret);
                println!("INFO | keychain.load | FAIL | empty_item=true");
                print_missing_credential();
                return ExitCode::from(2);
            }
            Zeroizing::new(trimmed.to_string())
        }
        Err(_) => {
            drop(secret);
            println!("INFO | keychain.load | FAIL | utf8=false");
            print_missing_credential();
            return ExitCode::from(2);
        }
    };
    drop(secret);
    println!(
        "INFO | keychain.load | source=KeychainCredentialStore service={KEYCHAIN_SERVICE} account=deezer.session_cookie loaded=true"
    );

    let mut recorder = Recorder::new();
    let cancelled = Arc::new(AtomicBool::new(false));
    let signal_failed = Arc::new(AtomicBool::new(false));
    let watcher = {
        let cancelled = Arc::clone(&cancelled);
        let signal_failed = Arc::clone(&signal_failed);
        tokio::spawn(async move {
            match tokio::signal::ctrl_c().await {
                Ok(()) => cancelled.store(true, Ordering::SeqCst),
                Err(_) => signal_failed.store(true, Ordering::SeqCst),
            }
        })
    };
    live::run(&mut recorder, &config, arl, cancelled.as_ref()).await;
    watcher.abort();
    let interrupted = cancelled.load(Ordering::SeqCst);
    if interrupted {
        recorder.gap(
            "run.interrupted",
            "Ctrl+C received; live requests stopped at the next safe boundary (in-progress write cleanup completed) and the transcript is incomplete",
        );
    } else if signal_failed.load(Ordering::SeqCst) {
        recorder.info("signal.watcher", "handler_unavailable=true");
    }

    recorder.section("Cleanup");
    let mut cleanup_ok = true;
    match store.delete(&key) {
        Ok(()) => recorder.info("keychain.delete", "delete=ok"),
        Err(error) => {
            cleanup_ok = false;
            recorder.fail(
                "keychain.delete",
                &format!("delete=error kind={}", credential_error_kind(&error)),
            );
        }
    }
    match store.load(&key) {
        Ok(None) => recorder.ok(
            "keychain.delete",
            &format!(
                "item_absent_after_exit=true service={KEYCHAIN_SERVICE} account=deezer.session_cookie"
            ),
        ),
        Ok(Some(_)) => {
            cleanup_ok = false;
            recorder.fail("keychain.delete", "item_absent_after_exit=false");
        }
        Err(error) => {
            cleanup_ok = false;
            recorder.fail(
                "keychain.delete",
                &format!(
                    "verification_error kind={}",
                    credential_error_kind(&error)
                ),
            );
        }
    }
    if !cleanup_ok {
        recorder.info(
            "keychain.fallback",
            &format!(
                "run /usr/bin/security delete-generic-password -s {KEYCHAIN_SERVICE} -a deezer.session_cookie"
            ),
        );
    }

    let passed = recorder.finish();
    if interrupted {
        ExitCode::from(130)
    } else if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingStore {
        stored: Mutex<Option<Vec<u8>>>,
    }

    impl CredentialStore for RecordingStore {
        fn store(&self, _key: &CredentialKey, secret: &SecretBytes) -> Result<(), CredentialError> {
            *self.stored.lock().expect("lock") = Some(secret.expose().to_vec());
            Ok(())
        }

        fn load(&self, _key: &CredentialKey) -> Result<Option<SecretBytes>, CredentialError> {
            Ok(None)
        }

        fn delete(&self, _key: &CredentialKey) -> Result<(), CredentialError> {
            Ok(())
        }

        fn delete_provider(&self, _provider: &ProviderId) -> Result<(), CredentialError> {
            Ok(())
        }
    }

    #[test]
    fn parse_store_mode_rejects_extra_arguments() {
        let ok = parse_args(["--store-credential"].into_iter().map(String::from));
        assert!(matches!(ok, Parsed::StoreCredential));
        let extra = parse_args(
            ["--store-credential", "--bogus"]
                .into_iter()
                .map(String::from),
        );
        assert!(matches!(extra, Parsed::Error(_)));
        let combined = parse_args(
            ["--allow-writes", "--store-credential"]
                .into_iter()
                .map(String::from),
        );
        assert!(matches!(combined, Parsed::Error(_)));
        let combined_full = parse_args(
            ["--full-track", "--store-credential"]
                .into_iter()
                .map(String::from),
        );
        assert!(matches!(combined_full, Parsed::Error(_)));
    }

    #[test]
    fn parse_full_track_mode_is_read_only_by_default() {
        match parse_args(["--full-track"].into_iter().map(String::from)) {
            Parsed::Run(config) => {
                assert!(config.full_track);
                assert!(!config.allow_writes);
                assert_eq!(config.track_id, DEFAULT_TRACK_ID);
            }
            _ => panic!("expected a read-only full-track run"),
        }
    }

    #[test]
    fn store_path_passes_the_exact_validated_bytes_to_the_store() {
        let store = RecordingStore::default();
        let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
        let valid = "ab".repeat(96);
        let padded = format!("\n {valid} \n");
        let trimmed = trim_ascii_whitespace(padded.as_bytes());
        let (length, length_ok, hex) = credential_shape(trimmed);
        assert_eq!((length, length_ok, hex), (192, true, true));
        store_trimmed_credential(&store, &key, trimmed).expect("store");
        let stored = store.stored.lock().expect("lock").clone();
        assert_eq!(stored.as_deref(), Some(valid.as_bytes()));
    }

    #[test]
    fn credential_shape_requires_exactly_192_hex_characters() {
        let valid = format!("\n  {}  \n", "a".repeat(192));
        assert_eq!(credential_shape(valid.as_bytes()), (192, true, true));
        let truncated = "a".repeat(128);
        assert_eq!(credential_shape(truncated.as_bytes()), (128, false, true));
        let non_hex = format!("{}g", "a".repeat(191));
        assert_eq!(credential_shape(non_hex.as_bytes()), (192, true, false));
        assert_eq!(credential_shape(b""), (0, false, false));
    }

    #[test]
    fn trim_ascii_whitespace_keeps_inner_bytes() {
        assert_eq!(trim_ascii_whitespace(b" \t a b \r\n"), b"a b");
        assert_eq!(trim_ascii_whitespace(b"   "), b"");
    }
}
