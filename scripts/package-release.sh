#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-v0.1.0-alpha.1}"
TARGET_NAME="${2:-macos-26-tahoe}"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT/dist"
BIN_STAGE="$DIST_DIR/stage-bin"
KIT_STAGE="$DIST_DIR/stage-kit"

cd "$ROOT"

echo "==> Running tests and release build..."
cargo test --manifest-path tools/efisync/Cargo.toml
cargo build --release --manifest-path tools/efisync/Cargo.toml

EFISYNC="$ROOT/tools/efisync/target/release/efisync"

echo "==> Building and verifying all OpenCore profiles..."
for prof in install igpu nvidia; do
  "$EFISYNC" build --profile "$prof"
  "$EFISYNC" verify --profile "$prof" --cores 6
done
"$EFISYNC" scrub --check

echo "==> Staging release artifacts in dist/..."
rm -rf "$BIN_STAGE" "$KIT_STAGE"
mkdir -p "$BIN_STAGE" "$KIT_STAGE"

BIN_ARCHIVE="efisync-${VERSION}-x86_64-linux.tar.gz"
KIT_ARCHIVE="15arh05intosh-usb-kit-${TARGET_NAME}-${VERSION}.zip"
rm -f "$DIST_DIR/$BIN_ARCHIVE" "$DIST_DIR/$KIT_ARCHIVE" "$DIST_DIR/SHA256SUMS.txt"

# 1. Standalone efisync tarball
cp "$EFISYNC" "$BIN_STAGE/efisync"
strip "$BIN_STAGE/efisync"
cp LICENSE README.md "$BIN_STAGE/"
tar -C "$BIN_STAGE" -czf "$DIST_DIR/$BIN_ARCHIVE" efisync LICENSE README.md

# 2. Complete USB installer builder kit
cp "$BIN_STAGE/efisync" "$KIT_STAGE/efisync"
cp -a EFI config vendor tools manifest.toml manifest.lock.json smbios.example.toml README.md LICENSE "$KIT_STAGE/"
mkdir -p "$KIT_STAGE/docs"
cp docs/BIOS-AND-INSTALL.md "$KIT_STAGE/docs/"

# Ensure no build/local/sensitive artifacts leak into the kit
rm -rf \
  "$KIT_STAGE/tools/efisync" \
  "$KIT_STAGE/smbios.local.toml" \
  "$KIT_STAGE/.cache" \
  "$KIT_STAGE/.git"

(cd "$KIT_STAGE" && zip -qr "$DIST_DIR/$KIT_ARCHIVE" .)

# 3. Checksums
(cd "$DIST_DIR" && sha256sum "$BIN_ARCHIVE" "$KIT_ARCHIVE" > SHA256SUMS.txt)

rm -rf "$BIN_STAGE" "$KIT_STAGE"

echo "==> Created:"
ls -lh "$DIST_DIR/$BIN_ARCHIVE" "$DIST_DIR/$KIT_ARCHIVE" "$DIST_DIR/SHA256SUMS.txt"
cat "$DIST_DIR/SHA256SUMS.txt"
