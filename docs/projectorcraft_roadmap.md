# ProjectorCraft – Project Roadmap

This roadmap outlines the phased development of **ProjectorCraft**, a native, offline-first Rust desktop application for songbook management, drag-and-drop song arrangement, and live projection.

Features are intentionally ordered so that each phase produces a usable milestone while keeping the core lean and modular to avoid feature creep.

---

## Phase 1: Core Engine & Data Foundation (`lyrics-core`)
*Goal: Complete, thoroughly unit-tested domain logic with zero UI dependencies.*

- [ ] **Core Data Model (`schema_version: 1`)**
  - File-based source of truth (one file per song and setlist).
  - `Song` struct supporting metadata (title, artist, key, BPM, capo, copyright, CCLI number, tags, linked local audio file).
  - `Section` struct supporting bilingual/translation lines (`primary` + optional `secondary` line).
  - Separate `arrangement: Vec<String>` for non-destructive drag-and-drop ordering.
  - `Setlist` and `ThemeConfig` structs (light/dark mode, text color, chord color, font sizes).
- [ ] **Trait-Based Module Architecture**
  - Define clean traits in `lyrics-core::traits`: `SongImporter`, `SongExporter`, and `ContentProvider`.
- [ ] **Parsers & Importers**
  - ChordPro (`.cho` / `.chopro`) reader and writer.
  - Offline **Clipboard Importer** (detects chords-above-lyrics plain text and converts it to ChordPro).
- [ ] **Transposition & Chord Utilities**
  - Transposition engine (handling `#`/`b` enharmonics and slash chords like `C/G`).
  - Capo offset calculation and **Nashville Number System (NNS)** conversion.
- [ ] **AI & Quick Export**
  - One-click **Suno / AI Music Prompt Export** using `[Verse 1]`, `[Chorus]`, `[Bridge]` tags from the active arrangement.
- [ ] **Unit Tests**
  - Comprehensive `#[cfg(test)]` coverage for parsers, transposition, and serialization.

---

## Phase 2: Desktop Shell, Ribbon UI & Song Management (`lyrics-app`)
*Goal: A fully usable offline songbook and editor in a familiar MS Office-style interface.*

- [ ] **Main Application Layout (`egui` / `eframe`)**
  - Top **Ribbon bar** with three primary tabs: `Song Management`, `Session / Set Management`, and `Live / Stage Mode`.
  - Collapsible **searchable song tree** on the left (views: *All Songs*, *Folders/Categories*, *Tags/Key*).
  - Bottom **status bar** (active key, BPM, file format, connected display status, zoom).
- [ ] **Centralized Theming System**
  - Instant Light / Dark mode toggle in the ribbon.
  - Configurable colors for lyrics text, chords, section headers, and background stored in `ThemeConfig`.
- [ ] **Song Editor & Drag-and-Drop Arrangement**
  - ChordPro / raw text editor with syntax highlighting.
  - Visual drag-and-drop arrangement panel to reorder sections (`Verse 1`, `Chorus`, `Verse 2`, etc.).
  - Live formatted sheet preview (with chord toggle and instant transposition).
- [ ] **Local Storage & Fast Search Index**
  - File-based library directory + local SQLite full-text search index (rebuilt automatically when needed).
- [ ] **Print & PDF Export**
  - Clean chord/lyric sheet PDF export for rehearsals and paper binders (configurable chords on/off and transposition).

---

## Phase 3: Library Migration, Setlists & Reporting
*Goal: Smooth migration from existing tools and complete event/service preparation.*

- [ ] **Additional Format Importers & Batch Import**
  - **Songbook Pro** (`.sbp` / `.sbpbackup`) archive importer.
  - **OpenLyrics** (XML) and **SongBeamer** (`.sng`) importers/exporters.
  - **MusicXML** (`.musicxml` / `.mxl`) extractor (lyrics syllables, chord symbols, key, tempo).
  - **Batch Folder Importer** with duplicate detection for migrating hundreds of songs at once.
- [ ] **Session / Set Management**
  - Drag songs from the tree into a setlist with per-entry **key overrides** and **rehearsal notes**.
  - Support for **image/PDF announcement slides** directly inside a setlist.
  - Optional linked local **audio trigger** (`.mp3` / `.wav` backing track or rehearsal clip).
- [ ] **Portable Session Packages (`.beamset`)**
  - One-click ZIP export/import bundling a setlist, all referenced songs, and media assets for USB-stick transfer.
- [ ] **Licensing & Usage Reporting**
  - One-click CSV / Excel / PDF export of played songs per session or date range (**CCLI / GEMA** reporting).
- [ ] **Optional Built-in Module: Bible Verses (`bible-zefania` feature flag)**
  - Offline **Zefania XML** importer backed by a local SQLite database for instant verse lookup and slide generation.

---

## Phase 4: Multi-Monitor, Live Projection & Local API (`lyrics-render`)
*Goal: Stage-ready live operation with panic-safe controls.*

- [ ] **Multi-Monitor Projector Output**
  - Borderless fullscreen window on a selectable target monitor.
  - Automatic 2–4 line pagination with dynamic font scaling and bilingual line rendering.
  - Smooth cross-fade transitions and hotkeys (`B` = Blackout, `C` = Clear Text, `L` = Logo/Background).
- [ ] **Live / Stage Cockpit (3-Column View)**
  - Left: active setlist | Center: clickable slide tiles (Next / Live) | Right: projector & musician preview.
- [ ] **Live Panic-Safety Features**
  - **Quick Edit** directly inside the live view (fix typos or skip verses on the fly).
  - **Countdown Timer** and **Spontaneous Alerts / Lower-Third Props** overlaid without interrupting slides.
  - Configurable keyboard shortcuts supporting **USB presenters and Bluetooth foot pedals**.
- [ ] **Local HTTP / WebSocket Server (Strictly Opt-in)**
  - Local API (`GET /api/v1/live/current`, `POST /api/v1/live/next|prev|blackout`, `WS /api/v1/events`).
  - **Stage Display** (musician tablet view showing current & next slide with chords, PIN/QR protected).
  - **OBS / Livestream Overlay** (`/lowerthird` transparent browser source, configurable max line count).
  - **Audience Follow-Along Mode** (disabled by default; `Cache-Control: no-store`, active slide only, always displays copyright & license number).

---

## Phase 5: Multimedia, Sync, Plugins & Packaging
*Goal: Cross-platform polish, community extensibility, and optional sync.*

- [ ] **Background Media & Video Clips**
  - Static images, looped video backgrounds, and standalone video clips via `mpv` / `gstreamer`.
- [ ] **UltraStar & MIDI Support**
  - **UltraStar** (`.txt`) importer.
  - Basic **MIDI-In triggers** (slide control from DAWs or pedalboards).
- [ ] **Optional WebDAV Sync (`Nextcloud` / `ownCloud` / NAS)**
  - ETag-based, file-level conflict-safe sync (creating conflict copies rather than overwriting databases).
  - Separate toggle for heavy media sync (SHA-256 deduplicated).
  - Credentials stored exclusively via the OS keyring (`keyring` crate).
  - Never auto-syncs during active Live / Stage Mode.
- [ ] **External Community Plugin Interface**
  - JSON-over-stdio plugin runner for community-maintained importers/exporters in any language.
  - (Future option) Sandboxed WASM plugins.
- [ ] **Linux Packaging & Releases**
  - `.deb` package (`cargo-deb`) for Ubuntu / Zorin OS / Debian.
  - Portable `.AppImage` for universal Linux distribution.
  - Optional Flatpak manifest for Flathub later on.