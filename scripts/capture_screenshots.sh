#!/usr/bin/env bash
# Regenerate clean copyright-free gallery screenshots into docs/screenshots/.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd)"
python3 scripts/make_showcase_books.py /tmp/rb-ultra-showcase-books >/dev/null
OUT_DIR="$(mktemp -d /tmp/rb-shot-out.XXXXXX)"
DATA_DIR="$(mktemp -d /tmp/rb-shot-data.XXXXXX)"
APP_BIN="$ROOT/src-tauri/target/release/bundle/macos/ReadBook Ultra.app/Contents/MacOS/readbook-ultra"
if [ ! -x "$APP_BIN" ]; then
  echo "未找到已构建应用，请先执行 make build" >&2
  exit 1
fi

python3 - "$APP_BIN" "$ROOT/tests/capture_showcase.js" "$OUT_DIR" "$DATA_DIR" <<'PY'
import sys, os, json, time, shutil, subprocess
app_bin, script, out_dir, data_dir = sys.argv[1:5]
env = dict(os.environ, RB_E2E="1", RB_E2E_DIR=out_dir, RB_DATA_DIR=data_dir, RB_E2E_SCRIPT=script)
os.makedirs(os.path.join(out_dir, "shots"), exist_ok=True)
log_path = os.path.join(out_dir, "stdout.log")
with open(log_path, "w") as lf:
    proc = subprocess.Popen([app_bin], env=env, stdout=lf, stderr=subprocess.STDOUT)
state_path = os.path.join(out_dir, "showcase.json")
t0 = time.time()
d = None
while time.time() - t0 < 180:
    if os.path.exists(state_path):
        try:
            j = json.load(open(state_path))
            if j.get("done"):
                d = j
                break
        except Exception:
            pass
    if proc.poll() is not None:
        break
    time.sleep(1.5)
proc.terminate()
try:
    proc.wait(timeout=5)
except Exception:
    proc.kill()
if not d or d.get("error"):
    print("截图脚本未正常完成:", d)
    sys.exit(1)
dest = "docs/screenshots"
os.makedirs(dest, exist_ok=True)
for f in os.listdir(dest):
    if f.endswith(".png"):
        os.remove(os.path.join(dest, f))
count = 0
for s in d.get("shots", []):
    if s.get("ok") and os.path.exists(s["path"]):
        shutil.copy2(s["path"], os.path.join(dest, s["name"] + ".png"))
        count += 1
print("Saved", count, "screenshots to", os.path.abspath(dest))
PY
