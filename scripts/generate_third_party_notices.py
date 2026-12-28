#!/usr/bin/env python3
"""Generate THIRD_PARTY_LICENSES.txt for ReadBook Ultra runtime dependencies.

Usage:
    python3 scripts/generate_third_party_notices.py

Traverses the Cargo resolve graph for normal runtime dependencies applicable to
Windows desktop (MSVC) or macOS, includes each package copyright/authors metadata
and license files verbatim, and deduplicates repeated long license boilerplate
while keeping a clear reference to the full text section.
"""

import hashlib
import json
import os
import re
import subprocess

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CARGO_TOML = os.path.join(REPO_ROOT, 'src-tauri', 'Cargo.toml')
OUT_PATH = os.path.join(REPO_ROOT, 'THIRD_PARTY_LICENSES.txt')

LEGAL_PREFIXES = ('license', 'licence', 'copying', 'notice', 'copyright')
LEGAL_EXTS = ('', '.txt', '.md', '.rst', '.text')
LONG_TEXT_THRESHOLD = 3000


def read_text(path):
    with open(path, 'rb') as f:
        data = f.read()
    if data[:3] == b'\xef\xbb\xbf':
        data = data[3:]
    return data.decode('utf-8', errors='replace').replace('\r\n', '\n')


def find_license_files(src_dir):
    if not os.path.isdir(src_dir):
        return []
    found = []
    for name in sorted(os.listdir(src_dir)):
        full = os.path.join(src_dir, name)
        if not os.path.isfile(full):
            continue
        low = name.lower()
        stem, ext = os.path.splitext(low)
        if not low.startswith(LEGAL_PREFIXES) and not stem.startswith(LEGAL_PREFIXES):
            continue
        if ext not in LEGAL_EXTS or os.path.getsize(full) > 200 * 1024:
            continue
        found.append(full)
    return found


def cfg_matches_platform(expr):
    # Conservative evaluation of Cargo target cfg expressions for Windows MSVC desktop
    # OR macOS (the two platforms shipped by ReadBook Ultra).
    s = expr.strip()
    if s.startswith('cfg(') and s.endswith(')'):
        s = s[4:-1].strip()

    def split_top(inner):
        parts, depth, cur = [], 0, []
        for ch in inner:
            if ch == '(':
                depth += 1
            elif ch == ')':
                depth -= 1
            if ch == ',' and depth == 0:
                parts.append(''.join(cur).strip())
                cur = []
            else:
                cur.append(ch)
        if cur:
            parts.append(''.join(cur).strip())
        return parts

    def ev(e):
        e = e.strip()
        if e.startswith('not(') and e[-1] == ')':
            return not ev(e[4:-1])
        if e.startswith('all(') and e[-1] == ')':
            return all(ev(p) for p in split_top(e[4:-1])) if e[4:-1].strip() else True
        if e.startswith('any(') and e[-1] == ')':
            return any(ev(p) for p in split_top(e[4:-1])) if e[4:-1].strip() else False
        m = re.match(r'^([a-z_]+)\s*=\s*"([^"]+)"$', e)
        if m:
            key, val = m.group(1), m.group(2)
            if key == 'target_os':
                return val in ('windows', 'macos')
            if key == 'target_family':
                return val in ('windows', 'unix')
            if key == 'target_vendor':
                return val == 'apple'
            if key == 'target_arch':
                return val in ('x86_64', 'aarch64', 'x86')
            if key == 'target_env':
                return val in ('msvc', '')
            return True
        # Bare flags such as windows, unix, target_os_test, etc.
        return e in ('windows', 'unix')

    try:
        return bool(ev(s))
    except Exception:
        return True


def collect_runtime_package_ids(meta):
    pkgs_by_id = {p['id']: p for p in meta['packages']}
    resolve = meta.get('resolve') or {}
    root = resolve.get('root')
    nodes = {n['id']: n for n in resolve.get('nodes', [])}
    seen = set()
    stack = [root] if root else []
    while stack:
        nid = stack.pop()
        if not nid or nid in seen or nid not in nodes:
            continue
        seen.add(nid)
        node = nodes[nid]
        deps = node.get('deps')
        if deps is not None:
            for d in deps:
                kinds = d.get('dep_kinds') or []
                include = False
                for dk in kinds:
                    kind = dk.get('kind')
                    target = dk.get('target')
                    if kind in (None, 'normal') and (target is None or cfg_matches_platform(target)):
                        include = True
                        break
                if include:
                    stack.append(d['pkg'])
        else:
            for dep_id in node.get('dependencies', []):
                stack.append(dep_id)
    out = [pkgs_by_id[i] for i in seen if i in pkgs_by_id]
    norm_root = os.path.normcase(os.path.normpath(CARGO_TOML))
    out = [p for p in out if os.path.normcase(os.path.normpath(p['manifest_path'])) != norm_root]
    out.sort(key=lambda p: (p['name'].lower(), p['version']))
    return out


def main():
    cargo_bin = os.environ.get('CARGO', 'cargo')
    extra = os.environ.get('CARGO_METADATA_EXTRA_ARGS', '').split()
    cmd = [cargo_bin, 'metadata', '--format-version', '1', '--manifest-path', CARGO_TOML] + extra
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    meta = json.loads(proc.stdout.decode('utf-8'))
    packages = collect_runtime_package_ids(meta)

    lines = []
    lines.append('THIRD-PARTY SOFTWARE LICENSE NOTICES — ReadBook Ultra')
    lines.append('=' * 72)
    lines.append('')
    lines.append('ReadBook Ultra itself is dual-licensed under MIT OR Apache-2.0 (see LICENSE-MIT')
    lines.append('and LICENSE-APACHE). This file lists third-party Rust crates in the runtime')
    lines.append('dependency graph for Windows and macOS, plus vendored fumi and PDFium notices,')
    lines.append('with their copyright/authors information and license terms.')
    lines.append('')
    lines.append('Repeated long license texts (e.g. Apache-2.0) are printed in full once and')
    lines.append('cross-referenced by exact content below to avoid redundant duplication.')
    lines.append('')
    lines.append('NOTE ON EXTERNAL TOOLS: Calibre (ebook-convert) and LibreOffice are NEVER bundled')
    lines.append('or statically linked. When installed by the user, they are invoked only as')
    lines.append('separate external programs via their public command-line interfaces.')
    lines.append('')
    lines.append('SUMMARY OF RUNTIME COMPONENTS (' + str(len(packages)) + ' crates)')
    lines.append('-' * 72)
    for p in packages:
        nm, ver = p['name'], p['version']
        lic = p.get('license') or 'see bundled license files'
        lines.append(f'  {nm} {ver} — {lic}')
    lines.append('  fumi (vendored: fumi-core, fumi-epub, fumi-mobi, fumi-office, fumi-text) — MIT OR Apache-2.0')
    lines.append('  PDFium (Windows PDF runtime, pdfium-binaries build) — BSD-3-Clause and bundled licenses')

    lines.append('')
    lines.append('=' * 72)
    lines.append('VENDORED FUMI CRATES (MIT OR Apache-2.0, copyright kent-tokyo)')
    lines.append('=' * 72)
    prov = os.path.join(REPO_ROOT, 'vendor', 'fumi', 'PROVENANCE.md')
    if os.path.exists(prov):
        lines.append('')
        lines.append('--- Source and local modifications (vendor/fumi/PROVENANCE.md) ---')
        lines.append(read_text(prov).strip())
    for fn in ('LICENSE-MIT', 'LICENSE-APACHE'):
        fp = os.path.join(REPO_ROOT, 'vendor', 'fumi', fn)
        if os.path.exists(fp):
            lines.append('')
            lines.append(f'--- vendor/fumi/{fn} ---')
            lines.append(read_text(fp).strip())

    seen_long_hashes = {}
    lines.append('')
    lines.append('=' * 72)
    lines.append('RUST RUNTIME DEPENDENCIES')
    lines.append('=' * 72)
    for p in packages:
        src_dir = os.path.dirname(os.path.abspath(p['manifest_path']))
        nm, ver = p['name'], p['version']
        lic = p.get('license') or ('file: ' + str(p.get('license_file')))
        lines.append('')
        lines.append('=' * 72)
        lines.append(f'Package: {nm} {ver}')
        lines.append(f'License: {lic}')
        repo = p.get('repository')
        if repo:
            lines.append(f'Repository: {repo}')
        authors = p.get('authors') or []
        if authors:
            lines.append('Authors / copyright holders: ' + ', '.join(authors))
        lines.append('-' * 72)
        files = find_license_files(src_dir)
        if not files and nm.startswith('fumi-'):
            files = [os.path.join(REPO_ROOT, 'vendor', 'fumi', 'LICENSE-MIT')]
        if files:
            for fp in files:
                txt = read_text(fp).strip()
                base = os.path.basename(fp)
                h = hashlib.sha256(txt.encode('utf-8')).hexdigest()
                if len(txt) >= LONG_TEXT_THRESHOLD and h in seen_long_hashes:
                    lines.append(f'[{base}] (identical full license text already printed in full above under: {seen_long_hashes[h]})  License SPDX: {lic}')
                    continue
                lines.append(f'[{base}]')
                lines.append(txt)
                if len(txt) >= LONG_TEXT_THRESHOLD:
                    seen_long_hashes[h] = f'Package: {nm} {ver} ({base})'
        else:
            lines.append('No separate license file shipped in package; see license SPDX identifier above.')

    res_dir = os.path.join(REPO_ROOT, 'src-tauri', 'resources')
    pdf_lic = os.path.join(res_dir, 'pdfium-LICENSE.txt')
    pdf_lic_dir = os.path.join(res_dir, 'pdfium-licenses')
    if os.path.exists(pdf_lic) or os.path.isdir(pdf_lic_dir):
        lines.append('')
        lines.append('=' * 72)
        lines.append('PDFIUM RUNTIME (Windows PDF rendering, bundled pdfium.dll)')
        lines.append('=' * 72)
        lines.append('Source: https://github.com/bblanchon/pdfium-binaries (pinned chromium/8179)')
        lines.append('PDFium engine is under BSD-3-Clause; pdfium-binaries packaging is MIT.')
        lines.append('Individual third-party libraries inside pdfium.dll are licensed as follows:')
        lines.append('')
        if os.path.exists(pdf_lic):
            lines.append('--- pdfium-LICENSE.txt (pdfium-binaries wrapper) ---')
            lines.append(read_text(pdf_lic).strip())
        if os.path.isdir(pdf_lic_dir):
            for name in sorted(os.listdir(pdf_lic_dir)):
                fp = os.path.join(pdf_lic_dir, name)
                if os.path.isfile(fp):
                    lines.append('')
                    lines.append(f'--- pdfium-licenses/{name} ---')
                    lines.append(read_text(fp).strip())

    text = '\n'.join(lines).rstrip() + '\n'
    with open(OUT_PATH, 'wb') as f:
        f.write(text.encode('utf-8'))
    nbytes = len(text.encode('utf-8'))
    print(f'Wrote {OUT_PATH} ({nbytes} bytes, {len(packages)} runtime packages)')


if __name__ == '__main__':
    main()
