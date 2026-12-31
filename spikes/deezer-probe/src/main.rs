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

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use deezly_domain::credential::{CredentialError, CredentialKey, CredentialKind, CredentialStore};
use deezly_domain::ids::ProviderId;
use deezly_keychain::{KEYCHAIN_SERVICE, KeychainCredentialStore};
use zeroize::Zeroizing;

use crate::live::Config;
use crate::report::Recorder;

const DEFAULT_TRACK_ID: i64 = 3_135_556;

enum Parsed {
    Run(Config),
    Help,
    Error(&'static str),
}

fn parse_track_id(raw: &str) -> Option<i64> {
    raw.trim().parse::<i64>().ok().filter(|id| *id > 0)
}

fn parse_args<I: Iterator<Item = String>>(mut args: I) -> Parsed {
    let mut allow_writes = false;
    let mut track_id = DEFAULT_TRACK_ID;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Parsed::Help,
            "--allow-writes" => allow_writes = true,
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
    Parsed::Run(Config {
        allow_writes,
        track_id,
    })
}

fn print_usage() {
    println!("deezer-probe - isolated Deezer live verification probe (M3, ADR 0015)");
    println!();
    println!("Usage: deezer-probe [--allow-writes] [--track-id <id>] [--help]");
    println!();
    println!("Options:");
    println!("  --allow-writes    Run the approved M3-R2 account writes: one temporary private");
    println!("                    playlist 'Deezly probe' (created, modified, deleted), one");
    println!("                    known track added/removed in favourites with prior state");
    println!("                    restored, and one log.listen transition report.");
    println!("  --track-id <id>   Known Deezer track id (default {DEFAULT_TRACK_ID}).");
    println!("  --help            Show this help.");
    println!();
    println!("Credential: read only through KeychainCredentialStore (service {KEYCHAIN_SERVICE},");
    println!("account deezer.session_cookie) and deleted at exit, including Ctrl+C.");
    println!("The probe never prints the ARL, tokens, key material, signed URLs or user data.");
}

fn print_missing_credential() {
    println!("No usable Deezer session cookie was found in the macOS Keychain.");
    println!(
        "Store it interactively (the value is not passed on the command line and stays out of shell history):"
    );
    println!(
        "  /usr/bin/security add-generic-password -U -s {KEYCHAIN_SERVICE} -a deezer.session_cookie -w"
    );
    println!(
        "Type the ARL when prompted. The probe reads it only through KeychainCredentialStore and deletes the item at exit."
    );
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
        Parsed::Run(config) => config,
    };

    let store = KeychainCredentialStore::new();
    let key = CredentialKey::new(ProviderId::new("deezer"), CredentialKind::SessionCookie);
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
