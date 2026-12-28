# Vendored fumi crates provenance

- Source: https://github.com/kent-tokyo/fumi
- Pinned commit: `ef85c2bcc8ba948d181196542c12e808f18a0b20`
- Tarball SHA-256: `fbcae44fa1fff09ecc00f44deea682b9f3b8a5cefa1dae09a86b2099a75e149a`
- License: MIT OR Apache-2.0 (see LICENSE-MIT and LICENSE-APACHE; copyright kent-tokyo <kent-tokyo@users.noreply.github.com>)
- Crates vendored: fumi-core, fumi-epub, fumi-mobi, fumi-office, fumi-text.
- Local changes: standalone Cargo manifests (path deps), removed upstream bench/external test targets, patched fumi-core EPUB writer for valid CRC-32 and EPUB3 dcterms:modified metadata; EPUB writer stores `mimetype` uncompressed and deflates compressible non-`mimetype` entries (v1.0.4 cache-size optimization).
