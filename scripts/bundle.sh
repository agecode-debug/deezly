#!/usr/bin/env bash
# Build the Deezly.app bundle (ADR 0013, ADR 0014).
# The script is deterministic, needs no network access, and is never shipped
# inside the bundle.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TARGET="aarch64-apple-darwin"
APP_NAME="Deezly"
OUT_DIR="${OUT_DIR:-dist}"
APP_DIR="$OUT_DIR/$APP_NAME.app"
CONTENTS_DIR="$APP_DIR/Contents"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"

if [[ -z "$VERSION" ]]; then
  echo "error: could not read the workspace version from Cargo.toml" >&2
  exit 1
fi

if ! command -v codesign >/dev/null 2>&1; then
  echo "error: codesign is required (Xcode Command Line Tools)" >&2
  exit 1
fi

cargo build --release --locked --target "$TARGET" -p deezly-ui

rm -rf "$APP_DIR"
mkdir -p "$CONTENTS_DIR/MacOS" "$RESOURCES_DIR"

install -m 0755 "target/$TARGET/release/deezly" "$CONTENTS_DIR/MacOS/deezly"
sed "s/__VERSION__/$VERSION/g" packaging/Info.plist > "$CONTENTS_DIR/Info.plist"
cp LICENSE-MIT LICENSE-APACHE "$RESOURCES_DIR/"
plutil -lint "$CONTENTS_DIR/Info.plist" >/dev/null

codesign --force --sign - --options runtime --entitlements packaging/entitlements.plist "$APP_DIR"
codesign --verify --strict --verbose=2 "$APP_DIR"
echo "Entitlements:"
codesign -d --entitlements :- "$APP_DIR"
echo "Bundle built: $APP_DIR (version $VERSION)"
