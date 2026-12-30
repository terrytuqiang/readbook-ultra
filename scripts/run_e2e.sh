#!/usr/bin/env bash
# Self-contained WebView E2E runner (uses demo samples + optional real books found on this machine).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$(pwd)"
export RB_E2E_SAMPLES_DIR="/tmp/rb-ultra-samples"
python3 scripts/make_demo_samples.py "$RB_E2E_SAMPLES_DIR" >/dev/null

EXTRA_JSON="$(python3 - <<'PY'
import os, json
base = os.environ.get("RB_TEST_BOOKS_DIR") or os.path.join(os.path.expanduser("~"), "Documents", "Books")
found = []
if os.path.isdir(base):
    azw3 = mobi = None
    for root, dirs, files in os.walk(base):
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))[:12]
        for f in sorted(files):
            p = os.path.join(root, f)
            fl = f.lower()
            if azw3 is None and fl.endswith(".azw3"):
                azw3 = p
            if mobi is None and fl.endswith(".mobi"):
                mobi = p
        if azw3 and mobi:
            break
    for p in (azw3, mobi):
        if p and os.path.getsize(p) < 200 * 1024 * 1024:
            found.append(p)
print(json.dumps(found, ensure_ascii=False))
PY
)"

OUT_DIR="$(mktemp -d /tmp/rb-e2e-out.XXXXXX)"
DATA_DIR="$(mktemp -d /tmp/rb-e2e-data.XXXXXX)"
APP_BIN="$ROOT/src-tauri/target/release/bundle/macos/ReadBook Ultra.app/Contents/MacOS/readbook-ultra"
if [ ! -x "$APP_BIN" ]; then
  echo "未找到已构建应用，请先执行 make build" >&2
  exit 1
fi

python3 - "$APP_BIN" "$ROOT/tests/e2e_suite.js" "$OUT_DIR" "$DATA_DIR" "$EXTRA_JSON" <<'PY'
import sys, os, json, time, subprocess
app_bin, script, out_dir, data_dir, extra_json = sys.argv[1:6]
env = dict(os.environ, RB_E2E="1", RB_E2E_DIR=out_dir, RB_DATA_DIR=data_dir,
           RB_E2E_SCRIPT=script, RB_E2E_EXTRA_PATHS=extra_json)
log_path = os.path.join(out_dir, "stdout.log")
with open(log_path, "w") as lf:
    proc = subprocess.Popen([app_bin], env=env, stdout=lf, stderr=subprocess.STDOUT)
report_path = os.path.join(out_dir, "report.json")
t0 = time.time()
d = None
while time.time() - t0 < 480:
    if os.path.exists(report_path):
        try:
            j = json.load(open(report_path))
            if j.get("done"):
                d = j
                break
        except Exception:
            pass
    if proc.poll() is not None:
        break
    time.sleep(2)
proc.terminate()
try:
    proc.wait(timeout=5)
except Exception:
    proc.kill()
if not d:
    print("E2E 未在规定时间内完成，日志见", log_path)
    sys.exit(1)
s = d.get("summary", {})
for c in d.get("cases", []):
    tag = "PASS" if c.get("pass") else "FAIL"
    extra = c.get("error") or (c.get("detail") if isinstance(c.get("detail"), dict) and c["detail"].get("skipped") else "")
    print(tag, c["name"], str(c.get("ms")) + "ms", str(extra)[:160] if extra else "")
print("SUMMARY:", s)
print("Report:", report_path)
sys.exit(0 if s.get("failed") == 0 and s.get("passed", 0) > 0 else 1)
PY
