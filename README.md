# ProjectorCraft

**A native, offline-first Rust application for songbook management, drag-and-drop song arrangement, and live stage projection.**

Built with pure Rust, zero Electron/webview bloat, no subscriptions, and modular extensibility. ProjectorCraft bridges songwriting, rehearsal preparation, and live projection inside a familiar MS Office-style Ribbon and Backstage interface.

---

## Features

* **Ribbon & Backstage UI + Theming**
  * Dedicated workspace modes: `Song Management`, `Modules`, `Playlist`, and `Live / Stage Mode`
  * Office-style `File` Backstage (Start screen with recent libraries, Create/Open library, Import, Options, Info & SBOM)
  * Searchable sidebar with alphabetical index, category manager, and multilingual language filters
  * Light/dark mode, customizable display colors, configurable UI font family & size, and 5 UI languages (`en`, `de`, `fr`, `it`, `es`)
* **Editor & Songbook**
  * Three song views: `Song View` (chords-over-lyrics), `ChordPro Editor`, and drag-and-drop `Arrangement Editor`
  * Multi-language song layers (one song file per song, multiple languages with synchronized section IDs)
  * File-based JSON storage (`schema_version: 1`) with clean slug generation and conflict-aware import reconciliation
* **Live Projection, Multi-Display Server & Stage Tools**
  * Non-blocking native Beamer viewport window (drag to projector, double-click/F11 fullscreen, Esc to close)
  * Embedded `axum` HTTP/WebSocket live server (IPv4, IPv6, LAN auto-detection, QR codes) serving self-contained browser views:
    * `/audience` — lightweight lyrics view for smartphones/tablets
    * `/musician` — full ChordPro view with local transposition/capo, follow mode, library access & queue proposals
    * `/prompter` — current slide + exclusive Regie teleprompter channel & hardware Mirror Mode
    * `/stream` — compact OBS browser source overlay with `?transparent=1`
  * Reusable **Module Presets** (Alerts/Marquee, Stage Clock, Countdowns) dragged directly into the Live Overlay Channel
  * Optional moderatable **Team Chat** plugin between Control (Regie), Musicians, and read-only Teleprompter
  * Role-based user accounts with Argon2id PIN hashing and OS keyring session signing (zero plaintext secrets)
* **Extensible Plugin Architecture & 23 Built-in Importers**
  * Trait- and manifest-based plugin registry with per-plugin enable/disable and display routing
  * 23 built-in song & metadata importers covering Worship software, ChordPro, Notation (MusicXML, LilyPond, Guitar Pro), Karaoke (LRC, MIDI/KAR, UltraStar, LRCLIB YAML), Subtitles (VTT/SRT), PowerPoint, RTF, AI Lyrics, and Audio/Media file tags (`lofty`). See [`docs/FAQ.md`](docs/FAQ.md) for the complete compatibility table.

---

## Target User Groups

* **Churches & Worship Teams:** Lyrics projection, bilingual slides, stage display, optional Bible lookup & CCLI metadata
* **Bands, Choirs & Solo Musicians:** Offline songbook, chords-over-lyrics, stage browser views & queue proposals
* **Theater, Cabaret & Improv Groups:** Supertitles/translations, blackout controls & hardware-ready teleprompter view
* **Schools, Clubs & Event Hosts:** Classroom lyrics, events & portable folder-based libraries
* **Songwriters & Producers:** Drag-and-drop arrangement, syllable count & AI-format lyric import
* **Conferences & Speakers:** Countdown timers, announcements & transparent OBS Lower Thirds

---

## Architecture & Documentation

To keep a single source of truth, all technical design decisions, workspace layout, data models, import formats, and license disclosures are maintained in the `docs/` folder:

* [`docs/architecture.md`](docs/architecture.md) — Software Architecture Document (SAD)
* [`docs/projectorcraft_roadmap.md`](docs/projectorcraft_roadmap.md) — Phased development roadmap
* [`docs/FAQ.md`](docs/FAQ.md) — Complete list of supported & unsupported import formats
* [`docs/song_schema_v1_description.md`](docs/song_schema_v1_description.md) — Song JSON schema v1 specification
* [`docs/SBOM.md`](docs/SBOM.md) — Software Bill of Materials (all external crates, icons, fonts & licenses)

---

## Building from Source

ProjectorCraft targets **Linux, Windows, and macOS**. Local development works on any platform with a recent Rust toolchain (`rustup`, Rust 1.85+ / edition 2024).

### Prerequisites (Ubuntu / Debian / Zorin OS)
```bash
sudo apt update
sudo apt install -y build-essential pkg-config libssl-dev \
  libxkbcommon-dev libwayland-dev libgtk-3-dev libasound2-dev \
  libdbus-1-dev libsecret-1-dev
```

### Build & Run
```bash
git clone https://github.com/CraftAppShack/projectorcraft.git
cd projectorcraft

cargo check --workspace
cargo test --workspace
cargo run -p lyrics-app
```

---

## Privacy & Security

* Zero telemetry, no cloud accounts, and no unsolicited network connections.
* User PINs are stored exclusively as Argon2id hashes (`users.json`); session signing keys use the OS keyring (`keyring` crate) with safe fallback.
* Live browser sessions use only a strictly necessary technical cookie (`HttpOnly`, `SameSite=Lax`) with an optional customizable privacy notice.

---

## Contributing & License

Contributions, importers, and bug reports are welcome. Please review [`docs/architecture.md`](docs/architecture.md) and [`CONTRIBUTING.md`](CONTRIBUTING.md) before opening a pull request.

Licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** — see [`LICENSE.txt`](LICENSE.txt).
