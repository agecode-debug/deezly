//! Verifies the ADR 0002 dependency rules from `cargo metadata` (M2 plan
//! increment 5, AGENT.md §7.A).

#![allow(
    clippy::unwrap_used,
    reason = "test helpers parse the trusted cargo metadata JSON document"
)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

const WORKSPACE_PACKAGES: [&str; 10] = [
    "deezly-domain",
    "deezly-provider-contract",
    "deezly-provider-fake",
    "deezly-provider-local",
    "deezly-provider-deezer",
    "deezly-audio",
    "deezly-store",
    "deezly-keychain",
    "deezly-app",
    "deezly-ui",
];

const PROVIDER_CRATES: [&str; 4] = [
    "deezly-provider-contract",
    "deezly-provider-fake",
    "deezly-provider-local",
    "deezly-provider-deezer",
];

fn metadata() -> Value {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .arg("metadata")
        .arg("--format-version")
        .arg("1")
        .arg("--no-deps")
        .arg("--locked")
        .arg("--manifest-path")
        .arg(manifest)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn packages(metadata: &Value) -> Vec<&Value> {
    metadata["packages"].as_array().unwrap().iter().collect()
}

fn package<'a>(metadata: &'a Value, name: &str) -> &'a Value {
    packages(metadata)
        .into_iter()
        .find(|package| package["name"] == name)
        .unwrap()
}

fn deps_of<'a>(package: &'a Value, kind: Option<&str>) -> Vec<&'a Value> {
    package["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|dependency| dependency.get("kind").and_then(Value::as_str) == kind)
        .collect()
}

fn dependency_names(package: &Value, kind: Option<&str>) -> BTreeSet<String> {
    deps_of(package, kind)
        .into_iter()
        .map(|dependency| dependency["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn workspace_contains_the_ten_planned_packages() {
    let metadata = metadata();
    let mut names: Vec<String> = packages(&metadata)
        .into_iter()
        .map(|package| package["name"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    let mut expected: Vec<String> = WORKSPACE_PACKAGES.into_iter().map(str::to_owned).collect();
    expected.sort();
    assert_eq!(names, expected);
}

#[test]
fn domain_depends_on_no_deezly_io_runtime_http_db_or_ui_crate() {
    let metadata = metadata();
    let domain = package(&metadata, "deezly-domain");
    for kind in [None, Some("build"), Some("dev")] {
        for dependency in deps_of(domain, kind) {
            let name = dependency["name"].as_str().unwrap();
            assert!(
                !name.starts_with("deezly-"),
                "deezly-domain must not depend on workspace crate {name}"
            );
            assert!(
                !matches!(
                    name,
                    "tokio"
                        | "reqwest"
                        | "rusqlite"
                        | "directories"
                        | "uuid"
                        | "eframe"
                        | "egui"
                        | "security-framework"
                ),
                "deezly-domain must not depend on {name}"
            );
        }
    }
}

#[test]
fn provider_crates_depend_only_on_domain_and_dev_contract() {
    let metadata = metadata();
    for crate_name in PROVIDER_CRATES {
        let provider = package(&metadata, crate_name);
        for kind in [None, Some("build")] {
            for dependency in deps_of(provider, kind) {
                let name = dependency["name"].as_str().unwrap();
                if name.starts_with("deezly-") {
                    assert_eq!(
                        name, "deezly-domain",
                        "{crate_name} may only depend on deezly-domain"
                    );
                }
            }
        }
        for dependency in deps_of(provider, Some("dev")) {
            let name = dependency["name"].as_str().unwrap();
            if name.starts_with("deezly-") {
                assert_eq!(
                    name, "deezly-provider-contract",
                    "{crate_name} may only dev-depend on deezly-provider-contract"
                );
            }
        }
    }
}

#[test]
fn only_app_depends_on_provider_implementations() {
    let metadata = metadata();
    for package in packages(&metadata) {
        let crate_name = package["name"].as_str().unwrap();
        for kind in [None, Some("build")] {
            for dependency in deps_of(package, kind) {
                let name = dependency["name"].as_str().unwrap();
                if PROVIDER_CRATES.contains(&name) {
                    assert_eq!(
                        crate_name, "deezly-app",
                        "{crate_name} must not depend on provider crate {name}"
                    );
                }
            }
        }
        if PROVIDER_CRATES.contains(&crate_name) || crate_name == "deezly-app" {
            for dependency in deps_of(package, Some("dev")) {
                let name = dependency["name"].as_str().unwrap();
                if name.starts_with("deezly-provider-") {
                    assert_eq!(
                        name, "deezly-provider-contract",
                        "{crate_name} dev-dependency {name} must be the contract suite"
                    );
                }
            }
        } else {
            for dependency in deps_of(package, Some("dev")) {
                let name = dependency["name"].as_str().unwrap();
                assert!(
                    !name.starts_with("deezly-provider-"),
                    "{crate_name} dev-depends on provider crate {name}"
                );
            }
        }
    }
    let app = package(&metadata, "deezly-app");
    let app_dependencies = dependency_names(app, None);
    assert!(app_dependencies.contains("deezly-provider-fake"));
    assert!(app_dependencies.contains("deezly-provider-local"));
    assert!(app_dependencies.contains("deezly-provider-deezer"));
    assert!(app_dependencies.contains("deezly-store"));
    assert!(app_dependencies.contains("deezly-keychain"));
    assert!(!app_dependencies.contains("deezly-ui"));
    assert!(!app_dependencies.contains("egui"));
    assert!(!app_dependencies.contains("eframe"));
}

#[test]
fn only_app_wires_store_and_keychain_implementations() {
    let metadata = metadata();
    for package in packages(&metadata) {
        let crate_name = package["name"].as_str().unwrap();
        if crate_name == "deezly-app" {
            continue;
        }
        for kind in [None, Some("build"), Some("dev")] {
            for dependency in deps_of(package, kind) {
                let name = dependency["name"].as_str().unwrap();
                assert!(
                    !matches!(name, "deezly-store" | "deezly-keychain"),
                    "{crate_name} must not depend on {name}; only deezly-app wires implementations"
                );
            }
        }
    }
}

#[test]
fn ui_references_no_provider_crate_and_no_library_depends_on_ui() {
    let metadata = metadata();
    let ui = package(&metadata, "deezly-ui");
    for kind in [None, Some("build"), Some("dev")] {
        for dependency in deps_of(ui, kind) {
            let name = dependency["name"].as_str().unwrap();
            assert!(
                !name.starts_with("deezly-provider-"),
                "deezly-ui must not reference provider crate {name}"
            );
        }
    }
    for name in dependency_names(ui, None) {
        if name.starts_with("deezly-") {
            assert!(
                name == "deezly-app" || name == "deezly-domain",
                "deezly-ui may only depend on deezly-app or deezly-domain, found {name}"
            );
        }
    }
    for package in packages(&metadata) {
        let crate_name = package["name"].as_str().unwrap();
        if crate_name == "deezly-ui" {
            continue;
        }
        for kind in [None, Some("build"), Some("dev")] {
            for dependency in deps_of(package, kind) {
                assert_ne!(
                    dependency["name"].as_str().unwrap(),
                    "deezly-ui",
                    "{crate_name} must not depend on deezly-ui"
                );
            }
        }
    }
}

#[test]
fn libraries_keep_the_domain_boundary() {
    let metadata = metadata();
    for crate_name in ["deezly-audio", "deezly-store", "deezly-keychain"] {
        let package = package(&metadata, crate_name);
        for kind in [None, Some("build")] {
            for dependency in deps_of(package, kind) {
                let name = dependency["name"].as_str().unwrap();
                if name.starts_with("deezly-") {
                    assert_eq!(
                        name, "deezly-domain",
                        "{crate_name} may only depend on deezly-domain"
                    );
                }
            }
        }
        for dependency in deps_of(package, Some("dev")) {
            let name = dependency["name"].as_str().unwrap();
            assert!(
                !name.starts_with("deezly-"),
                "{crate_name} dev-depends on workspace crate {name}"
            );
        }
    }
}
