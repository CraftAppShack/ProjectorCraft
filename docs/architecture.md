# ProjectorCraft – Software Architecture Document (SAD)

## 1. Goals & Core Principles
- **Offline-First & No Subscriptions:** All core functionality works completely locally without cloud or account requirements. Optional network features (WebDAV sync, local live web server) are strictly opt-in.
- **Native & Lightweight:** Pure Rust, no Electron. Fast startup times even on older event or venue hardware.
- **Modular Extensibility:** Avoid feature creep in the core application. Specialized features (Bible module, CCLI reporting, third-party importers) are integrated via clean traits and optional modules/plugins.
- **Familiar UX:** MS Office-style ribbon UI with three primary modes (`Song Management`, `Session / Set Management`, `Live / Stage Mode`), a searchable tree sidebar on the left, and a status bar at the bottom.

## 2. Workspace Structure (Rust Cargo Workspace)
The project is strictly divided into three main crates:

projectorcraft/
├── Cargo.toml                 # Workspace definition
├── .github/
│   └── copilot-instructions.md
├── docs/
│   └── architecture.md        # this architecture description
└── crates/
    ├── lyrics-core/           # Pure business logic, NO UI dependencies
    │   ├── model/             # Song, Section, Arrangement, Setlist, ThemeConfig
    │   ├── parser/            # ChordPro, OpenLyrics, SongBeamer (.sng), UltraStar, Clipboard
    │   ├── transpose/         # Chord transposition, Capo, Nashville Number System
    │   ├── traits/            # SongImporter, SongExporter, ContentProvider
    │   ├── storage/           # File-based store + local SQLite full-text search index
    │   └── sync/              # Optional WebDAV client (ETag-based, conflict-safe)
    ├── lyrics-render/         # Output engine for projector, stage & OBS overlays
    │   ├── slides/            # Automatic 2–4 line pagination, bilingual lines
    │   ├── display/           # Borderless fullscreen output on target monitor
    │   └── web_server/        # Local HTTP/WebSocket server (Stage, OBS Lower Third, opt-in Audience view)
    └── lyrics-app/            # Desktop GUI (egui/eframe)
        ├── ribbon/            # Tab bar (Song / Session / Live) + theme switcher
        ├── sidebar/           # Searchable song tree (All / Folders / Tags)
        ├── editor/            # Raw/ChordPro editor + drag-and-drop arrangement
        └── live_view/         # 3-column cockpit (Setlist, slide tiles, live preview)

## 3. Core Data Model (`schema_version: 1`)
- **File-Based Source of Truth:** Each song is stored as an individual file (`.cho` or `.json`), and each setlist as its own file. The local SQLite database is used solely as a fast full-text search index and can be rebuilt from the folder at any time.
- **Song Structure:** Metadata (title, artist, key, BPM, capo, copyright, CCLI number, tags, audio file link), a list of sections (`id`, `label`, `type`, `lines` including optional translation lines), and a separate `arrangement: Vec<String>` defining playback order.
- **Portable Session Packages (`.beamset`):** A standard ZIP archive bundling the setlist, referenced songs, and required media assets (images/videos).

## 4. Plugin & API Strategy
1. **Built-in Modules:** Rust traits (`SongImporter`, `SongExporter`, `ContentProvider`) combined with Cargo feature flags for optional built-in modules (e.g., `bible-zefania`).
2. **Community Plugins (External):** JSON-over-stdio for lightweight CLI scripts/plugins written in any language (Python, Rust, Go, etc.). Sandboxed WASM plugins may be added later.
3. **Local Live API:**
   - `GET /api/v1/live/current` (returns the active slide as JSON)
   - `POST /api/v1/live/next | prev | blackout`
   - `WS /api/v1/events` (real-time slide updates for Stage Display & OBS Browser Sources)

## 5. Security & Legal Considerations
- WebDAV credentials are stored exclusively via the OS keyring (`keyring` crate), never in plain-text configuration files.
- The local Wi-Fi audience follow-along view is disabled by default (`Cache-Control: no-store`, active slide only, always displaying the copyright line).
- No telemetry and no hidden network requests.