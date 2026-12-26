#!/usr/bin/env bash
# Build a distributable DMG with hdiutil directly (no Finder AppleScript required).
set -euo pipefail
cd "$(dirname "$0")/.."
APP="src-tauri/target/release/bundle/macos/ReadBook Ultra.app"
OUT_DIR="src-tauri/target/release/bundle/dmg"
VER="$(python3 -c "import json;print(json.load(open('src-tauri/tauri.conf.json'))['version'])")"
DMG="$OUT_DIR/ReadBook Ultra_${VER}_x64.dmg"
if [ ! -d "$APP" ]; then
  echo "未找到 $APP，请先执行 make build" >&2
  exit 1
fi
mkdir -p "$OUT_DIR"
STAGING="$(mktemp -d /tmp/rb-ultra-dmg.XXXXXX)"
trap 'rm -rf "$STAGING"' EXIT
ditto "$APP" "$STAGING/ReadBook Ultra.app"
ln -s /Applications "$STAGING/Applications"
rm -f "$DMG"
hdiutil create -volname "ReadBook Ultra" -srcfolder "$STAGING" -ov -format UDZO -imagekey zlib-level=9 "$DMG"
echo "DMG created: $(pwd)/$DMG"
