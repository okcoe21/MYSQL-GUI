#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"

BINARY_PATH="${1:-${ROOT_DIR}/target/release/mysql-gui}"
OUTPUT_PATH="${2:-${ROOT_DIR}/mysql-gui-x86_64.AppImage}"

if [ ! -f "${BINARY_PATH}" ]; then
    echo "Error: Binary not found at ${BINARY_PATH}"
    echo "Run 'cargo build --release' first or pass the path to mysql-gui as arg 1."
    exit 1
fi

APPDIR="$(mktemp -d /tmp/mysql-gui-appdir.XXXXXX)"
chmod 755 "${APPDIR}"
cleanup() {
    rm -rf "${APPDIR}" "${DOWNLOADED_TOOL:-}"
}
trap cleanup EXIT

echo "--> Preparing AppDir at ${APPDIR}..."
mkdir -p "${APPDIR}/usr/bin"
mkdir -p "${APPDIR}/usr/lib"
mkdir -p "${APPDIR}/usr/share/applications"
mkdir -p "${APPDIR}/usr/share/icons/hicolor/256x256/apps"

# Copy binary
cp "${BINARY_PATH}" "${APPDIR}/usr/bin/mysql-gui"
chmod +x "${APPDIR}/usr/bin/mysql-gui"

# Copy AppRun
cp "${SCRIPT_DIR}/AppRun" "${APPDIR}/AppRun"
chmod +x "${APPDIR}/AppRun"

# Copy desktop file
cp "${ROOT_DIR}/assets/mysql-gui.desktop" "${APPDIR}/mysql-gui.desktop"
cp "${ROOT_DIR}/assets/mysql-gui.desktop" "${APPDIR}/usr/share/applications/mysql-gui.desktop"

# Copy icons
cp "${ROOT_DIR}/assets/icons/mysql-gui.png" "${APPDIR}/mysql-gui.png"
cp "${ROOT_DIR}/assets/icons/mysql-gui.png" "${APPDIR}/.DirIcon"
cp "${ROOT_DIR}/assets/icons/mysql-gui.png" "${APPDIR}/usr/share/icons/hicolor/256x256/apps/mysql-gui.png"

# Obtain appimagetool if not in PATH (require SHA-256 verification when downloading)
APPIMAGETOOL=""
DOWNLOADED_TOOL=""
if command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL="appimagetool"
else
    if [ -z "${APPIMAGETOOL_SHA256:-}" ]; then
        echo "Error: appimagetool not found in PATH."
        echo "Install appimagetool locally, or set APPIMAGETOOL_SHA256 (and optionally APPIMAGETOOL_URL) to verify a downloaded copy."
        exit 1
    fi
    TOOL_URL="${APPIMAGETOOL_URL:-https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-x86_64.AppImage}"
    DOWNLOADED_TOOL="$(mktemp "${TMPDIR:-/tmp}/appimagetool.XXXXXX.AppImage")"
    echo "--> Downloading appimagetool from ${TOOL_URL}..."
    curl -fsSLo "${DOWNLOADED_TOOL}" "${TOOL_URL}"
    echo "${APPIMAGETOOL_SHA256}  ${DOWNLOADED_TOOL}" | sha256sum -c -
    chmod +x "${DOWNLOADED_TOOL}"
    APPIMAGETOOL="${DOWNLOADED_TOOL}"
fi

echo "--> Building AppImage to ${OUTPUT_PATH}..."
# In Docker/CI or environments without FUSE, pass --appimage-extract-and-run
if [ -n "${APPIMAGE_EXTRACT_AND_RUN:-}" ] || ! [ -c /dev/fuse ]; then
    ARCH=x86_64 "${APPIMAGETOOL}" --appimage-extract-and-run --no-appstream "${APPDIR}" "${OUTPUT_PATH}"
else
    ARCH=x86_64 "${APPIMAGETOOL}" --no-appstream "${APPDIR}" "${OUTPUT_PATH}"
fi

echo "--> AppImage created successfully: ${OUTPUT_PATH}"
ls -lh "${OUTPUT_PATH}"
