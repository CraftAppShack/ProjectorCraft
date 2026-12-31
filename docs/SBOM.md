# SBOM — Software Bill of Materials

ProjectorCraft (PerformCraft) is licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**.

This document is the **single source of truth** for all external components (Rust crates, icons, fonts, and notable third-party assets) used directly by the application. It is embedded directly into the application binary and displayed under **File → Info → External Components** so there is no manual duplication.

## External Components

| Name | Version | Category | License | Link | Purpose |
| --- | --- | --- | --- | --- | --- |
| Lucide Icons | 0.x | Assets / Icons | ISC (Lucide License) | [lucide.dev](https://lucide.dev/icons) | UI and ribbon SVG icon set |
| Hack & Ubuntu Fonts (`epaint_default_fonts`) | 0.38.1 | Assets / Fonts | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-Font-License-1.0 | [github.com/emilk/egui](https://github.com/emilk/egui) | Bundled fallback fonts provided by `egui` / `eframe` |
| argon2 | 0.5.3 | Rust Crate | MIT OR Apache-2.0 | [github.com/RustCrypto/password-hashes](https://github.com/RustCrypto/password-hashes) | Argon2id PIN hashing (zero plaintext credential storage) |
| axum | 0.8.9 | Rust Crate | MIT | [github.com/tokio-rs/axum](https://github.com/tokio-rs/axum) | Embedded HTTP and WebSocket live display server |
| chrono | 0.4.46 | Rust Crate | MIT OR Apache-2.0 | [github.com/chronotope/chrono](https://github.com/chronotope/chrono) | Timestamps, RFC 3339 formatting, and stage clocks |
| directories | 6.0.0 | Rust Crate | MIT OR Apache-2.0 | [github.com/soc/directories-rs](https://github.com/soc/directories-rs) | Cross-platform standard configuration directories |
| eframe | 0.38.1 | Rust Crate | MIT OR Apache-2.0 | [github.com/emilk/egui](https://github.com/emilk/egui) | Native cross-platform desktop UI framework (`egui`) |
| egui_extras | 0.38.1 | Rust Crate | MIT OR Apache-2.0 | [github.com/emilk/egui](https://github.com/emilk/egui) | SVG and raster image loaders and extra UI helpers for `egui` |
| fluent-templates | 0.13.3 | Rust Crate | MIT OR Apache-2.0 | [github.com/XAMPPRocky/fluent-templates](https://github.com/XAMPPRocky/fluent-templates) | Project Fluent internationalization (i18n) |
| fontdb | 0.23.0 | Rust Crate | MIT | [github.com/RazrFalcon/fontdb](https://github.com/RazrFalcon/fontdb) | Local system font discovery and fallback resolution |
| hmac | 0.12.1 | Rust Crate | MIT OR Apache-2.0 | [github.com/RustCrypto/MACs](https://github.com/RustCrypto/MACs) | HMAC-SHA256 signing for technical session cookies |
| hostname | 0.4.2 | Rust Crate | MIT | [github.com/djc/hostname](https://github.com/djc/hostname) | Offline OS hostname detection for LAN client URLs and QR codes |
| image | 0.25.10 | Rust Crate | MIT OR Apache-2.0 | [github.com/image-rs/image](https://github.com/image-rs/image) | PNG, JPEG, and WebP decoding for group template backgrounds on native Beamer and previews |
| keyring | 3.6.3 | Rust Crate | MIT OR Apache-2.0 | [github.com/hwchen/keyring-rs](https://github.com/hwchen/keyring-rs) | OS keyring integration (Windows Credential Manager, macOS Keychain, Linux Secret Service) |
| local-ip-address | 0.6.15 | Rust Crate | MIT | [github.com/LeoBorai/local-ip-address](https://github.com/LeoBorai/local-ip-address) | Offline enumeration of local LAN IPv4/IPv6 network interfaces |
| lofty | 0.26.0 | Rust Crate | MIT OR Apache-2.0 | [github.com/Serial-ATA/lofty-rs](https://github.com/Serial-ATA/lofty-rs) | Audio/media tag reading (ID3v2, Vorbis, Opus, MP4/M4A, WAV, FLAC, AAC, AIFF, APE, WavPack) for metadata import |
| option-ext | 0.2.0 | Transitive Crate | MPL-2.0 | [github.com/soc/option-ext](https://github.com/soc/option-ext) | Transitive dependency of `directories` (weak file-level copyleft, GPL-3.0-compatible) |
| qrcode | 0.14.1 | Rust Crate | MIT OR Apache-2.0 | [github.com/kennytm/qrcode-rust](https://github.com/kennytm/qrcode-rust) | Offline QR code generation for live client URLs |
| rand | 0.8.8 | Rust Crate | MIT OR Apache-2.0 | [github.com/rust-random/rand](https://github.com/rust-random/rand) | Cryptographic random salt and session signing key generation |
| resvg | 0.45.1 | Rust Crate | Apache-2.0 OR MIT | [github.com/linebender/resvg](https://github.com/linebender/resvg) | SVG rendering for application logo and vector icons |
| rfd | 0.15.4 | Rust Crate | MIT | [github.com/PolyMeilex/rfd](https://github.com/PolyMeilex/rfd) | Native operating system file and folder dialogs |
| roxmltree | 0.21.3 | Rust Crate | MIT OR Apache-2.0 | [github.com/RazrFalcon/roxmltree](https://github.com/RazrFalcon/roxmltree) | Safe XML DOM parser for OpenLyrics, OpenSong, OpenLP, Quelea, ProPresenter 5/6, PowerPraise (.ppl), PowerPoint (.pptx), MusicXML, and Guitar Pro (.gp/.gpx) imports |
| rusqlite | 0.32.1 | Rust Crate | MIT (bundles SQLite: Public Domain) | [github.com/rusqlite/rusqlite](https://github.com/rusqlite/rusqlite) | Embedded read-only SQLite driver for OpenLP v2/v3 song database imports |
| serde | 1.0.230 | Rust Crate | MIT OR Apache-2.0 | [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Serialization and deserialization framework |
| serde_json | 1.0.157 | Rust Crate | MIT OR Apache-2.0 | [github.com/serde-rs/json](https://github.com/serde-rs/json) | JSON parsing and serialization for songs, modules, settings, and live protocol |
| sha2 | 0.10.9 | Rust Crate | MIT OR Apache-2.0 | [github.com/RustCrypto/hashes](https://github.com/RustCrypto/hashes) | SHA-256 cryptographic hash primitive for HMAC |
| sys-locale | 0.3.2 | Rust Crate | MIT OR Apache-2.0 | [github.com/1Password/sys-locale](https://github.com/1Password/sys-locale) | Operating system UI locale detection |
| thiserror | 2.0.21 | Rust Crate | MIT OR Apache-2.0 | [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | Structured Rust error definitions |
| tiny-skia | 0.11.4 | Rust Crate | BSD-3-Clause | [github.com/RazrFalcon/tiny-skia](https://github.com/RazrFalcon/tiny-skia) | 2D software rasterizer for SVG icons |
| tokio | 1.54.2 | Rust Crate | MIT | [github.com/tokio-rs/tokio](https://github.com/tokio-rs/tokio) | Async runtime powering the embedded HTTP/WebSocket live server |
| uuid | 1.29.3 | Rust Crate | Apache-2.0 OR MIT | [github.com/uuid-rs/uuid](https://github.com/uuid-rs/uuid) | UUID v4 generation for songs, modules, users, and sessions |
| zip | 2.6.1 | Rust Crate | MIT | [github.com/zip-rs/zip2](https://github.com/zip-rs/zip2) | ZIP archive extraction for SongbookPro, OpenSong (.osb), Quelea (.qsp), ProPresenter (.pro5x/.pro6x), PowerPoint (.pptx), and Guitar Pro (.gp) imports |

## License Compliance Notes

- **Transitive Dependency Audit:** All resolved transitive Rust dependencies in `Cargo.lock` use permissive or GPL-3.0-compatible licenses (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `BSL-1.0`, `CC0-1.0`, `OFL-1.1`, `MPL-2.0`). Zero proprietary, unknown, or GPL-3.0-incompatible components are linked.
- **Automated Verification:** Unit tests in `lyrics-core::sbom` automatically verify that every external crate listed in any workspace `Cargo.toml` is documented in the table above.
- **Third-Party Plugins:** External plugins (CLI / WASM) must declare their own third-party libraries and assets via the `sbom` field in `PluginManifest`. ProjectorCraft automatically aggregates plugin SBOM entries into **File → Info → External Components**.
