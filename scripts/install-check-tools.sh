#!/usr/bin/env bash
# Installs the pinned CI check tools from their official GitHub releases,
# verifies their SHA-256 checksums and copies the binaries into <destination>/bin.
#
# Pinned versions (ADR 0012; maintainer decision M1-R3):
#   cargo-deny     0.22.3  (EmbarkStudios/cargo-deny, aarch64-apple-darwin)
#   cargo-nextest  0.9.154 (nextest-rs/nextest, universal-apple-darwin)
#   gitleaks       8.30.1  (gitleaks/gitleaks, darwin_arm64)
#
# Checksum sources, verified on 2026-12-27 on macOS arm64:
#   https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-aarch64-apple-darwin.tar.gz.sha256
#   https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-universal-apple-darwin.sha256
#   https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_checksums.txt
# The nextest release publishes no aarch64-only macOS tarball; the verified
# universal-apple-darwin tarball is used. Details and dates:
# docs/research/2026-12-27-rust-dependencies.md section 5.
#
# Usage:
#   scripts/install-check-tools.sh [destination] [tool ...]
# destination defaults to target/check-tools. tool is one of deny, nextest,
# gitleaks (default: all three). Supported host: macOS on Apple Silicon.

set -euo pipefail

destination="${1:-target/check-tools}"
if [ "$#" -gt 0 ]; then
  shift
fi
if [ "$#" -eq 0 ]; then
  set -- deny nextest gitleaks
fi

for requested in "$@"; do
  case "$requested" in
    deny | nextest | gitleaks) ;;
    *)
      echo "unknown check tool: $requested (expected deny, nextest or gitleaks)" >&2
      exit 2
      ;;
  esac
done
tools=" $* "

bin_dir="$destination/bin"
download_dir="$destination/downloads"
mkdir -p "$bin_dir" "$download_dir"

want() {
  case "$tools" in
    *" $1 "*) return 0 ;;
    *) return 1 ;;
  esac
}

fetch() {
  local url="$1"
  local asset="$2"
  local sha256="$3"
  local path="$download_dir/$asset"
  curl --fail --silent --show-error --location --retry 3 --output "$path" "$url"
  printf '%s  %s\n' "$sha256" "$path" | shasum -a 256 -c -
}

install_binary() {
  local asset="$1"
  local binary="$2"
  local extract_dir="$destination/extract"
  rm -rf "$extract_dir"
  mkdir -p "$extract_dir"
  tar -xzf "$download_dir/$asset" -C "$extract_dir"
  local found
  found="$(find "$extract_dir" -type f -name "$binary" -print -quit)"
  if [ -z "$found" ]; then
    echo "binary $binary not found in $asset" >&2
    exit 1
  fi
  install -m 0755 "$found" "$bin_dir/$binary"
  rm -rf "$extract_dir"
}

if want deny; then
  version="0.22.3"
  asset="cargo-deny-$version-aarch64-apple-darwin.tar.gz"
  fetch \
    "https://github.com/EmbarkStudios/cargo-deny/releases/download/$version/$asset" \
    "$asset" \
    "be9bf38764d7b87998a27cd1897e507161bd6ac18fca12609cb292b6853ba4c9"
  install_binary "$asset" cargo-deny
  echo "cargo-deny $version installed in $bin_dir"
fi

if want nextest; then
  version="0.9.154"
  asset="cargo-nextest-$version-universal-apple-darwin.tar.gz"
  fetch \
    "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$version/$asset" \
    "$asset" \
    "0418664e66de28e13d9e2cf8c3e0db947b2f59c6d5133c593538aef4e23f4ca8"
  install_binary "$asset" cargo-nextest
  echo "cargo-nextest $version installed in $bin_dir"
fi

if want gitleaks; then
  version="8.30.1"
  asset="gitleaks_${version}_darwin_arm64.tar.gz"
  fetch \
    "https://github.com/gitleaks/gitleaks/releases/download/v$version/$asset" \
    "$asset" \
    "b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5"
  install_binary "$asset" gitleaks
  echo "gitleaks $version installed in $bin_dir"
fi
