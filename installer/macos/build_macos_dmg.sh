#!/usr/bin/env bash
set -euo pipefail

# Build macOS Apple Silicon (M-chip / aarch64-apple-darwin) .app, .dmg, and optional .pkg
# Usage:
#   bash installer/macos/build_macos_dmg.sh          # builds .app + .dmg
#   bash installer/macos/build_macos_dmg.sh --pkg    # builds .app + .dmg + .pkg

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "ERROR: This script must be run on macOS (Apple Silicon or Intel with Xcode CLT)." >&2
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
VERSION="3.0.0"
APP_NAME="敲除引物设计工具"
TARGET="aarch64-apple-darwin"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
BUILD_PKG=0

if [[ "${1:-}" == "--pkg" ]]; then
    BUILD_PKG=1
fi

echo "==> Checking Rust target: ${TARGET}"
if ! rustup target list --installed | grep -qx "${TARGET}"; then
    rustup target add "${TARGET}"
fi

echo "==> Building release binaries for ${TARGET}"
cd "${ROOT_DIR}"
cargo build --release --target "${TARGET}"

BIN_GUI="${ROOT_DIR}/target/${TARGET}/release/primer-designer-gui"
BIN_CLI="${ROOT_DIR}/target/${TARGET}/release/primer-designer"
DIST_DIR="${ROOT_DIR}/dist"
APP_BUNDLE="${DIST_DIR}/${APP_NAME}.app"
DMG_PATH="${DIST_DIR}/PrimerDesigner-${VERSION}-macOS-arm64.dmg"
PKG_PATH="${DIST_DIR}/PrimerDesigner-${VERSION}-macOS-arm64.pkg"
DMG_STAGE="${DIST_DIR}/.dmg_stage"

rm -rf "${APP_BUNDLE}" "${DMG_STAGE}" "${DMG_PATH}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources/data"

echo "==> Assembling ${APP_BUNDLE}"
cp "${SCRIPT_DIR}/Info.plist" "${APP_BUNDLE}/Contents/Info.plist"
cp "${BIN_GUI}" "${APP_BUNDLE}/Contents/MacOS/primer-designer-gui"
cp "${BIN_CLI}" "${APP_BUNDLE}/Contents/MacOS/primer-designer"
chmod +x "${APP_BUNDLE}/Contents/MacOS/primer-designer-gui" "${APP_BUNDLE}/Contents/MacOS/primer-designer"

cp "${ROOT_DIR}/assets/AppIcon.icns" "${APP_BUNDLE}/Contents/Resources/AppIcon.icns"
cp "${ROOT_DIR}/data/genome.fa.gz" "${APP_BUNDLE}/Contents/Resources/data/genome.fa.gz"
cp "${ROOT_DIR}/data/ann.gff3.gz" "${APP_BUNDLE}/Contents/Resources/data/ann.gff3.gz"
cp "${ROOT_DIR}/config.json.example" "${APP_BUNDLE}/Contents/Resources/config.json.example"
cp "${ROOT_DIR}/使用说明.txt" "${APP_BUNDLE}/Contents/Resources/使用说明.txt"

echo "==> Signing app bundle (identity: ${SIGN_IDENTITY})"
codesign --force --deep --sign "${SIGN_IDENTITY}" "${APP_BUNDLE}"
codesign --verify --deep --strict --verbose=2 "${APP_BUNDLE}"

echo "==> Creating DMG installer: ${DMG_PATH}"
mkdir -p "${DMG_STAGE}"
cp -R "${APP_BUNDLE}" "${DMG_STAGE}/"
ln -s /Applications "${DMG_STAGE}/Applications"
for attempt in 1 2 3; do
    if hdiutil create \
        -volname "${APP_NAME} v3.0" \
        -srcfolder "${DMG_STAGE}" \
        -ov \
        -format UDZO \
        "${DMG_PATH}"; then
        break
    fi
    if [[ "${attempt}" -eq 3 ]]; then
        echo "ERROR: hdiutil create failed after 3 attempts" >&2
        exit 1
    fi
    echo "hdiutil busy, retrying (${attempt}/3)..."
    sleep 3
done
rm -rf "${DMG_STAGE}"

if [[ "${BUILD_PKG}" -eq 1 ]]; then
    echo "==> Creating PKG installer: ${PKG_PATH}"
    rm -f "${PKG_PATH}"
    pkgbuild \
        --component "${APP_BUNDLE}" \
        --install-location "/Applications" \
        --identifier "com.primerdesigner.app" \
        --version "${VERSION}" \
        "${PKG_PATH}"
fi

echo "==> Done!"
ls -lh "${DIST_DIR}"
