#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."
if [ ! -x "./node_modules/.bin/tauri" ]; then
  npm install --registry=https://registry.npmmirror.com
fi
exec ./node_modules/.bin/tauri build
