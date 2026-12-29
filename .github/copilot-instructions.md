# GitHub Copilot Instructions – BeamCraft / LyricsCraft

## Project Context
We are building **BeamCraft / LyricsCraft**, a native, offline-first Rust desktop application for songbook management, drag-and-drop song arrangement, and live projection (inspired by the architectural principles of the ArtCraft suite).

## Architecture Rules (Strictly Follow)
- **Language:** Pure Rust (stable). No Electron, Tauri, or webview-based desktop UI.
- **Workspace Separation:**
  - `lyrics-core` must **never** depend on UI or graphics crates (`egui`, `eframe`, `wgpu`, etc.).
  - Any new importer, exporter, or content module must implement the traits defined in `lyrics-core::traits` (`SongImporter`, `SongExporter`, `ContentProvider`).
  - All serialized JSON data models must derive `serde` (`Serialize` / `Deserialize`) and include a `schema_version` field.
  - Do not create a monolithic `lyrics-core` crate; instead, split features into separate crates (e.g., `lyrics-core`, `lyrics-importers`, `lyrics-exporters`, `lyrics-ui`, etc.) to maintain modularity and testability.
  - Put all data models into a data class in /src/data/..., avoid putting data lists in the main logic files.
- **Offline-First:** Never add unsolicited network calls to the core logic. WebDAV sync and the local HTTP/WebSocket server are strictly opt-in and must never block the UI thread.
- **Security:** Never store passwords or tokens in JSON config files; always use the `keyring` crate for credentials.
- **UI & UX:**
  - MS Office-style ribbon layout with three main modes (`Song Management`, `Session / Set Management`, `Live / Stage Mode`).
  - Searchable song tree on the left, status bar at the bottom.
  - All colors (light/dark mode, lyrics text, chord color) must be driven by the centralized `ThemeConfig` struct—no hardcoded hex colors inside widgets.
  - Design UI strings with localization (i18n) in mind, using clear English keys/defaults.
  - **SBOM & License Compliance:** Whenever any external component (Rust crate, icon set, font, media asset, etc.) is added or updated, immediately record it in `docs/SBOM.md` (`Name`, `Version`, `Category`, `License`, `Link`, `Purpose`). `docs/SBOM.md` is the single source of truth embedded into the app's Info screen and automatically checked by `lyrics-core::sbom` unit tests. Third-party plugins must declare their own external dependencies via `PluginManifest.sbom`.

## Code & Testing Conventions
- All code identifiers, structs, traits, comments, and documentation must be written in **English**.
- Every new parser or transposition feature in `lyrics-core` must include corresponding unit tests (`#[cfg(test)]`).
- Handle errors cleanly using `thiserror` / `anyhow`. Avoid `unwrap()` and `expect()` in production code outside of tests.