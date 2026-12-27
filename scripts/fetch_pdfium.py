#!/usr/bin/env python3
"""Download pinned PDFium (bblanchon/pdfium-binaries) prebuilt Windows x64 binary into src-tauri/resources.

Standard library only. Verifies SHA-256 of pdfium.dll so builds are reproducible.
"""
import hashlib
import io
import os
import sys
import tarfile
import urllib.request

TAG = "chromium/8179"
URL = f"https://github.com/bblanchon/pdfium-binaries/releases/download/{TAG}/pdfium-win-x64.tgz"
EXPECTED_DLL_SHA256 = "b9324fe77556753e24443b8ff1d03b39a3aa01ccd6e56e7debb82922438e8965"

def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    dest_dir = os.path.join(root, "src-tauri", "resources")
    os.makedirs(dest_dir, exist_ok=True)
    dest_dll = os.path.join(dest_dir, "pdfium.dll")
    if os.path.isfile(dest_dll) and not ("--force" in sys.argv):
        with open(dest_dll, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()
        if digest == EXPECTED_DLL_SHA256:
            print("pdfium.dll already present and verified:", dest_dll)
            return 0
    print("Downloading", URL)
    req = urllib.request.Request(URL, headers={"User-Agent": "readbook-ultra-build-script"})
    with urllib.request.urlopen(req, timeout=600) as resp:
        blob = resp.read()
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tf:
        dll_bytes = tf.extractfile("bin/pdfium.dll").read()
        lic_bytes = tf.extractfile("LICENSE").read()
        lic_members = [(m.name, tf.extractfile(m).read()) for m in tf.getmembers() if m.isfile() and m.name.startswith("licenses/")]
    digest = hashlib.sha256(dll_bytes).hexdigest()
    if digest != EXPECTED_DLL_SHA256:
        raise SystemExit(f"SHA-256 mismatch: got {digest}, expected {EXPECTED_DLL_SHA256}")
    with open(dest_dll, "wb") as f:
        f.write(dll_bytes)
    with open(os.path.join(dest_dir, "pdfium-LICENSE.txt"), "wb") as f:
        f.write(lic_bytes)
    lic_dir = os.path.join(dest_dir, "pdfium-licenses")
    os.makedirs(lic_dir, exist_ok=True)
    for name, data in lic_members:
        out = os.path.join(lic_dir, os.path.basename(name))
        with open(out, "wb") as f:
            f.write(data)
    print("Verified pdfium.dll written to", dest_dll, "size=", len(dll_bytes))
    return 0

if __name__ == "__main__":
    sys.exit(main())
