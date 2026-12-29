# ProjectorCraft Song Schema (`schema_version: 1`)

This document describes the canonical JSON data format for a single song in **ProjectorCraft**.
The reference payload lives in [`example_song_schema.json`](example_song_schema.json).

---

## Design Principles

1. **String-first for human-entered values:** Fields such as `bpm`, `year`, `duration`, `capo`, and `time_signature` are stored as strings so real-world input (e.g., `"68 (halftime)"`, `"ca. 3:15"`, `"1818/19"`) never causes parse errors.
2. **Unbounded collections:** All multi-value fields (`tags`, `credits`, `references`, `legal_refs`, `external_refs`, `links`, `alt_titles`, `sections`, `custom_fields`) are open-ended arrays or maps without artificial item limits.
3. **One song, multiple language layers:** Translations share the same song UUID, musical metadata, and `sections[].id` keys so arrangements and bilingual slide projection stay aligned.
4. **No runtime churn in song files:** Play counts, play history, and font/display themes are intentionally excluded from the song JSON to avoid unnecessary file writes and WebDAV sync conflicts.

---

## Top-Level Fields

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `schema_version` | integer | Yes | Format version number (currently `1`) for future migrations. |
| `id` | string (UUID v4) | Yes | Immutable internal ProjectorCraft identifier. Never reuse foreign IDs from imports here. |
| `slug` | string | No | Editable lowercase ASCII filename slug (`a-z`, `0-9`, `-`, `_`, max. 50 characters). Defaults to `song` when empty or sanitized. |
| `data_type` | string | No | Content type. Songs use `"song"`; other JSON files in the library are ignored. |
| `metadata` | object | Yes | Descriptive, legal, attribution, and external link information. |
| `musical` | object | Yes | Tempo, key, arrangement, and performance guidance. |
| `default_language` | string (ISO 639-1) | Yes | Key inside `languages` used as the primary/fallback language (e.g., `"de"`). |
| `languages` | map&lt;string, LanguageLayer&gt; | Yes | Language-specific titles, notes, and ChordPro sections keyed by language code. |
| `custom_fields` | map&lt;string, string&gt; | No | Open-ended key-value pairs for instrument, stage, or domain-specific metadata. |
| `technical` | object | Yes | File-level timestamps. |

---

## 1. `metadata`

| Field | Type | Description |
| :--- | :--- | :--- |
| `categories` | string[] | Multiple case-insensitive-deduplicated categories (e.g., `"Christmas"`, `"Lobpreis"`). Legacy `category` strings are migrated automatically. |
| `genres` | string[] | Multiple musical or textual genres (e.g., `"Ballad"`, `"Rock"`, `"Pop"`, `"Swing"`, `"Schlager"`). Legacy `genre` strings are migrated automatically. |
| `album` | string | Optional release or album title (e.g., `"Weihnachten in Oberndorf"`). |
| `track_number` | string | Optional track number on the album as free text (e.g., `"1"` or `"3/12"`). |
| `year` | string | Release or composition year as free text. |
| `copyright` | string | Human-readable copyright notice shown on slides/exports. |
| `tags` | string[] | Free-form search tags. Deduplication is handled in the UI/SQLite index (trimmed, case-insensitive matching). |
| `credits` | Credit[] | Unified list of people and legal entities (individuals, bands, publishers) involved in the song. |
| `references` | Reference[] | Non-legal catalog references such as hymnals or songbooks. |
| `legal_refs` | LegalRef[] | Rights-management and licensing identifiers. |
| `external_refs` | Reference[] | Original IDs from imported third-party formats (e.g., SongBeamer, OpenLyrics) to prevent UUID collisions. |
| `links` | Link[] | Unbounded list of local media paths, web URLs, or stage cues. |

### Nested Objects inside `metadata`

* **`Credit`**
  * `role` (string): e.g., `composer`, `lyricist`, `translator`, `arranger`, `publisher`, `copyright_owner`, `encoder`.
  * `name` (string): Person or organization name.
  * `language` (string, optional): ISO language code when a role applies to a specific language layer (e.g., `"en"` for a translator).
* **`Reference`** (`references` & `external_refs`)
  * `source` (string): Book, catalog, or import source name (e.g., `"Evangelisches Gesangbuch"`, `"songbeamer_import"`).
  * `value` (string): Entry number or foreign ID (e.g., `"EG 465"`, `"old-id-42"`).
* **`LegalRef`** (`legal_refs`)
  * `scheme` (string): Rights/registration identifier scheme. Suggested international values include `CCLI` (Christian Copyright Licensing International), `ISWC` (ISO 15707 Musical Work Code), `ISRC` (ISO 3901 Recording Code), `GEMA` (DE), `AKM` (AT), `SUISA` (CH), `ASCAP` (US), `BMI` (US), `PRS` (UK), `SACEM` (FR), `SIAE` (IT), `SGAE` (ES), `IPI` (CISAC rights-holder ID), `EAN/UPC` (release barcode), or any custom string.
  * `value` (string): Identifier value.
* **`Link`** (`links`)
  * `type` (string): Suggested values include `audiofile`, `videofile`, `youtube`, `spotify`, `soundcloud`, `applemusic`, `deezer`, `amazonmusic`, `dmx`, `musicsheet`, `background`, `internet`, `image`, or any custom string.
  * `label` (string): Display name in the UI.
  * `uri` (string): Relative file path (preferred for `.pcset` portability), absolute URL, or short cue text (e.g., DMX light cue).

---

## 2. `musical`

| Field | Type | Description |
| :--- | :--- | :--- |
| `bpm` | string | Tempo in beats per minute (or free text like `"68"` / `"120 (halftime)"`). |
| `time_signature` | string | Meter such as `"3/4"`, `"4/4"` or `"6/8"`. |
| `duration` | string | Typical duration (e.g., `"3:15"`). |
| `original_key` | string | Original musical key (e.g., `"Bb"`). |
| `last_played_key` | string | Most recently used key (e.g., `"C"`). |
| `capo` | string | Recommended guitar capo fret (e.g., `"2"`). |
| `feel` | string | Short live/rehearsal feel hint (e.g., `"Slow, swaying ballad, start a cappella"`). |
| `vocal_range` | string | Vocal span for singers/choir directors (e.g., `"F3 - D5"`). |
| `default_arrangement` | string[] | Default playback order referencing `sections[].id` values (e.g., `["v1", "v2", "v3"]`). |

---

## 3. `languages`

Each entry is keyed by an ISO language code (`"de"`, `"en"`, etc.) and contains:

| Field | Type | Description |
| :--- | :--- | :--- |
| `title` | string | Display title in this language. |
| `subtitle` | string | Optional subtitle shown alongside the title (e.g., origin or musical name). |
| `alt_titles` | string[] | Alternative titles / aliases used for search. |
| `notes` | string | Language-specific performance or rehearsal notes. |
| `copyright` | string | Optional language-specific copyright notice (e.g., for translations). |
| `sections` | Section[] | Ordered list of song sections in ChordPro format. |

### `Section`

| Field | Type | Description |
| :--- | :--- | :--- |
| `id` | string | Stable section identifier shared across all language layers (e.g., `"v1"`, `"c1"`, `"b1"`). |
| `type` | string | Structural type (e.g., `"verse"`, `"chorus"`, `"bridge"`, `"pre_chorus"`, `"intro"`, `"outro"`). |
| `label` | string | Human-readable label shown in the editor and live cockpit (e.g., `"Verse 1"`). |
| `chordpro` | string | Lyrics and inline chords in ChordPro notation (`[C]Stille Nacht...`). |

> **Bilingual projection:** When displaying two languages simultaneously, `lyrics-render` pairs sections with the same `id` (e.g., `languages["de"].sections[v1]` and `languages["en"].sections[v1]`).

---

## 4. `custom_fields`

An open `map<string, string>` for domain- or instrument-specific metadata without bloating the core schema. Examples:

* **Solo entertainers / keyboardists:** `keyboard_style`, `keyboard_sound`, `registration_bank`
* **Guitarists:** `guitar_fx`, `tuning`
* **Dance schools:** `dance_style`, `mpm`, `level`

---

## 5. `technical`

| Field | Type | Description |
| :--- | :--- | :--- |
| `created_at` | string (ISO 8601) | UTC timestamp rounded to whole seconds (`YYYY-MM-DDTHH:MM:SSZ`) when the song file was created. |
| `updated_at` | string (ISO 8601) | UTC timestamp rounded to whole seconds (`YYYY-MM-DDTHH:MM:SSZ`) of the last modification. |

---

## Rust Integration Note (`lyrics-core`)

Unit tests in `crates/lyrics-core` should deserialize [`example_song_schema.json`](example_song_schema.json) directly via `include_str!` to verify that the Rust structs stay in sync with this specification.