#!/usr/bin/env bash
# Local macOS packaging helper.
#
# Usage:
#   ./package-macos.sh [--arch universal|native|arm64|x64] [--app-only] [--skip-build] [--install]
#   ./package-macos.sh --help
#
# Builds local artifacts unless --skip-build is supplied (defaults to universal).
# Applies an ad-hoc signature and recreates the DMG unless --app-only is supplied.
# Does not perform Apple notarization or publish a release.
#
# --install replaces /Applications/Vary AI.app after making a backup.
# Quit any existing instance before opening the installed version.
# No installation is performed without --install.
set -euo pipefail

APP_NAME="Vary AI"
INSTALL_PATH="/Applications/${APP_NAME}.app"
ARCH="universal"
APP_ONLY=0
DO_INSTALL=0
SKIP_BUILD=0

usage() {
  sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
  case "$1" in
    --arch)
      if [ $# -lt 2 ]; then echo "Error: --arch requires universal, native, arm64, or x64." >&2; exit 2; fi
      ARCH="$2"
      shift
      ;;
    --arch=*) ARCH="${1#--arch=}" ;;
    --app-only) APP_ONLY=1 ;;
    --install) DO_INSTALL=1 ;;
    --skip-build) SKIP_BUILD=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Error: this script supports macOS only." >&2
  exit 1
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$REPO_ROOT"

if [ ! -f package.json ] || [ ! -f src-tauri/tauri.conf.json ]; then
  echo "Error: package.json or src-tauri/tauri.conf.json is missing." >&2
  echo "      Run this script from the repository root." >&2
  exit 1
fi

if ! command -v pnpm >/dev/null 2>&1; then
  echo "Error: install pnpm and make it available on PATH." >&2
  exit 1
fi

RESOLVED_ARCH="$ARCH"
if [ "$RESOLVED_ARCH" = "native" ]; then
  case "$(uname -m)" in
    arm64|aarch64) RESOLVED_ARCH="arm64" ;;
    x86_64) RESOLVED_ARCH="x64" ;;
    *) echo "Error: unsupported host architecture: $(uname -m)" >&2; exit 1 ;;
  esac
fi

case "$RESOLVED_ARCH" in
  universal)
    RUST_TARGET="universal-apple-darwin"
    DMG_ARCH="universal"
    ;;
  arm64|aarch64)
    RUST_TARGET="aarch64-apple-darwin"
    DMG_ARCH="aarch64"
    ;;
  x64|x86_64)
    RUST_TARGET="x86_64-apple-darwin"
    DMG_ARCH="x64"
    ;;
  *)
    echo "Error: unsupported --arch value: $ARCH (expected universal, native, arm64, or x64)." >&2
    exit 2
    ;;
esac

VERSION="$(node -p "require('./package.json').version")"
BUNDLE_DIR="src-tauri/target/${RUST_TARGET}/release/bundle"
APP_PATH="${BUNDLE_DIR}/macos/${APP_NAME}.app"
DMG_PATH="${BUNDLE_DIR}/dmg/${APP_NAME}_${VERSION}_${DMG_ARCH}.dmg"

if [ "$SKIP_BUILD" -eq 0 ]; then
  echo "==> Building ${APP_NAME} ${VERSION} (${DMG_ARCH})"
  BUILD_ARGS=(-- --arch "$RESOLVED_ARCH")
  if [ "$APP_ONLY" -eq 1 ]; then
    BUILD_ARGS+=(--app-only)
  fi
  pnpm build:desktop "${BUILD_ARGS[@]}"
else
  echo "==> Skipping the build; using existing artifacts"
fi

if [ ! -d "$APP_PATH" ]; then
  echo "Error: application artifact not found: $APP_PATH" >&2
  exit 1
fi

echo "==> Applying an ad-hoc signature"
codesign --force --deep --sign - "$APP_PATH"
codesign --verify --deep --strict --verbose=2 "$APP_PATH"

echo "==> Checking architectures"
ARCHS="$(lipo -archs "$APP_PATH/Contents/MacOS/varyai")"
echo "    $ARCHS"
case "$DMG_ARCH" in
  universal)
    case "$ARCHS" in
      *arm64*x86_64*|*x86_64*arm64*) ;;
      *) echo "Warning: a universal arm64 + x86_64 binary was not detected." >&2 ;;
    esac
    ;;
  aarch64)
    case "$ARCHS" in
      *arm64*) ;;
      *) echo "Warning: an arm64 binary was not detected." >&2 ;;
    esac
    ;;
  x64)
    case "$ARCHS" in
      *x86_64*) ;;
      *) echo "Warning: an x86_64 binary was not detected." >&2 ;;
    esac
    ;;
esac

if [ "$APP_ONLY" -eq 0 ]; then
  echo "==> Recreating the DMG with the signed application"
  mkdir -p "$(dirname "$DMG_PATH")"
  node scripts/create-macos-dmg.mjs "$APP_PATH" "$DMG_PATH"
  hdiutil verify "$DMG_PATH" >/dev/null
  echo "    DMG verification passed"
fi

echo "==> Artifacts"
echo "    App: $APP_PATH"
if [ "$APP_ONLY" -eq 0 ]; then
  echo "    DMG: $DMG_PATH"
  echo "    SHA-256: $(shasum -a 256 "$DMG_PATH" | awk '{print $1}')"
fi
echo "    Note: local ad-hoc signature; not notarized by Apple."

if [ "$DO_INSTALL" -eq 1 ]; then
  STAMP="$(date +%Y%m%d-%H%M%S)"
  STAGED="/Applications/${APP_NAME}.app.installing-${STAMP}"
  BACKUP="/Applications/${APP_NAME}.app.backup-${STAMP}"

  echo "==> Installing to $INSTALL_PATH"
  ditto "$APP_PATH" "$STAGED"
  codesign --verify --deep --strict --verbose=2 "$STAGED"
  if [ -d "$INSTALL_PATH" ]; then
    mv "$INSTALL_PATH" "$BACKUP"
    echo "    Previous version backed up to: $BACKUP"
  fi
  if ! mv "$STAGED" "$INSTALL_PATH"; then
    [ -d "$BACKUP" ] && mv "$BACKUP" "$INSTALL_PATH"
    echo "Error: installation failed; rollback attempted." >&2
    exit 1
  fi
  codesign --verify --deep --strict --verbose=2 "$INSTALL_PATH"
  echo "    Installed: $INSTALL_PATH"

  if lsof -nP -iTCP:15721 -sTCP:LISTEN >/dev/null 2>&1; then
    echo "    Port 15721 is in use; an application instance may be running."
    echo "    Quit the existing instance before opening the newly installed version."
  fi
fi
