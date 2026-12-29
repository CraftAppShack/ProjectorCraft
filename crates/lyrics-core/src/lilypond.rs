//! Pure-Rust LilyPond (`.ly`) score & lead-sheet importer.
//!
//! Supports standard GNU LilyPond syntax (including exports from MuseScore, Finale,
//! Sibelius via `musicxml2ly`, Frescobaldi, and hand-authored `.ly` files):
//! - `\header { ... }` metadata (`title`, `subtitle`, `composer`, `poet`, `arranger`,
//!   `copyright`, `meter`, `piece`) including `\markup { ... }` flattening.
//! - Pitch languages: Nederlands (default), `\language "deutsch"`, `\language "english"`,
//!   `\language "italiano"` / `"espanol"` / `"francais"`, and legacy `\include "deutsch.ly"`.
//! - Musical metadata: `\key <pitch> \major|\minor`, `\time N/D`, `\tempo ... = BPM`.
//! - Variable definitions (`varName = \lyricmode { ... }`, `\chordmode { ... }`, melody)
//!   and recursive expansion inside `\score`, `\addlyrics`, `\lyricsto`, `\new Lyrics`,
//!   and `\new ChordNames`.
//! - Lyric joining (`--` hyphens, `__` melisma extenders, `_` skips, `~` ties, `"quoted"`
//!   syllables, explicit durations, `\skip`, `\set stanza = "..."`, `\repeat`).
//! - Chord extraction from `\chordmode` / `\chords` (roots, modifiers, slash bass `/e` and
//!   `/+g`, sticky durations) aligned to lyrics via melody note onsets (including ties and
//!   slurs), explicit lyric durations, or bar checks `|`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

/// Errors produced when importing a LilyPond (`.ly`) file.
#[derive(Debug)]
pub enum LilyPondError {
    NotLilyPond,
    NoLyricsFound,
}

impl fmt::Display for LilyPondError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLilyPond => write!(f, "Input is not a valid LilyPond (.ly) document"),
            Self::NoLyricsFound => {
                write!(f, "LilyPond file does not contain any lyric blocks")
            }
        }
    }
}

impl std::error::Error for LilyPondError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PitchLanguage {
    Nederlands,
    Deutsch,
    English,
    Romance,
}

#[derive(Debug, Clone)]
struct ChordEvent {
    beat_thousandths: u64,
    bar_idx: usize,
    chord: String,
}

#[derive(Debug, Clone)]
struct MelodyOnset {
    beat_thousandths: u64,
}

#[derive(Debug, Clone)]
struct LyricToken {
    text: String,
    is_skip: bool,
    join_next: bool,
    new_line_before: bool,
    explicit_dur: Option<u64>,
    bar_idx: usize,
    stanza_label: Option<String>,
}

#[derive(Debug, Clone)]
struct LyricStream {
    hint_label: Option<String>,
    body: String,
}

#[derive(Debug, Default)]
struct CollectedVars {
    lyrics: Vec<(String, String)>,
    lyrics_map: HashMap<String, String>,
    chords: Vec<(String, String)>,
    chords_map: HashMap<String, String>,
    music: Vec<(String, String)>,
    music_map: HashMap<String, String>,
}

/// Imports a LilyPond (`.ly`) file from raw bytes into a single ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, LilyPondError> {
    if bytes.is_empty() || bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"MThd") {
        return Err(LilyPondError::NotLilyPond);
    }

    let raw = decode_utf8_or_cp1252(bytes);
    let trimmed = raw.trim_start();
    if trimmed.starts_with('<') || trimmed.starts_with("{\\rtf") {
        return Err(LilyPondError::NotLilyPond);
    }

    let stripped = strip_lilypond_comments(&raw);
    if !looks_like_lilypond(&stripped) {
        return Err(LilyPondError::NotLilyPond);
    }

    let song = parse_lilypond_document(&stripped, filename)?;
    Ok(vec![song])
}

fn looks_like_lilypond(text: &str) -> bool {
    const MARKERS: &[&str] = &[
        "\\version",
        "\\header",
        "\\score",
        "\\lyricmode",
        "\\lyrics",
        "\\addlyrics",
        "\\lyricsto",
        "\\chordmode",
        "\\chords",
        "\\relative",
        "\\language",
        "\\new Staff",
        "\\new Voice",
        "\\new Lyrics",
        "\\new ChordNames",
        "\\book",
    ];
    MARKERS.iter().any(|marker| contains_command_outside_strings(text, marker))
}

fn contains_command_outside_strings(text: &str, needle: &str) -> bool {
    let bytes = text.as_bytes();
    let nbytes = needle.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(nbytes) {
            let after = i + nbytes.len();
            if after == bytes.len() || !bytes[after].is_ascii_alphabetic() {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Strips `% ...` line comments and `%{ ... %}` block comments while preserving
/// double-quoted string literals and newline counts.
fn strip_lilypond_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;

    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }

        if c == '%' {
            if i + 1 < chars.len() && chars[i + 1] == '{' {
                // Block comment `%{ ... %}`
                i += 2;
                while i < chars.len() {
                    if chars[i] == '%' && i + 1 < chars.len() && chars[i + 1] == '}' {
                        i += 2;
                        break;
                    }
                    if chars[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                continue;
            } else {
                // Line comment `% ...`
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
        }

        out.push(c);
        i += 1;
    }

    out
}

fn parse_lilypond_document(src: &str, filename: &str) -> Result<Song, LilyPondError> {
    let pitch_lang = detect_pitch_language(src);

    let mut title = String::new();
    let mut subtitle = String::new();
    let mut notes_parts: Vec<String> = Vec::new();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();

    // 1. Extract all `\header { ... }` blocks.
    extract_headers(src, &mut title, &mut subtitle, &mut notes_parts, &mut metadata);

    // 2. Extract global/first musical attributes (`\key`, `\time`, `\tempo`).
    extract_musical_metadata(src, pitch_lang, &mut musical);

    // 3. Collect top-level variable definitions (`foo = \lyricmode { ... }`, `\chordmode`, melody).
    let vars = collect_top_level_variables(src);

    // 4. Extract chord events (`\chordmode` / `\chords`).
    let chords = extract_chord_events(src, &vars, pitch_lang);

    // 5. Extract melody note onsets for rhythmic chord alignment.
    let melody_onsets = extract_primary_melody_onsets(src, &vars, pitch_lang);

    // 6. Collect lyric streams in score order (or fallback to top-level `\lyricmode` variables).
    let lyric_streams = collect_lyric_streams(src, &vars);
    if lyric_streams.is_empty() {
        return Err(LilyPondError::NoLyricsFound);
    }

    // 7. Build deduplicated sections with optional chord alignment.
    let (sections, arrangement) =
        build_sections(&lyric_streams, &vars, &chords, &melody_onsets);
    if sections.is_empty() {
        return Err(LilyPondError::NoLyricsFound);
    }

    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    musical.default_arrangement = arrangement;

    let sample = format!(
        "{title}\n{}",
        sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let default_language = detect_language(&sample);
    let slug = sanitize_slug(&title);

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle,
            alt_titles: Vec::new(),
            notes: notes_parts.join("\n"),
            copyright: String::new(),
            sections,
        },
    );

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug,
        data_type: "song".to_owned(),
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: None,
        technical: Technical::default(),
    })
}

fn detect_pitch_language(src: &str) -> PitchLanguage {
    let mut i = 0;
    let bytes = src.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted_string(src, i);
            continue;
        }
        if let Some(after) = match_command_at(src, i, "\\language")
            .or_else(|| match_command_at(src, i, "\\include"))
        {
            let pos = skip_ws(src, after);
            if let Some((val, next)) = read_quoted_string(src, pos) {
                let lower = val.trim().to_ascii_lowercase();
                if lower == "deutsch" || lower == "deutsch.ly" || lower == "german" {
                    return PitchLanguage::Deutsch;
                }
                if lower == "english" || lower == "english.ly" {
                    return PitchLanguage::English;
                }
                if matches!(
                    lower.as_str(),
                    "italiano"
                        | "italiano.ly"
                        | "espanol"
                        | "espanol.ly"
                        | "español"
                        | "français"
                        | "francais"
                        | "francais.ly"
                ) {
                    return PitchLanguage::Romance;
                }
                if lower == "nederlands" || lower == "nederlands.ly" {
                    return PitchLanguage::Nederlands;
                }
                i = next;
                continue;
            }
        }
        i += 1;
    }
    PitchLanguage::Nederlands
}

fn extract_headers(
    src: &str,
    title: &mut String,
    subtitle: &mut String,
    notes_parts: &mut Vec<String>,
    metadata: &mut Metadata,
) {
    let mut i = 0;
    let bytes = src.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted_string(src, i);
            continue;
        }
        if let Some(after) = match_command_at(src, i, "\\header") {
            let pos = skip_ws(src, after);
            if let Some((block, end)) = extract_braced_block(src, pos) {
                parse_header_block(&block, title, subtitle, notes_parts, metadata);
                i = end;
                continue;
            }
        }
        i += 1;
    }
}

fn parse_header_block(
    block: &str,
    title: &mut String,
    subtitle: &mut String,
    notes_parts: &mut Vec<String>,
    metadata: &mut Metadata,
) {
    let bytes = block.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        i = skip_ws(block, i);
        if i >= bytes.len() {
            break;
        }
        if !bytes[i].is_ascii_alphabetic() {
            if bytes[i] == b'"' {
                i = skip_quoted_string(block, i);
            } else {
                i += 1;
            }
            continue;
        }
        let key_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-') {
            i += 1;
        }
        let key = block[key_start..i].to_ascii_lowercase();
        let after_key = skip_ws(block, i);
        if after_key >= bytes.len() || bytes[after_key] != b'=' {
            continue;
        }
        let val_start = skip_ws(block, after_key + 1);
        let (val_opt, next_pos) = read_lilypond_value(block, val_start);
        i = next_pos;

        let Some(val) = val_opt else {
            continue;
        };
        let cleaned = val.trim();
        if cleaned.is_empty() {
            continue;
        }

        match key.as_str() {
            "title" => {
                if title.is_empty() {
                    *title = cleaned.to_owned();
                }
            }
            "subtitle" | "subsubtitle" => {
                if subtitle.is_empty() {
                    *subtitle = cleaned.to_owned();
                } else if !subtitle.contains(cleaned) {
                    subtitle.push_str(" — ");
                    subtitle.push_str(cleaned);
                }
            }
            "composer" => push_credit(&mut metadata.credits, "composer", cleaned),
            "poet" | "lyricist" => push_credit(&mut metadata.credits, "lyricist", cleaned),
            "arranger" => push_credit(&mut metadata.credits, "arranger", cleaned),
            "copyright" => {
                if metadata.copyright.is_empty() {
                    metadata.copyright = strip_leading_copyright_symbol(cleaned);
                }
            }
            "meter" => notes_parts.push(format!("Meter: {cleaned}")),
            "piece" => notes_parts.push(format!("Piece: {cleaned}")),
            "opus" => notes_parts.push(format!("Opus: {cleaned}")),
            "dedication" => notes_parts.push(format!("Dedication: {cleaned}")),
            _ => {}
        }
    }
}

/// Reads a LilyPond header/property value: `"string"`, `\markup { ... }`, `\markup "..."`,
/// `#...` Scheme expression (returns `None`), or bare identifier.
fn read_lilypond_value(src: &str, start: usize) -> (Option<String>, usize) {
    let bytes = src.as_bytes();
    if start >= bytes.len() {
        return (None, start);
    }

    if bytes[start] == b'"' {
        if let Some((s, next)) = read_quoted_string(src, start) {
            return (Some(s), next);
        }
    }

    if bytes[start] == b'#' {
        // Scheme literal (`##f`, `#'(...)`, `#(...)`, etc.)
        let next = skip_scheme_expr(src, start);
        return (None, next);
    }

    if let Some(after_markup) = match_command_at(src, start, "\\markup") {
        let pos = skip_ws(src, after_markup);
        if pos < bytes.len() && bytes[pos] == b'{' {
            if let Some((inner, end)) = extract_braced_block(src, pos) {
                let text = flatten_markup(&inner);
                return (Some(text), end);
            }
        } else if pos < bytes.len() && bytes[pos] == b'"' {
            if let Some((s, end)) = read_quoted_string(src, pos) {
                return (Some(s), end);
            }
        } else {
            // Single markup command followed by an argument, e.g. `\markup \bold "Title"`
            let mut cur = pos;
            while cur < bytes.len() && bytes[cur] == b'\\' {
                cur += 1;
                while cur < bytes.len()
                    && (bytes[cur].is_ascii_alphanumeric() || bytes[cur] == b'-' || bytes[cur] == b'_')
                {
                    cur += 1;
                }
                cur = skip_ws(src, cur);
            }
            if cur < bytes.len() && bytes[cur] == b'{' {
                if let Some((inner, end)) = extract_braced_block(src, cur) {
                    return (Some(flatten_markup(&inner)), end);
                }
            }
            if cur < bytes.len() && bytes[cur] == b'"' {
                if let Some((s, end)) = read_quoted_string(src, cur) {
                    return (Some(s), end);
                }
            }
            return (None, cur);
        }
    }

    // Bare token until whitespace or `}`
    let mut end = start;
    while end < bytes.len() && !bytes[end].is_ascii_whitespace() && bytes[end] != b'}' {
        end += 1;
    }
    let raw = src[start..end].trim();
    if raw.is_empty() || raw.starts_with('\\') {
        (None, end)
    } else {
        (Some(raw.to_owned()), end)
    }
}

fn flatten_markup(inner: &str) -> String {
    let bytes = inner.as_bytes();
    let mut i = 0;
    let mut parts: Vec<String> = Vec::new();
    while i < bytes.len() {
        i = skip_ws(inner, i);
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'"' => {
                if let Some((s, next)) = read_quoted_string(inner, i) {
                    let t = s.trim();
                    if !t.is_empty() {
                        parts.push(t.to_owned());
                    }
                    i = next;
                } else {
                    i += 1;
                }
            }
            b'{' => {
                if let Some((nested, next)) = extract_braced_block(inner, i) {
                    let t = flatten_markup(&nested);
                    if !t.is_empty() {
                        parts.push(t);
                    }
                    i = next;
                } else {
                    i += 1;
                }
            }
            b'#' => {
                i = skip_scheme_expr(inner, i);
            }
            b'\\' => {
                // Skip markup command like `\bold`, `\italic`, `\column`, `\hspace`, etc.
                i += 1;
                let cmd_start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
                {
                    i += 1;
                }
                let cmd = &inner[cmd_start..i];
                if cmd.eq_ignore_ascii_case("char") {
                    // e.g. `\char ##x00A9` -> skip Scheme char literal
                    let p = skip_ws(inner, i);
                    if p < bytes.len() && bytes[p] == b'#' {
                        i = skip_scheme_expr(inner, p);
                    }
                }
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'{' | b'}' | b'"' | b'\\' | b'#')
                {
                    i += 1;
                }
                let word = inner[start..i].trim();
                if !word.is_empty() {
                    parts.push(word.to_owned());
                }
            }
        }
    }
    parts.join(" ")
}

fn extract_musical_metadata(src: &str, pitch_lang: PitchLanguage, musical: &mut Musical) {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted_string(src, i);
            continue;
        }

        // `\key <pitch> \major|\minor`
        if musical.original_key.is_empty() {
            if let Some(after) = match_command_at(src, i, "\\key") {
                let p1 = skip_ws(src, after);
                let (pitch_tok, p2) = read_ident_token(src, p1);
                let p3 = skip_ws(src, p2);
                if let Some(root) = parse_pitch_name(pitch_tok, pitch_lang) {
                    if match_command_at(src, p3, "\\minor").is_some() {
                        musical.original_key = format!("{root}m");
                    } else if match_command_at(src, p3, "\\major").is_some() {
                        musical.original_key = root;
                    }
                }
                i = p3;
                continue;
            }
        }

        // `\time N/D`
        if musical.time_signature.is_empty() {
            if let Some(after) = match_command_at(src, i, "\\time") {
                let p1 = skip_ws(src, after);
                let mut end = p1;
                while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'/') {
                    end += 1;
                }
                let sig = &src[p1..end];
                if let Some((num, den)) = sig.split_once('/') {
                    if !num.is_empty() && !den.is_empty() && den.chars().all(|c| c.is_ascii_digit()) {
                        musical.time_signature = format!("{num}/{den}");
                    }
                }
                i = end;
                continue;
            }
        }

        // `\tempo ["Andante"] 4 = 96` or `\tempo 4. = 66-72`
        if musical.bpm.is_empty() {
            if let Some(after) = match_command_at(src, i, "\\tempo") {
                let mut p = skip_ws(src, after);
                if p < bytes.len() && bytes[p] == b'"' {
                    p = skip_quoted_string(src, p);
                    p = skip_ws(src, p);
                } else if let Some(after_m) = match_command_at(src, p, "\\markup") {
                    let (_, next) = read_lilypond_value(src, after_m - "\\markup".len());
                    p = skip_ws(src, next);
                }
                // Expect `<dur> = <bpm>`
                let dur_start = p;
                while p < bytes.len() && (bytes[p].is_ascii_digit() || bytes[p] == b'.') {
                    p += 1;
                }
                if p > dur_start {
                    p = skip_ws(src, p);
                    if p < bytes.len() && bytes[p] == b'=' {
                        p = skip_ws(src, p + 1);
                        let bpm_start = p;
                        while p < bytes.len() && bytes[p].is_ascii_digit() {
                            p += 1;
                        }
                        if let Ok(bpm) = src[bpm_start..p].parse::<u32>() {
                            if (20..=300).contains(&bpm) {
                                musical.bpm = bpm.to_string();
                            }
                        }
                    }
                }
                i = p.max(after);
                continue;
            }
        }

        i += 1;
    }
}

/// Scans top-level LilyPond variable assignments like:
/// `verseOne = \lyricmode { ... }`, `harmonies = \chordmode { ... }`, `melody = \relative c' { ... }`.
fn collect_top_level_variables(src: &str) -> CollectedVars {
    let mut vars = CollectedVars::default();
    let bytes = src.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        i = skip_ws(src, i);
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'"' => {
                i = skip_quoted_string(src, i);
            }
            b'{' => {
                if let Some((_, end)) = extract_braced_block(src, i) {
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'<' if i + 1 < bytes.len() && bytes[i + 1] == b'<' => {
                if let Some((_, end)) = extract_angle_block(src, i) {
                    i = end;
                } else {
                    i += 2;
                }
            }
            b'\\' => {
                // Skip top-level commands like `\version "..."`, `\header { ... }`, `\score { ... }`
                let cmd_end = skip_command_name(src, i);
                let cmd = &src[i..cmd_end];
                let after = skip_ws(src, cmd_end);
                if matches!(
                    cmd,
                    "\\header" | "\\score" | "\\paper" | "\\layout" | "\\midi" | "\\book" | "\\bookpart"
                ) {
                    if let Some((_, end)) = extract_braced_block(src, after) {
                        i = end;
                        continue;
                    }
                }
                i = cmd_end;
            }
            b if b.is_ascii_alphabetic() => {
                let name_start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
                {
                    i += 1;
                }
                let name = src[name_start..i].to_owned();
                let after_name = skip_ws(src, i);
                if after_name >= bytes.len() || bytes[after_name] != b'=' {
                    continue;
                }
                let rhs = skip_ws(src, after_name + 1);

                // `\lyricmode { ... }` or `\lyrics { ... }`
                if let Some(after_cmd) = match_command_at(src, rhs, "\\lyricmode")
                    .or_else(|| match_command_at(src, rhs, "\\lyrics"))
                {
                    let brace_pos = skip_ws(src, after_cmd);
                    if let Some((body, end)) = extract_braced_block(src, brace_pos) {
                        vars.lyrics.push((name.clone(), body.clone()));
                        vars.lyrics_map.insert(name, body);
                        i = end;
                        continue;
                    }
                }

                // `\chordmode { ... }` or `\chords { ... }`
                if let Some(after_cmd) = match_command_at(src, rhs, "\\chordmode")
                    .or_else(|| match_command_at(src, rhs, "\\chords"))
                {
                    let brace_pos = skip_ws(src, after_cmd);
                    if let Some((body, end)) = extract_braced_block(src, brace_pos) {
                        vars.chords.push((name.clone(), body.clone()));
                        vars.chords_map.insert(name, body);
                        i = end;
                        continue;
                    }
                }

                // Music / melody expression: `\relative ... { ... }`, `\fixed ... { ... }`,
                // `\transpose ... { ... }`, or bare `{ ... }`
                if let Some((body, end)) = extract_music_rhs_block(src, rhs) {
                    vars.music.push((name.clone(), body.clone()));
                    vars.music_map.insert(name, body);
                    i = end;
                    continue;
                }

                i = rhs;
            }
            _ => {
                i += 1;
            }
        }
    }

    vars
}

/// Extracts `{ ... }` from a music RHS such as `\relative c' { ... }`, `\fixed c' { ... }`,
/// `\transpose c d { ... }`, or plain `{ ... }`.
fn extract_music_rhs_block(src: &str, mut pos: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    pos = skip_ws(src, pos);
    if pos >= bytes.len() {
        return None;
    }

    // Peel wrapper music commands like `\relative c'`, `\fixed c'`, `\transpose c d`, `\absolute`
    for _ in 0..4 {
        pos = skip_ws(src, pos);
        if pos < bytes.len() && bytes[pos] == b'{' {
            return extract_braced_block(src, pos);
        }
        if let Some(after) = match_command_at(src, pos, "\\relative")
            .or_else(|| match_command_at(src, pos, "\\fixed"))
            .or_else(|| match_command_at(src, pos, "\\absolute"))
        {
            pos = skip_ws(src, after);
            if pos < bytes.len() && bytes[pos] != b'{' {
                // Skip optional reference pitch like `c'` or `bes,`
                while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'{' {
                    pos += 1;
                }
            }
            continue;
        }
        if let Some(after) = match_command_at(src, pos, "\\transpose") {
            pos = skip_ws(src, after);
            for _ in 0..2 {
                while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'{' {
                    pos += 1;
                }
                pos = skip_ws(src, pos);
            }
            continue;
        }
        break;
    }

    None
}

/// Collects chord events from `\chordmode` / `\chords` blocks (preferring `\score` order,
/// falling back to top-level chord variables).
fn extract_chord_events(
    src: &str,
    vars: &CollectedVars,
    pitch_lang: PitchLanguage,
) -> Vec<ChordEvent> {
    let mut chord_bodies: Vec<String> = Vec::new();

    // Look for `\score { ... }` blocks first
    let scores = find_all_command_blocks(src, "\\score");
    let search_scopes: Vec<&str> = if scores.is_empty() {
        vec![src]
    } else {
        scores.iter().map(String::as_str).collect()
    };

    for scope in search_scopes {
        let bytes = scope.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                i = skip_quoted_string(scope, i);
                continue;
            }
            if let Some(after) = match_command_at(scope, i, "\\chordmode")
                .or_else(|| match_command_at(scope, i, "\\chords"))
            {
                let p = skip_ws(scope, after);
                if let Some((body, end)) = extract_braced_block(scope, p) {
                    chord_bodies.push(body);
                    i = end;
                    continue;
                }
            }
            if let Some(after) = match_command_at(scope, i, "\\new")
                .or_else(|| match_command_at(scope, i, "\\context"))
            {
                let p = skip_ws(scope, after);
                let (ctx, after_ctx) = read_ident_token(scope, p);
                if ctx == "ChordNames" {
                    let mut p2 = skip_ws(scope, after_ctx);
                    // Skip optional `= "name"`
                    if p2 < bytes.len() && bytes[p2] == b'=' {
                        p2 = skip_ws(scope, p2 + 1);
                        if p2 < bytes.len() && bytes[p2] == b'"' {
                            p2 = skip_quoted_string(scope, p2);
                            p2 = skip_ws(scope, p2);
                        }
                    }
                    // Skip optional `\with { ... }`
                    if let Some(after_with) = match_command_at(scope, p2, "\\with") {
                        let pw = skip_ws(scope, after_with);
                        if let Some((_, end_w)) = extract_braced_block(scope, pw) {
                            p2 = skip_ws(scope, end_w);
                        }
                    }
                    if let Some(after_cm) = match_command_at(scope, p2, "\\chordmode")
                        .or_else(|| match_command_at(scope, p2, "\\chords"))
                    {
                        let pb = skip_ws(scope, after_cm);
                        if let Some((body, end)) = extract_braced_block(scope, pb) {
                            chord_bodies.push(body);
                            i = end;
                            continue;
                        }
                    } else if p2 < bytes.len() && bytes[p2] == b'{' {
                        if let Some((body, end)) = extract_braced_block(scope, p2) {
                            chord_bodies.push(body);
                            i = end;
                            continue;
                        }
                    } else if p2 < bytes.len() && bytes[p2] == b'\\' {
                        let end = skip_command_name(scope, p2);
                        let var_name = &scope[p2 + 1..end];
                        if let Some(var_body) = vars.chords_map.get(var_name) {
                            chord_bodies.push(var_body.clone());
                            i = end;
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
    }

    if chord_bodies.is_empty() {
        for (_, body) in &vars.chords {
            chord_bodies.push(body.clone());
        }
    }

    let Some(first_body) = chord_bodies.into_iter().next() else {
        return Vec::new();
    };

    let mut events = Vec::new();
    let mut beat_pos = 0u64;
    let mut bar_idx = 0usize;
    let mut last_dur = 1000u64;
    let mut visited = HashSet::new();
    parse_chord_stream(
        &first_body,
        &vars.chords_map,
        pitch_lang,
        &mut beat_pos,
        &mut bar_idx,
        &mut last_dur,
        &mut events,
        &mut visited,
    );
    events
}

#[allow(clippy::too_many_arguments)]
fn parse_chord_stream(
    body: &str,
    chord_vars: &HashMap<String, String>,
    pitch_lang: PitchLanguage,
    beat_pos: &mut u64,
    bar_idx: &mut usize,
    last_dur: &mut u64,
    events: &mut Vec<ChordEvent>,
    visited: &mut HashSet<String>,
) {
    let bytes = body.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        i = skip_ws(body, i);
        if i >= bytes.len() {
            break;
        }

        match bytes[i] {
            b'"' => {
                i = skip_quoted_string(body, i);
            }
            b'|' => {
                *bar_idx += 1;
                i += 1;
            }
            b'{' => {
                if let Some((inner, end)) = extract_braced_block(body, i) {
                    parse_chord_stream(
                        &inner, chord_vars, pitch_lang, beat_pos, bar_idx, last_dur, events,
                        visited,
                    );
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'\\' => {
                let cmd_end = skip_command_name(body, i);
                let cmd = &body[i..cmd_end];
                match cmd {
                    "\\repeat" => {
                        let p1 = skip_ws(body, cmd_end);
                        let (rep_kind, p2) = read_ident_token(body, p1);
                        let p3 = skip_ws(body, p2);
                        let (count_tok, p4) = read_word_token(body, p3);
                        let count = count_tok.parse::<usize>().unwrap_or(1).clamp(1, 32);
                        let p5 = skip_ws(body, p4);
                        if let Some((inner, end)) = extract_braced_block(body, p5) {
                            let times = if rep_kind == "unfold" { count } else { 1 };
                            for _ in 0..times {
                                parse_chord_stream(
                                    &inner, chord_vars, pitch_lang, beat_pos, bar_idx, last_dur,
                                    events, visited,
                                );
                            }
                            i = end;
                            continue;
                        }
                        i = p5;
                    }
                    "\\set" | "\\override" => {
                        i = skip_assignment_statement(body, cmd_end);
                    }
                    "\\partial" => {
                        let p = skip_ws(body, cmd_end);
                        let (_, next) = read_word_token(body, p);
                        i = next;
                    }
                    "\\germanChords"
                    | "\\semiGermanChords"
                    | "\\italianChords"
                    | "\\frenchChords"
                    | "\\chordmode"
                    | "\\chords"
                    | "\\alternative" => {
                        i = cmd_end;
                    }
                    _ => {
                        let var_name = &cmd[1..];
                        if let Some(var_body) = chord_vars.get(var_name) {
                            if visited.insert(var_name.to_owned()) {
                                parse_chord_stream(
                                    var_body, chord_vars, pitch_lang, beat_pos, bar_idx, last_dur,
                                    events, visited,
                                );
                                visited.remove(var_name);
                            }
                        }
                        i = cmd_end;
                    }
                }
            }
            b if b.is_ascii_alphabetic() => {
                let tok_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'{' | b'}' | b'|' | b'\\' | b'"')
                {
                    i += 1;
                }
                let token = &body[tok_start..i];
                if let Some((chord_opt, dur_opt)) = parse_chordmode_token(token, pitch_lang) {
                    let dur = dur_opt.unwrap_or(*last_dur);
                    *last_dur = dur;
                    if let Some(chord) = chord_opt {
                        events.push(ChordEvent {
                            beat_thousandths: *beat_pos,
                            bar_idx: *bar_idx,
                            chord,
                        });
                    }
                    *beat_pos = beat_pos.saturating_add(dur);
                }
            }
            _ => {
                i += 1;
            }
        }
    }
}

/// Parses a single `\chordmode` token such as `c1`, `fis2:m7`, `d4/fis`, `bes2.:maj7/+f`,
/// `s1`, or `r2`.
/// Returns `Some((Some(chord_symbol), duration))` for chords, `Some((None, duration))` for skips/rests.
fn parse_chordmode_token(
    token: &str,
    pitch_lang: PitchLanguage,
) -> Option<(Option<String>, Option<u64>)> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }

    // Rests & spacer rests: `r4`, `R1*2`, `s2.`
    let first = token.as_bytes()[0];
    if matches!(first, b'r' | b'R' | b's') {
        let rest = &token[1..];
        if rest.is_empty() || rest.as_bytes()[0].is_ascii_digit() {
            let dur = if rest.is_empty() {
                None
            } else {
                parse_lilypond_duration(rest)
            };
            return Some((None, dur));
        }
    }

    // Split off optional slash bass (`/e`, `/+g`) first
    let (before_slash, bass_part) = match token.find('/') {
        Some(pos) => (&token[..pos], Some(&token[pos + 1..])),
        None => (token, None),
    };

    // Split off optional `:modifiers`
    let (pitch_and_dur, mods_part) = match before_slash.find(':') {
        Some(pos) => (&before_slash[..pos], Some(&before_slash[pos + 1..])),
        None => (before_slash, None),
    };

    // Separate pitch letters from octave marks (`'`, `,`) and duration digits
    let split_idx = pitch_and_dur
        .find(|c: char| !c.is_ascii_alphabetic() && c != '-')
        .unwrap_or(pitch_and_dur.len());
    let pitch_str = &pitch_and_dur[..split_idx];
    let after_pitch = &pitch_and_dur[split_idx..];

    let root = parse_pitch_name(pitch_str, pitch_lang)?;

    // Strip octave marks `'` / `,` from `after_pitch` to get duration
    let dur_str = after_pitch.trim_start_matches(['\'', ',', '!', '?']);
    let dur = if dur_str.is_empty() {
        None
    } else {
        parse_lilypond_duration(dur_str)
    };

    let quality = mods_part
        .map(format_chordmode_modifiers)
        .unwrap_or_default();

    let mut symbol = format!("{root}{quality}");
    if let Some(raw_bass) = bass_part {
        let bass_clean = raw_bass
            .trim_start_matches('+')
            .trim_end_matches(|c: char| !c.is_ascii_alphabetic() && c != '-');
        if let Some(bass_note) = parse_pitch_name(bass_clean, pitch_lang) {
            symbol.push('/');
            symbol.push_str(&bass_note);
        }
    }

    Some((Some(symbol), dur))
}

fn format_chordmode_modifiers(raw: &str) -> String {
    let m = raw.trim().to_ascii_lowercase();
    if m.is_empty() || m == "1" || m == "3.5" {
        return String::new();
    }

    // Direct common modifiers
    match m.as_str() {
        "m" | "min" => return "m".to_owned(),
        "m7" | "min7" => return "m7".to_owned(),
        "m6" | "min6" => return "m6".to_owned(),
        "m9" | "min9" => return "m9".to_owned(),
        "m11" | "min11" => return "m11".to_owned(),
        "m13" | "min13" => return "m13".to_owned(),
        "maj" | "maj7" => return "maj7".to_owned(),
        "maj9" => return "maj9".to_owned(),
        "maj11" => return "maj11".to_owned(),
        "maj13" => return "maj13".to_owned(),
        "dim" => return "dim".to_owned(),
        "dim7" => return "dim7".to_owned(),
        "aug" | "5+" => return "aug".to_owned(),
        "aug7" => return "aug7".to_owned(),
        "sus" | "sus4" => return "sus4".to_owned(),
        "sus2" => return "sus2".to_owned(),
        "m7.5-" | "min7.5-" => return "m7b5".to_owned(),
        "5" => return "5".to_owned(),
        "6" => return "6".to_owned(),
        "7" => return "7".to_owned(),
        "9" => return "9".to_owned(),
        "11" => return "11".to_owned(),
        "13" => return "13".to_owned(),
        "5.9" | "add9" => return "add9".to_owned(),
        _ => {}
    }

    // Compound dot-separated modifiers like `7.9-`, `m7.9`, `maj7.11+`, `9^3`
    let base = m.split('^').next().unwrap_or(&m);
    let mut out = String::new();
    for (idx, part) in base.split('.').enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            match part {
                "m" | "min" => out.push('m'),
                "m7" | "min7" => out.push_str("m7"),
                "maj" | "maj7" => out.push_str("maj7"),
                "dim" => out.push_str("dim"),
                "aug" => out.push_str("aug"),
                "sus" | "sus4" => out.push_str("sus4"),
                "sus2" => out.push_str("sus2"),
                other => out.push_str(&format_degree_token(other)),
            }
        } else {
            out.push_str(&format_degree_token(part));
        }
    }
    out
}

fn format_degree_token(part: &str) -> String {
    if let Some(num) = part.strip_suffix('-') {
        format!("b{num}")
    } else if let Some(num) = part.strip_suffix('+') {
        format!("#{num}")
    } else {
        part.to_owned()
    }
}

/// Extracts note onset timestamps from the primary melody voice so chords can be aligned
/// accurately to syllable indices.
fn extract_primary_melody_onsets(
    src: &str,
    vars: &CollectedVars,
    pitch_lang: PitchLanguage,
) -> Vec<MelodyOnset> {
    // 1. Prefer a music variable whose name hints at vocal/melody, or the first music variable.
    let mut candidate_body: Option<String> = None;
    for (name, body) in &vars.music {
        let lower = name.to_ascii_lowercase();
        if lower.contains("melod")
            || lower.contains("voice")
            || lower.contains("vocal")
            || lower.contains("sopran")
            || lower.contains("gesang")
            || lower.contains("sing")
        {
            candidate_body = Some(body.clone());
            break;
        }
    }

    // 2. Otherwise inspect `\score` for `\new Voice` / `\relative` blocks.
    if candidate_body.is_none() {
        for score in find_all_command_blocks(src, "\\score") {
            if let Some(body) = find_first_melody_in_scope(&score, &vars.music_map) {
                candidate_body = Some(body);
                break;
            }
        }
    }

    // 3. Fallback to first top-level music variable or `\relative` block in document.
    if candidate_body.is_none() {
        if let Some((_, body)) = vars.music.first() {
            candidate_body = Some(body.clone());
        } else if let Some(body) = find_first_melody_in_scope(src, &vars.music_map) {
            candidate_body = Some(body);
        }
    }

    let Some(body) = candidate_body else {
        return Vec::new();
    };

    let mut onsets = Vec::new();
    let mut beat_pos = 0u64;
    let mut last_dur = 1000u64;
    let mut prev_tied = false;
    let mut slur_depth = 0usize;
    let mut visited = HashSet::new();

    parse_melody_stream(
        &body,
        &vars.music_map,
        pitch_lang,
        (1, 1),
        &mut beat_pos,
        &mut last_dur,
        &mut prev_tied,
        &mut slur_depth,
        &mut onsets,
        &mut visited,
    );

    onsets
}

fn find_first_melody_in_scope(
    scope: &str,
    music_vars: &HashMap<String, String>,
) -> Option<String> {
    let bytes = scope.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted_string(scope, i);
            continue;
        }
        // Skip chord / lyric / header blocks
        if let Some(after) = match_command_at(scope, i, "\\chordmode")
            .or_else(|| match_command_at(scope, i, "\\chords"))
            .or_else(|| match_command_at(scope, i, "\\lyricmode"))
            .or_else(|| match_command_at(scope, i, "\\lyrics"))
            .or_else(|| match_command_at(scope, i, "\\addlyrics"))
            .or_else(|| match_command_at(scope, i, "\\header"))
            .or_else(|| match_command_at(scope, i, "\\layout"))
            .or_else(|| match_command_at(scope, i, "\\midi"))
        {
            let p = skip_ws(scope, after);
            if let Some((_, end)) = extract_braced_block(scope, p) {
                i = end;
                continue;
            }
        }
        if let Some(after) = match_command_at(scope, i, "\\new") {
            let p = skip_ws(scope, after);
            let (ctx, after_ctx) = read_ident_token(scope, p);
            if ctx == "Voice" {
                let mut p2 = skip_ws(scope, after_ctx);
                if p2 < bytes.len() && bytes[p2] == b'=' {
                    p2 = skip_ws(scope, p2 + 1);
                    if p2 < bytes.len() && bytes[p2] == b'"' {
                        p2 = skip_quoted_string(scope, p2);
                        p2 = skip_ws(scope, p2);
                    }
                }
                if let Some((body, _)) = extract_music_rhs_block(scope, p2) {
                    return Some(body);
                }
                if p2 < bytes.len() && bytes[p2] == b'\\' {
                    let end = skip_command_name(scope, p2);
                    let var_name = &scope[p2 + 1..end];
                    if let Some(v) = music_vars.get(var_name) {
                        return Some(v.clone());
                    }
                }
            }
        }
        if match_command_at(scope, i, "\\relative").is_some()
            || match_command_at(scope, i, "\\fixed").is_some()
        {
            if let Some((body, _)) = extract_music_rhs_block(scope, i) {
                return Some(body);
            }
        }
        i += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn parse_melody_stream(
    body: &str,
    music_vars: &HashMap<String, String>,
    pitch_lang: PitchLanguage,
    tuplet_ratio: (u64, u64),
    beat_pos: &mut u64,
    last_dur: &mut u64,
    prev_tied: &mut bool,
    slur_depth: &mut usize,
    onsets: &mut Vec<MelodyOnset>,
    visited: &mut HashSet<String>,
) {
    let bytes = body.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        i = skip_ws(body, i);
        if i >= bytes.len() {
            break;
        }

        match bytes[i] {
            b'"' => {
                i = skip_quoted_string(body, i);
            }
            b'|' => {
                i += 1;
            }
            b'~' => {
                *prev_tied = true;
                i += 1;
            }
            b'(' => {
                *slur_depth += 1;
                i += 1;
            }
            b')' => {
                *slur_depth = slur_depth.saturating_sub(1);
                i += 1;
            }
            b'<' => {
                // Simultaneous chord `<c e g>4` counts as a single note onset
                if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                    if let Some((_, end)) = extract_angle_block(body, i) {
                        i = end;
                    } else {
                        i += 2;
                    }
                    continue;
                }
                if let Some(close) = body[i + 1..].find('>') {
                    let after_close = i + 1 + close + 1;
                    let (dur_tok, next) = read_duration_suffix(body, after_close);
                    let dur = dur_tok.unwrap_or(*last_dur);
                    *last_dur = dur;
                    let scaled = (dur * tuplet_ratio.0) / tuplet_ratio.1.max(1);
                    if !*prev_tied && *slur_depth == 0 {
                        onsets.push(MelodyOnset {
                            beat_thousandths: *beat_pos,
                        });
                    }
                    *prev_tied = false;
                    *beat_pos = beat_pos.saturating_add(scaled);
                    i = next;
                } else {
                    i += 1;
                }
            }
            b'{' => {
                if let Some((inner, end)) = extract_braced_block(body, i) {
                    parse_melody_stream(
                        &inner,
                        music_vars,
                        pitch_lang,
                        tuplet_ratio,
                        beat_pos,
                        last_dur,
                        prev_tied,
                        slur_depth,
                        onsets,
                        visited,
                    );
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'\\' => {
                let cmd_end = skip_command_name(body, i);
                let cmd = &body[i..cmd_end];
                match cmd {
                    "\\key" => {
                        // Skip `<pitch> \major|\minor`
                        let p1 = skip_ws(body, cmd_end);
                        let (_, p2) = read_ident_token(body, p1);
                        let p3 = skip_ws(body, p2);
                        i = skip_command_name(body, p3);
                    }
                    "\\time" | "\\clef" | "\\partial" | "\\bar" | "\\mark" => {
                        let p1 = skip_ws(body, cmd_end);
                        if p1 < bytes.len() && bytes[p1] == b'"' {
                            i = skip_quoted_string(body, p1);
                        } else if p1 < bytes.len() && bytes[p1] == b'\\' {
                            i = skip_command_name(body, p1);
                        } else {
                            let (_, next) = read_word_token(body, p1);
                            i = next;
                        }
                    }
                    "\\tempo" => {
                        let mut p = skip_ws(body, cmd_end);
                        if p < bytes.len() && bytes[p] == b'"' {
                            p = skip_quoted_string(body, p);
                            p = skip_ws(body, p);
                        }
                        let (_, p2) = read_word_token(body, p);
                        let p3 = skip_ws(body, p2);
                        if p3 < bytes.len() && bytes[p3] == b'=' {
                            let p4 = skip_ws(body, p3 + 1);
                            let (_, p5) = read_word_token(body, p4);
                            i = p5;
                        } else {
                            i = p2;
                        }
                    }
                    "\\grace" | "\\acciaccatura" | "\\appoggiatura" => {
                        let p = skip_ws(body, cmd_end);
                        if let Some((_, end)) = extract_braced_block(body, p) {
                            i = end;
                        } else {
                            let (_, next) = read_word_token(body, p);
                            i = next;
                        }
                    }
                    "\\tuplet" | "\\times" => {
                        let p1 = skip_ws(body, cmd_end);
                        let (ratio_tok, p2) = read_word_token(body, p1);
                        let (num, den) = ratio_tok
                            .split_once('/')
                            .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
                            .unwrap_or((1, 1));
                        // `\tuplet 3/2` scales by `2/3`; `\times 2/3` scales by `2/3`.
                        let factor = if cmd == "\\tuplet" {
                            (den, num)
                        } else {
                            (num, den)
                        };
                        let p3 = skip_ws(body, p2);
                        if let Some((inner, end)) = extract_braced_block(body, p3) {
                            parse_melody_stream(
                                &inner,
                                music_vars,
                                pitch_lang,
                                (tuplet_ratio.0 * factor.0, tuplet_ratio.1 * factor.1),
                                beat_pos,
                                last_dur,
                                prev_tied,
                                slur_depth,
                                onsets,
                                visited,
                            );
                            i = end;
                        } else {
                            i = p3;
                        }
                    }
                    "\\repeat" => {
                        let p1 = skip_ws(body, cmd_end);
                        let (rep_kind, p2) = read_ident_token(body, p1);
                        let p3 = skip_ws(body, p2);
                        let (count_tok, p4) = read_word_token(body, p3);
                        let count = count_tok.parse::<usize>().unwrap_or(1).clamp(1, 32);
                        let p5 = skip_ws(body, p4);
                        if let Some((inner, end)) = extract_braced_block(body, p5) {
                            let times = if rep_kind == "unfold" { count } else { 1 };
                            for _ in 0..times {
                                parse_melody_stream(
                                    &inner,
                                    music_vars,
                                    pitch_lang,
                                    tuplet_ratio,
                                    beat_pos,
                                    last_dur,
                                    prev_tied,
                                    slur_depth,
                                    onsets,
                                    visited,
                                );
                            }
                            i = end;
                        } else {
                            i = p5;
                        }
                    }
                    "\\relative" | "\\fixed" | "\\absolute" => {
                        let p = skip_ws(body, cmd_end);
                        if p < bytes.len() && bytes[p] != b'{' {
                            let (_, next) = read_word_token(body, p);
                            i = next;
                        } else {
                            i = p;
                        }
                    }
                    "\\set" | "\\override" => {
                        i = skip_assignment_statement(body, cmd_end);
                    }
                    _ => {
                        let var_name = &cmd[1..];
                        if let Some(var_body) = music_vars.get(var_name) {
                            if visited.insert(var_name.to_owned()) {
                                parse_melody_stream(
                                    var_body,
                                    music_vars,
                                    pitch_lang,
                                    tuplet_ratio,
                                    beat_pos,
                                    last_dur,
                                    prev_tied,
                                    slur_depth,
                                    onsets,
                                    visited,
                                );
                                visited.remove(var_name);
                            }
                        }
                        i = cmd_end;
                    }
                }
            }
            b if b.is_ascii_alphabetic() => {
                let tok_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(
                        bytes[i],
                        b'{' | b'}' | b'|' | b'\\' | b'"' | b'~' | b'(' | b')' | b'[' | b']'
                    )
                {
                    i += 1;
                }
                let token = &body[tok_start..i];
                // Strip trailing articulation markers like `-`, `^`, `_`, `.`, `!` after duration
                let clean_tok = token.split(['^', '_']).next().unwrap_or(token);
                let first = clean_tok.as_bytes()[0];

                // Rest or spacer rest
                if matches!(first, b'r' | b'R' | b's') {
                    let rest = &clean_tok[1..];
                    if rest.is_empty() || rest.as_bytes()[0].is_ascii_digit() {
                        let dur = if rest.is_empty() {
                            *last_dur
                        } else {
                            parse_lilypond_duration(rest).unwrap_or(*last_dur)
                        };
                        *last_dur = dur;
                        let scaled = (dur * tuplet_ratio.0) / tuplet_ratio.1.max(1);
                        *beat_pos = beat_pos.saturating_add(scaled);
                        *prev_tied = false;
                        continue;
                    }
                }

                // Pitch note token
                let split_idx = clean_tok
                    .find(|c: char| !c.is_ascii_alphabetic() && c != '-')
                    .unwrap_or(clean_tok.len());
                let pitch_part = &clean_tok[..split_idx];
                let after_pitch = &clean_tok[split_idx..];

                if parse_pitch_name(pitch_part, pitch_lang).is_some() {
                    let dur_part = after_pitch.trim_start_matches(['\'', ',', '!', '?']);
                    let dur = if dur_part.is_empty() {
                        *last_dur
                    } else {
                        parse_lilypond_duration(dur_part).unwrap_or(*last_dur)
                    };
                    *last_dur = dur;
                    let scaled = (dur * tuplet_ratio.0) / tuplet_ratio.1.max(1);

                    // Emit onset unless tied from previous note or inside an active slur
                    if !*prev_tied && *slur_depth == 0 {
                        onsets.push(MelodyOnset {
                            beat_thousandths: *beat_pos,
                        });
                    }
                    *prev_tied = false;
                    *beat_pos = beat_pos.saturating_add(scaled);
                }
            }
            _ => {
                i += 1;
            }
        }
    }
}

/// Collects lyric streams in `\score` order (via `\addlyrics`, `\lyricsto`, `\new Lyrics`),
/// falling back to top-level `\lyricmode` variables if no `\score` lyrics are found.
fn collect_lyric_streams(src: &str, vars: &CollectedVars) -> Vec<LyricStream> {
    let mut streams: Vec<LyricStream> = Vec::new();
    let scores = find_all_command_blocks(src, "\\score");
    let scopes: Vec<&str> = if scores.is_empty() {
        vec![src]
    } else {
        scores.iter().map(String::as_str).collect()
    };

    for scope in scopes {
        let bytes = scope.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                i = skip_quoted_string(scope, i);
                continue;
            }

            // `\addlyrics { ... }`
            if let Some(after) = match_command_at(scope, i, "\\addlyrics") {
                let p = skip_ws(scope, after);
                if let Some((body, end)) = extract_braced_block(scope, p) {
                    streams.push(LyricStream {
                        hint_label: None,
                        body,
                    });
                    i = end;
                    continue;
                }
            }

            // `\lyricsto "voice" { ... }` or `\lyricsto "voice" \varName`
            if let Some(after) = match_command_at(scope, i, "\\lyricsto") {
                let mut p = skip_ws(scope, after);
                if p < bytes.len() && bytes[p] == b'"' {
                    p = skip_quoted_string(scope, p);
                } else {
                    let (_, next) = read_word_token(scope, p);
                    p = next;
                }
                p = skip_ws(scope, p);
                if let Some(after_lm) = match_command_at(scope, p, "\\lyricmode")
                    .or_else(|| match_command_at(scope, p, "\\lyrics"))
                {
                    p = skip_ws(scope, after_lm);
                }
                if let Some((body, end)) = extract_braced_block(scope, p) {
                    streams.push(LyricStream {
                        hint_label: None,
                        body,
                    });
                    i = end;
                    continue;
                } else if p < bytes.len() && bytes[p] == b'\\' {
                    let end = skip_command_name(scope, p);
                    let var_name = &scope[p + 1..end];
                    if let Some(var_body) = vars.lyrics_map.get(var_name) {
                        streams.push(LyricStream {
                            hint_label: Some(var_name.to_owned()),
                            body: var_body.clone(),
                        });
                        i = end;
                        continue;
                    }
                }
            }

            // `\new Lyrics ...` (not followed by `\lyricsto`, which is handled above)
            if let Some(after) = match_command_at(scope, i, "\\new")
                .or_else(|| match_command_at(scope, i, "\\context"))
            {
                let p = skip_ws(scope, after);
                let (ctx, after_ctx) = read_ident_token(scope, p);
                if ctx == "Lyrics" {
                    let mut p2 = skip_ws(scope, after_ctx);
                    if p2 < bytes.len() && bytes[p2] == b'=' {
                        p2 = skip_ws(scope, p2 + 1);
                        if p2 < bytes.len() && bytes[p2] == b'"' {
                            p2 = skip_quoted_string(scope, p2);
                            p2 = skip_ws(scope, p2);
                        }
                    }
                    if let Some(after_with) = match_command_at(scope, p2, "\\with") {
                        let pw = skip_ws(scope, after_with);
                        if let Some((_, end_w)) = extract_braced_block(scope, pw) {
                            p2 = skip_ws(scope, end_w);
                        }
                    }
                    if match_command_at(scope, p2, "\\lyricsto").is_some() {
                        // Let the `\lyricsto` handler above process this cleanly
                        i = p2;
                        continue;
                    }
                    if let Some(after_lm) = match_command_at(scope, p2, "\\lyricmode")
                        .or_else(|| match_command_at(scope, p2, "\\lyrics"))
                    {
                        let pb = skip_ws(scope, after_lm);
                        if let Some((body, end)) = extract_braced_block(scope, pb) {
                            streams.push(LyricStream {
                                hint_label: None,
                                body,
                            });
                            i = end;
                            continue;
                        }
                    } else if p2 < bytes.len() && bytes[p2] == b'\\' {
                        let end = skip_command_name(scope, p2);
                        let var_name = &scope[p2 + 1..end];
                        if let Some(var_body) = vars.lyrics_map.get(var_name) {
                            streams.push(LyricStream {
                                hint_label: Some(var_name.to_owned()),
                                body: var_body.clone(),
                            });
                            i = end;
                            continue;
                        }
                    } else if p2 < bytes.len() && bytes[p2] == b'{' {
                        if let Some((body, end)) = extract_braced_block(scope, p2) {
                            streams.push(LyricStream {
                                hint_label: None,
                                body,
                            });
                            i = end;
                            continue;
                        }
                    }
                }
            }

            i += 1;
        }
    }

    // Fallback: top-level `foo = \lyricmode { ... }` variables when no `\score` references them
    if streams.is_empty() {
        for (name, body) in &vars.lyrics {
            streams.push(LyricStream {
                hint_label: Some(name.clone()),
                body: body.clone(),
            });
        }
    }

    // Final fallback: standalone `\lyricmode { ... }` / `\lyrics { ... }` anywhere in file
    if streams.is_empty() {
        for body in find_all_command_blocks(src, "\\lyricmode")
            .into_iter()
            .chain(find_all_command_blocks(src, "\\lyrics"))
        {
            streams.push(LyricStream {
                hint_label: None,
                body,
            });
        }
    }

    streams
}

fn build_sections(
    streams: &[LyricStream],
    vars: &CollectedVars,
    chords: &[ChordEvent],
    melody_onsets: &[MelodyOnset],
) -> (Vec<Section>, Vec<String>) {
    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_by_content: HashMap<(String, String), String> = HashMap::new();

    for stream in streams {
        let mut tokens: Vec<LyricToken> = Vec::new();
        let mut bar_idx = 0usize;
        let mut pending_stanza = stream.hint_label.clone();
        let mut visited = HashSet::new();

        parse_lyric_tokens(
            &stream.body,
            &vars.lyrics_map,
            &mut bar_idx,
            &mut pending_stanza,
            &mut tokens,
            &mut visited,
        );

        if tokens.iter().all(|t| t.is_skip) {
            continue;
        }

        // Compute per-token beat timestamps before splitting by stanza so mid-stream
        // stanzas (e.g. Verse followed by Chorus inside one `\lyricmode` block) keep
        // accurate melody/chord offsets!
        let has_explicit_durs = tokens.iter().any(|t| t.explicit_dur.is_some());
        let mut token_beats: Vec<Option<u64>> = Vec::with_capacity(tokens.len());
        if has_explicit_durs {
            let mut beat = 0u64;
            let mut last_dur = 1000u64;
            for tok in &tokens {
                token_beats.push(Some(beat));
                let d = tok.explicit_dur.unwrap_or(last_dur);
                last_dur = d;
                beat = beat.saturating_add(d);
            }
        } else if !melody_onsets.is_empty() {
            for idx in 0..tokens.len() {
                token_beats.push(melody_onsets.get(idx).map(|m| m.beat_thousandths));
            }
        } else {
            token_beats.resize(tokens.len(), None);
        }

        // Split tokens into blocks whenever a new `stanza_label` is declared after content.
        struct StanzaSlice {
            label_hint: Option<String>,
            indices: Vec<usize>,
        }
        let mut slices: Vec<StanzaSlice> = Vec::new();
        let mut current = StanzaSlice {
            label_hint: None,
            indices: Vec::new(),
        };

        for (idx, tok) in tokens.iter().enumerate() {
            if let Some(ref lbl) = tok.stanza_label {
                let has_lyrics = current.indices.iter().any(|&i| !tokens[i].is_skip);
                if has_lyrics {
                    slices.push(current);
                    current = StanzaSlice {
                        label_hint: Some(lbl.clone()),
                        indices: Vec::new(),
                    };
                } else if current.label_hint.is_none() || stream.hint_label.as_deref() == current.label_hint.as_deref() {
                    current.label_hint = Some(lbl.clone());
                }
            }
            current.indices.push(idx);
        }
        if current.indices.iter().any(|&i| !tokens[i].is_skip) {
            slices.push(current);
        }

        for slice in slices {
            let chordpro = render_lyric_slice_with_chords(
                &tokens,
                &token_beats,
                &slice.indices,
                chords,
            );
            if chordpro.is_empty() {
                continue;
            }

            let (sec_type, label) = classify_stanza_label(
                slice.label_hint.as_deref(),
                &mut type_counters,
            );

            let dedup_key = (sec_type.clone(), normalize_for_dedup(&chordpro));
            if let Some(existing_id) = seen_by_content.get(&dedup_key) {
                arrangement.push(existing_id.clone());
                continue;
            }

            let id = next_section_id(&sec_type, &mut type_counters);
            seen_by_content.insert(dedup_key, id.clone());
            arrangement.push(id.clone());
            sections.push(Section {
                id,
                section_type: sec_type,
                label,
                chordpro,
            });
        }
    }

    (sections, arrangement)
}

fn parse_lyric_tokens(
    body: &str,
    lyric_vars: &HashMap<String, String>,
    bar_idx: &mut usize,
    pending_stanza: &mut Option<String>,
    tokens: &mut Vec<LyricToken>,
    visited: &mut HashSet<String>,
) {
    let bytes = body.as_bytes();
    let mut i = 0;
    let mut saw_newline = false;

    while i < bytes.len() {
        // Consume whitespace while tracking newlines
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            if bytes[i] == b'\n' {
                saw_newline = true;
            }
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        match bytes[i] {
            b'|' => {
                *bar_idx += 1;
                i += 1;
            }
            b'{' => {
                if let Some((inner, end)) = extract_braced_block(body, i) {
                    parse_lyric_tokens(
                        &inner,
                        lyric_vars,
                        bar_idx,
                        pending_stanza,
                        tokens,
                        visited,
                    );
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'"' => {
                if let Some((quoted, after_q)) = read_quoted_string(body, i) {
                    // Check for optional duration immediately attached after closing quote (`"word"4`)
                    let (dur_opt, next) = read_duration_suffix(body, after_q);
                    let cleaned = quoted.replace('~', " ");
                    let trimmed = cleaned.trim();
                    if !trimmed.is_empty() {
                        tokens.push(LyricToken {
                            text: trimmed.to_owned(),
                            is_skip: false,
                            join_next: false,
                            new_line_before: saw_newline,
                            explicit_dur: dur_opt,
                            bar_idx: *bar_idx,
                            stanza_label: pending_stanza.take(),
                        });
                        saw_newline = false;
                    }
                    i = next;
                } else {
                    i += 1;
                }
            }
            b'\\' => {
                let cmd_end = skip_command_name(body, i);
                let cmd = &body[i..cmd_end];
                match cmd {
                    "\\set" => {
                        let p1 = skip_ws(body, cmd_end);
                        let (prop, p2) = read_property_name(body, p1);
                        let p3 = skip_ws(body, p2);
                        if p3 < bytes.len() && bytes[p3] == b'=' {
                            let val_pos = skip_ws(body, p3 + 1);
                            let (val_opt, next) = read_lilypond_value(body, val_pos);
                            let prop_leaf = prop.rsplit('.').next().unwrap_or(prop);
                            if prop_leaf.eq_ignore_ascii_case("stanza")
                                || prop_leaf.eq_ignore_ascii_case("vocalName")
                                || prop_leaf.eq_ignore_ascii_case("shortVocalName")
                            {
                                if let Some(val) = val_opt {
                                    let cleaned = val.trim();
                                    if !cleaned.is_empty() {
                                        *pending_stanza = Some(cleaned.to_owned());
                                    }
                                }
                            }
                            i = next;
                        } else {
                            i = p3;
                        }
                    }
                    "\\override" => {
                        i = skip_assignment_statement(body, cmd_end);
                    }
                    "\\revert" | "\\unset" => {
                        let p = skip_ws(body, cmd_end);
                        let (_, next) = read_property_name(body, p);
                        i = next;
                    }
                    "\\once" | "\\lyricmode" | "\\lyrics" | "\\alternative" => {
                        i = cmd_end;
                    }
                    "\\skip" => {
                        let p = skip_ws(body, cmd_end);
                        let (dur_tok, next) = read_word_token(body, p);
                        let dur = parse_lilypond_duration(dur_tok);
                        tokens.push(LyricToken {
                            text: String::new(),
                            is_skip: true,
                            join_next: false,
                            new_line_before: false,
                            explicit_dur: dur,
                            bar_idx: *bar_idx,
                            stanza_label: None,
                        });
                        i = next;
                    }
                    "\\repeat" => {
                        let p1 = skip_ws(body, cmd_end);
                        let (rep_kind, p2) = read_ident_token(body, p1);
                        let p3 = skip_ws(body, p2);
                        let (count_tok, p4) = read_word_token(body, p3);
                        let count = count_tok.parse::<usize>().unwrap_or(1).clamp(1, 32);
                        let p5 = skip_ws(body, p4);
                        if let Some((inner, end)) = extract_braced_block(body, p5) {
                            let times = if rep_kind == "unfold" { count } else { 1 };
                            for _ in 0..times {
                                parse_lyric_tokens(
                                    &inner,
                                    lyric_vars,
                                    bar_idx,
                                    pending_stanza,
                                    tokens,
                                    visited,
                                );
                            }
                            i = end;
                        } else {
                            i = p5;
                        }
                    }
                    "\\markup" => {
                        let (val_opt, next) = read_lilypond_value(body, i);
                        if let Some(val) = val_opt {
                            let trimmed = val.trim();
                            if !trimmed.is_empty() {
                                tokens.push(LyricToken {
                                    text: trimmed.to_owned(),
                                    is_skip: false,
                                    join_next: false,
                                    new_line_before: saw_newline,
                                    explicit_dur: None,
                                    bar_idx: *bar_idx,
                                    stanza_label: pending_stanza.take(),
                                });
                                saw_newline = false;
                            }
                        }
                        i = next;
                    }
                    _ => {
                        let var_name = &cmd[1..];
                        if let Some(var_body) = lyric_vars.get(var_name) {
                            if visited.insert(var_name.to_owned()) {
                                // Only hint section label from variable name if we don't already have an explicit stanza
                                if pending_stanza.is_none() {
                                    *pending_stanza = Some(var_name.to_owned());
                                }
                                parse_lyric_tokens(
                                    var_body,
                                    lyric_vars,
                                    bar_idx,
                                    pending_stanza,
                                    tokens,
                                    visited,
                                );
                                visited.remove(var_name);
                            }
                        }
                        i = cmd_end;
                    }
                }
            }
            _ => {
                // Read a bare lyric token
                let start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'{' | b'}' | b'|' | b'\\' | b'"')
                {
                    i += 1;
                }
                let tok = &body[start..i];
                if tok == "--" {
                    if let Some(prev) = tokens.iter_mut().rev().find(|t| !t.is_skip) {
                        prev.join_next = true;
                    }
                } else if tok == "__" {
                    // Melisma extender: ignore cleanly
                } else if tok == "_" {
                    tokens.push(LyricToken {
                        text: String::new(),
                        is_skip: true,
                        join_next: false,
                        new_line_before: false,
                        explicit_dur: None,
                        bar_idx: *bar_idx,
                        stanza_label: None,
                    });
                } else {
                    let (word, dur_opt) = split_lyric_word_and_duration(tok);
                    let cleaned = word.replace('~', " ");
                    let trimmed = cleaned.trim();
                    if !trimmed.is_empty() {
                        tokens.push(LyricToken {
                            text: trimmed.to_owned(),
                            is_skip: false,
                            join_next: false,
                            new_line_before: saw_newline,
                            explicit_dur: dur_opt,
                            bar_idx: *bar_idx,
                            stanza_label: pending_stanza.take(),
                        });
                        saw_newline = false;
                    }
                }
            }
        }
    }
}

/// Splits an optional LilyPond duration attached to the end of an unquoted lyric syllable
/// (e.g. `star4`, `grace2.`, `light8*2`). Preserves trailing punctuation like `word,` or `word.`.
fn split_lyric_word_and_duration(tok: &str) -> (&str, Option<u64>) {
    let bytes = tok.as_bytes();
    // Find the start of a trailing duration suffix (digits + optional dots + optional `*N(/M)`).
    let mut j = bytes.len();

    // Peel optional `*N(/M)`
    if let Some(star_pos) = tok.rfind('*') {
        let after_star = &tok[star_pos + 1..];
        if !after_star.is_empty()
            && after_star
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'/')
        {
            j = star_pos;
        }
    }
    // Peel optional dots `.`
    while j > 0 && bytes[j - 1] == b'.' {
        j -= 1;
    }
    // Peel digits
    let digits_end = j;
    while j > 0 && bytes[j - 1].is_ascii_digit() {
        j -= 1;
    }

    if j > 0 && j < digits_end {
        let dur_candidate = &tok[j..];
        let base_num = &tok[j..digits_end];
        if matches!(base_num, "1" | "2" | "4" | "8" | "16" | "32" | "64" | "128") {
            if let Some(dur) = parse_lilypond_duration(dur_candidate) {
                return (&tok[..j], Some(dur));
            }
        }
    }

    (tok, None)
}

fn render_lyric_slice_with_chords(
    tokens: &[LyricToken],
    token_beats: &[Option<u64>],
    slice_indices: &[usize],
    chords: &[ChordEvent],
) -> String {
    let lyric_indices: Vec<usize> = slice_indices
        .iter()
        .copied()
        .filter(|&idx| !tokens[idx].is_skip)
        .collect();
    if lyric_indices.is_empty() {
        return String::new();
    }

    // Decide whether we can align chords by beat timestamp or by bar index.
    let use_beats = !chords.is_empty()
        && lyric_indices
            .iter()
            .any(|&idx| token_beats.get(idx).and_then(|b| *b).is_some());
    let max_lyric_bar = lyric_indices
        .iter()
        .map(|&idx| tokens[idx].bar_idx)
        .max()
        .unwrap_or(0);
    let max_chord_bar = chords.iter().map(|c| c.bar_idx).max().unwrap_or(0);
    let use_bars = !use_beats && !chords.is_empty() && max_lyric_bar > 0 && max_chord_bar > 0;

    let min_beat = lyric_indices
        .iter()
        .filter_map(|&idx| token_beats.get(idx).and_then(|b| *b))
        .min()
        .unwrap_or(0);
    let max_beat = lyric_indices
        .iter()
        .filter_map(|&idx| token_beats.get(idx).and_then(|b| *b))
        .max()
        .unwrap_or(u64::MAX);

    let slice_chords: Vec<&ChordEvent> = if use_beats {
        chords
            .iter()
            .filter(|c| c.beat_thousandths >= min_beat && c.beat_thousandths <= max_beat)
            .collect()
    } else if use_bars {
        let min_bar = lyric_indices
            .iter()
            .map(|&idx| tokens[idx].bar_idx)
            .min()
            .unwrap_or(0);
        chords
            .iter()
            .filter(|c| c.bar_idx >= min_bar && c.bar_idx <= max_lyric_bar)
            .collect()
    } else {
        Vec::new()
    };

    let has_source_newlines = lyric_indices
        .iter()
        .skip(1)
        .any(|&idx| tokens[idx].new_line_before);

    let mut out = String::new();
    let mut chord_idx = 0usize;
    let mut last_chord: Option<&str> = None;
    let mut line_start_bar = tokens[lyric_indices[0]].bar_idx;

    for (pos_in_slice, &tok_idx) in lyric_indices.iter().enumerate() {
        let tok = &tokens[tok_idx];

        let should_break = if pos_in_slice == 0 {
            false
        } else if has_source_newlines {
            tok.new_line_before
        } else if max_lyric_bar > 0 {
            tok.bar_idx >= line_start_bar + 4
        } else {
            false
        };

        if should_break {
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            line_start_bar = tok.bar_idx;
        }

        // Emit chords due at or before this syllable
        if use_beats {
            if let Some(syl_beat) = token_beats.get(tok_idx).and_then(|b| *b) {
                while chord_idx < slice_chords.len()
                    && slice_chords[chord_idx].beat_thousandths <= syl_beat
                {
                    let c = slice_chords[chord_idx].chord.as_str();
                    if last_chord != Some(c) {
                        out.push('[');
                        out.push_str(c);
                        out.push(']');
                        last_chord = Some(c);
                    }
                    chord_idx += 1;
                }
            }
        } else if use_bars {
            while chord_idx < slice_chords.len()
                && slice_chords[chord_idx].bar_idx <= tok.bar_idx
            {
                let c = slice_chords[chord_idx].chord.as_str();
                if last_chord != Some(c) {
                    out.push('[');
                    out.push_str(c);
                    out.push(']');
                    last_chord = Some(c);
                }
                chord_idx += 1;
            }
        }

        out.push_str(&tok.text);
        if !tok.join_next {
            out.push(' ');
        }
    }

    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses a LilyPond duration string like `4`, `2.`, `8..`, `1*2`, `4*3/2` into
/// thousandths of a quarter note (`4` -> `1000`, `2` -> `2000`, `1` -> `4000`, `8` -> `500`).
fn parse_lilypond_duration(raw: &str) -> Option<u64> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let denom: u64 = raw[..i].parse().ok()?;
    if denom == 0 || denom > 256 {
        return None;
    }
    let mut dur = 4000u64 / denom;
    if dur == 0 {
        dur = 1;
    }

    // Dots
    let mut dot_add = dur / 2;
    while i < bytes.len() && bytes[i] == b'.' {
        dur = dur.saturating_add(dot_add);
        dot_add /= 2;
        i += 1;
    }

    // Optional multiplier `*N` or `*N/M`
    if i < bytes.len() && bytes[i] == b'*' {
        let rest = &raw[i + 1..];
        if let Some((n_str, m_str)) = rest.split_once('/') {
            if let (Ok(n), Ok(m)) = (n_str.parse::<u64>(), m_str.parse::<u64>()) {
                if m > 0 {
                    dur = (dur.saturating_mul(n)) / m;
                }
            }
        } else if let Ok(n) = rest.parse::<u64>() {
            dur = dur.saturating_mul(n);
        }
    }

    Some(dur)
}

/// Parses a LilyPond pitch name in the active [`PitchLanguage`] into an international
/// ChordPro root note (`C`, `C#`, `Db`, ..., `Bb`, `B`).
fn parse_pitch_name(raw: &str, lang: PitchLanguage) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }

    match lang {
        PitchLanguage::Deutsch => match s.as_str() {
            "c" => Some("C".to_owned()),
            "cis" => Some("C#".to_owned()),
            "cisis" | "ciss" => Some("C##".to_owned()),
            "ces" => Some("Cb".to_owned()),
            "ceses" => Some("Cbb".to_owned()),
            "d" => Some("D".to_owned()),
            "dis" => Some("D#".to_owned()),
            "disis" => Some("D##".to_owned()),
            "des" => Some("Db".to_owned()),
            "deses" => Some("Dbb".to_owned()),
            "e" => Some("E".to_owned()),
            "eis" => Some("E#".to_owned()),
            "es" | "ees" => Some("Eb".to_owned()),
            "eses" => Some("Ebb".to_owned()),
            "f" => Some("F".to_owned()),
            "fis" => Some("F#".to_owned()),
            "fisis" => Some("F##".to_owned()),
            "fes" => Some("Fb".to_owned()),
            "g" => Some("G".to_owned()),
            "gis" => Some("G#".to_owned()),
            "gisis" => Some("G##".to_owned()),
            "ges" => Some("Gb".to_owned()),
            "geses" => Some("Gbb".to_owned()),
            "a" => Some("A".to_owned()),
            "ais" => Some("A#".to_owned()),
            "aisis" => Some("A##".to_owned()),
            "as" | "aes" => Some("Ab".to_owned()),
            "asas" | "ases" => Some("Abb".to_owned()),
            "h" => Some("B".to_owned()),
            "his" => Some("B#".to_owned()),
            "b" | "hes" | "bes" => Some("Bb".to_owned()),
            "heses" | "beses" => Some("Bbb".to_owned()),
            _ => None,
        },
        PitchLanguage::English => match s.as_str() {
            "c" => Some("C".to_owned()),
            "cs" | "c-sharp" | "csharp" => Some("C#".to_owned()),
            "cf" | "c-flat" | "cflat" => Some("Cb".to_owned()),
            "d" => Some("D".to_owned()),
            "ds" | "d-sharp" | "dsharp" => Some("D#".to_owned()),
            "df" | "d-flat" | "dflat" => Some("Db".to_owned()),
            "e" => Some("E".to_owned()),
            "es" | "e-sharp" | "esharp" => Some("E#".to_owned()),
            "ef" | "e-flat" | "eflat" => Some("Eb".to_owned()),
            "f" => Some("F".to_owned()),
            "fs" | "f-sharp" | "fsharp" => Some("F#".to_owned()),
            "ff" | "f-flat" | "fflat" => Some("Fb".to_owned()),
            "g" => Some("G".to_owned()),
            "gs" | "g-sharp" | "gsharp" => Some("G#".to_owned()),
            "gf" | "g-flat" | "gflat" => Some("Gb".to_owned()),
            "a" => Some("A".to_owned()),
            "as" | "a-sharp" | "asharp" => Some("A#".to_owned()),
            "af" | "a-flat" | "aflat" => Some("Ab".to_owned()),
            "b" => Some("B".to_owned()),
            "bs" | "b-sharp" | "bsharp" => Some("B#".to_owned()),
            "bf" | "b-flat" | "bflat" => Some("Bb".to_owned()),
            _ => None,
        },
        PitchLanguage::Romance => match s.as_str() {
            "do" | "ut" => Some("C".to_owned()),
            "dod" | "dos" => Some("C#".to_owned()),
            "dob" => Some("Cb".to_owned()),
            "re" => Some("D".to_owned()),
            "red" | "res" => Some("D#".to_owned()),
            "reb" => Some("Db".to_owned()),
            "mi" => Some("E".to_owned()),
            "mid" | "mis" => Some("E#".to_owned()),
            "mib" => Some("Eb".to_owned()),
            "fa" => Some("F".to_owned()),
            "fad" | "fas" => Some("F#".to_owned()),
            "fab" => Some("Fb".to_owned()),
            "sol" => Some("G".to_owned()),
            "sold" | "sols" => Some("G#".to_owned()),
            "solb" => Some("Gb".to_owned()),
            "la" => Some("A".to_owned()),
            "lad" | "las" => Some("A#".to_owned()),
            "lab" => Some("Ab".to_owned()),
            "si" => Some("B".to_owned()),
            "sid" | "sis" => Some("B#".to_owned()),
            "sib" => Some("Bb".to_owned()),
            _ => None,
        },
        PitchLanguage::Nederlands => match s.as_str() {
            "c" => Some("C".to_owned()),
            "cis" => Some("C#".to_owned()),
            "cisis" => Some("C##".to_owned()),
            "ces" => Some("Cb".to_owned()),
            "ceses" => Some("Cbb".to_owned()),
            "d" => Some("D".to_owned()),
            "dis" => Some("D#".to_owned()),
            "disis" => Some("D##".to_owned()),
            "des" => Some("Db".to_owned()),
            "deses" => Some("Dbb".to_owned()),
            "e" => Some("E".to_owned()),
            "eis" => Some("E#".to_owned()),
            "es" | "ees" => Some("Eb".to_owned()),
            "eses" | "eeses" => Some("Ebb".to_owned()),
            "f" => Some("F".to_owned()),
            "fis" => Some("F#".to_owned()),
            "fisis" => Some("F##".to_owned()),
            "fes" => Some("Fb".to_owned()),
            "g" => Some("G".to_owned()),
            "gis" => Some("G#".to_owned()),
            "gisis" => Some("G##".to_owned()),
            "ges" => Some("Gb".to_owned()),
            "geses" => Some("Gbb".to_owned()),
            "a" => Some("A".to_owned()),
            "ais" => Some("A#".to_owned()),
            "aisis" => Some("A##".to_owned()),
            "as" | "aes" => Some("Ab".to_owned()),
            "ases" | "aeses" => Some("Abb".to_owned()),
            "b" => Some("B".to_owned()),
            "bis" => Some("B#".to_owned()),
            "bes" => Some("Bb".to_owned()),
            "beses" => Some("Bbb".to_owned()),
            _ => None,
        },
    }
}

fn classify_stanza_label(
    raw_hint: Option<&str>,
    counters: &mut BTreeMap<String, usize>,
) -> (String, String) {
    let Some(raw) = raw_hint.map(str::trim).filter(|s| !s.is_empty()) else {
        let next_v = counters.get("v").copied().unwrap_or(0) + 1;
        return ("verse".to_owned(), format!("Verse {next_v}"));
    };

    // Numeric stanza like `"1."`, `"2."`, `"3:"` -> Verse N
    let numeric = raw.trim_end_matches(['.', ':', ')']).trim();
    if !numeric.is_empty() && numeric.chars().all(|c| c.is_ascii_digit()) {
        return ("verse".to_owned(), format!("Verse {numeric}"));
    }

    // Normalize camelCase / underscore / hyphen variable names (e.g. `verseOne`, `chorusLyrics`)
    let lower = raw.to_ascii_lowercase();
    if lower.contains("prechorus") || lower.contains("pre-chorus") || lower.contains("pre_chorus") {
        return ("pre_chorus".to_owned(), "Pre-Chorus".to_owned());
    }
    if lower.contains("postchorus") || lower.contains("post-chorus") || lower.contains("post_chorus")
    {
        return ("post_chorus".to_owned(), "Post-Chorus".to_owned());
    }
    if lower.contains("chorus") {
        return ("chorus".to_owned(), "Chorus".to_owned());
    }
    if lower.contains("refrain") || lower == "ref." || lower == "ref" {
        return ("refrain".to_owned(), "Refrain".to_owned());
    }
    if lower.contains("bridge") || lower.contains("brücke") || lower.contains("bruecke") {
        return ("bridge".to_owned(), "Bridge".to_owned());
    }
    if lower.contains("intro") {
        return ("intro".to_owned(), "Intro".to_owned());
    }
    if lower.contains("outro") {
        return ("outro".to_owned(), "Outro".to_owned());
    }
    if lower.contains("coda") {
        return ("coda".to_owned(), "Coda".to_owned());
    }
    if lower.contains("tag") {
        return ("tag".to_owned(), "Tag".to_owned());
    }
    if lower.contains("ending") {
        return ("ending".to_owned(), "Ending".to_owned());
    }
    if lower.contains("verse") || lower.contains("strophe") {
        let next_v = counters.get("v").copied().unwrap_or(0) + 1;
        // Extract trailing digits or English/German number words if present
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        let num = if !digits.is_empty() {
            digits
        } else if lower.ends_with("one") || lower.ends_with("eins") {
            "1".to_owned()
        } else if lower.ends_with("two") || lower.ends_with("zwei") {
            "2".to_owned()
        } else if lower.ends_with("three") || lower.ends_with("drei") {
            "3".to_owned()
        } else if lower.ends_with("four") || lower.ends_with("vier") {
            "4".to_owned()
        } else if lower.ends_with("five") || lower.ends_with("fuenf") {
            "5".to_owned()
        } else {
            next_v.to_string()
        };
        return ("verse".to_owned(), format!("Verse {num}"));
    }

    // Generic custom label (e.g. `"Solo"`, `"Alle"`, `"Kantor"`)
    let cleaned = raw.trim_end_matches([':', '.']).trim();
    let label = if cleaned.is_empty() {
        let next_v = counters.get("v").copied().unwrap_or(0) + 1;
        format!("Verse {next_v}")
    } else {
        cleaned.to_owned()
    };
    ("verse".to_owned(), label)
}

fn next_section_id(section_type: &str, counters: &mut BTreeMap<String, usize>) -> String {
    let prefix = match section_type {
        "verse" => "v",
        "chorus" => "c",
        "refrain" => "r",
        "pre_chorus" => "p",
        "post_chorus" => "pc",
        "bridge" => "b",
        "intro" => "i",
        "outro" => "o",
        "ending" => "e",
        "coda" => "co",
        "tag" => "t",
        _ => "s",
    };
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    format!("{prefix}{count}")
}

fn normalize_for_dedup(chordpro: &str) -> String {
    chordpro
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase()
}

// --- Low-level LilyPond lexical helpers ---

fn skip_ws(src: &str, mut i: usize) -> usize {
    let bytes = src.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn match_command_at(src: &str, i: usize, cmd: &str) -> Option<usize> {
    let bytes = src.as_bytes();
    let cbytes = cmd.as_bytes();
    if bytes.get(i..)?.starts_with(cbytes) {
        let after = i + cbytes.len();
        if after == bytes.len()
            || (!bytes[after].is_ascii_alphabetic() && bytes[after] != b'-' && bytes[after] != b'_')
        {
            return Some(after);
        }
    }
    None
}

fn skip_command_name(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start;
    if i < bytes.len() && bytes[i] == b'\\' {
        i += 1;
    }
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
    {
        i += 1;
    }
    if i == start + 1 && i < bytes.len() {
        i += 1;
    }
    i
}

fn skip_quoted_string(src: &str, start: usize) -> usize {
    read_quoted_string(src, start)
        .map(|(_, next)| next)
        .unwrap_or(start + 1)
}

fn read_quoted_string(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if start >= bytes.len() || bytes[start] != b'"' {
        return None;
    }
    let mut out = String::new();
    let mut chars = src[start + 1..].char_indices();
    while let Some((off, ch)) = chars.next() {
        match ch {
            '\\' => {
                if let Some((_, esc)) = chars.next() {
                    match esc {
                        'n' => out.push('\n'),
                        't' => out.push(' '),
                        other => out.push(other),
                    }
                }
            }
            '"' => {
                return Some((out, start + 1 + off + 1));
            }
            other => out.push(other),
        }
    }
    Some((out, src.len()))
}

fn skip_scheme_expr(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start;
    if i < bytes.len() && bytes[i] == b'#' {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'\'' {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'(' {
        let mut depth = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'"' => i = skip_quoted_string(src, i),
                b'(' => {
                    depth += 1;
                    i += 1;
                }
                b')' => {
                    depth = depth.saturating_sub(1);
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => i += 1,
            }
        }
        return i;
    }
    if i < bytes.len() && bytes[i] == b'"' {
        return skip_quoted_string(src, i);
    }
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'}' | b')') {
        i += 1;
    }
    i
}

fn skip_assignment_statement(src: &str, start: usize) -> usize {
    let p1 = skip_ws(src, start);
    let (_, p2) = read_property_name(src, p1);
    let p3 = skip_ws(src, p2);
    if p3 < src.len() && src.as_bytes()[p3] == b'=' {
        let val_pos = skip_ws(src, p3 + 1);
        let (_, next) = read_lilypond_value(src, val_pos);
        next
    } else {
        p3
    }
}

fn extract_braced_block(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if start >= bytes.len() || bytes[start] != b'{' {
        return None;
    }
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => i = skip_quoted_string(src, i),
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
                if depth == 0 {
                    return Some((src[start + 1..i - 1].to_owned(), i));
                }
            }
            _ => i += 1,
        }
    }
    None
}

fn extract_angle_block(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if start + 1 >= bytes.len() || bytes[start] != b'<' || bytes[start + 1] != b'<' {
        return None;
    }
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted_string(src, i);
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'<' && bytes[i + 1] == b'<' {
            depth += 1;
            i += 2;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'>' && bytes[i + 1] == b'>' {
            depth = depth.saturating_sub(1);
            i += 2;
            if depth == 0 {
                return Some((src[start + 2..i - 2].to_owned(), i));
            }
            continue;
        }
        i += 1;
    }
    None
}

fn find_all_command_blocks(src: &str, cmd: &str) -> Vec<String> {
    let mut results = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted_string(src, i);
            continue;
        }
        if let Some(after) = match_command_at(src, i, cmd) {
            let p = skip_ws(src, after);
            if let Some((body, end)) = extract_braced_block(src, p) {
                results.push(body);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    results
}

fn read_ident_token(src: &str, start: usize) -> (&str, usize) {
    let bytes = src.as_bytes();
    let mut i = start;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
    {
        i += 1;
    }
    (&src[start..i], i)
}

fn read_property_name(src: &str, start: usize) -> (&str, usize) {
    let bytes = src.as_bytes();
    let mut i = start;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric()
            || matches!(bytes[i], b'.' | b'-' | b'_' | b'#' | b'\''))
    {
        i += 1;
    }
    (&src[start..i], i)
}

fn read_word_token(src: &str, start: usize) -> (&str, usize) {
    let bytes = src.as_bytes();
    let mut i = start;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'{' | b'}') {
        i += 1;
    }
    (&src[start..i], i)
}

fn read_duration_suffix(src: &str, start: usize) -> (Option<u64>, usize) {
    let bytes = src.as_bytes();
    let mut i = start;
    if i >= bytes.len() || !bytes[i].is_ascii_digit() {
        return (None, start);
    }
    while i < bytes.len()
        && (bytes[i].is_ascii_digit() || matches!(bytes[i], b'.' | b'*' | b'/'))
    {
        i += 1;
    }
    (parse_lilypond_duration(&src[start..i]), i)
}

fn push_credit(credits: &mut Vec<Credit>, role: &str, name: &str) {
    let cleaned = name.trim();
    if cleaned.is_empty() {
        return;
    }
    if !credits
        .iter()
        .any(|c| c.role.eq_ignore_ascii_case(role) && c.name.eq_ignore_ascii_case(cleaned))
    {
        credits.push(Credit {
            role: role.to_owned(),
            name: cleaned.to_owned(),
            language: None,
        });
    }
}

fn strip_leading_copyright_symbol(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('©')
        .trim_start_matches("(c)")
        .trim_start_matches("(C)")
        .trim()
        .to_owned()
}

fn fallback_title_from_filename(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = name
        .rsplit_once('.')
        .filter(|(base, ext)| !base.is_empty() && ext.len() <= 10)
        .map(|(base, _)| base)
        .unwrap_or(name);
    let cleaned = stem.replace('_', " ").trim().to_owned();
    if cleaned.is_empty() {
        "Untitled Song".to_owned()
    } else {
        cleaned
    }
}

fn detect_language(sample: &str) -> String {
    let lower = sample.to_ascii_lowercase();
    let has_german_chars = sample.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü']);
    let mut de_hits = if has_german_chars { 3usize } else { 0 };
    let mut en_hits = 0usize;

    for word in lower.split(|c: char| !c.is_alphabetic()) {
        match word {
            "und" | "der" | "die" | "das" | "ich" | "wir" | "nicht" | "dein" | "deine"
            | "mein" | "meine" | "herr" | "gott" | "lob" | "preist" | "ewigkeit" | "ruhe"
            | "licht" | "abend" => {
                de_hits += 1;
            }
            "the" | "and" | "you" | "your" | "with" | "this" | "that" | "from" | "grace"
            | "lord" | "praise" | "sing" | "heart" | "soul" | "glory" | "light" => {
                en_hits += 1;
            }
            _ => {}
        }
    }

    if de_hits > en_hits && de_hits >= 2 {
        "de".to_owned()
    } else {
        "en".to_owned()
    }
}

fn decode_utf8_or_cp1252(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }
    const CP1252_EXTRA: [char; 32] = [
        '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}',
        '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x80..=0x9F).contains(&b) {
            out.push(CP1252_EXTRA[(b - 0x80) as usize]);
        } else {
            out.push(b as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_lilypond_score_with_variables_chords_melody_alignment_and_multiple_stanzas() {
        let ly = r#"
\version "2.24.0"

%{ Synthetic test fixture for LilyPond import %}
\header {
  title = "Harbor Morning"
  subtitle = \markup { \italic "Synthetic Lead Sheet" }
  composer = "Nora Example"
  poet = "Lukas Test"
  copyright = "© 2026 Demo Engraving"
  tagline = ##f
}

harmonies = \chordmode {
  g2 d2/fis | e1:m7 | c1:maj7
}

melody = \relative c' {
  \key g \major
  \time 4/4
  \tempo "Moderato" 4 = 104
  g4 a b2 | d4 c b2 | c2 e2
}

verseOne = \lyricmode {
  \set stanza = "1."
  Mor -- ning light
  wakes the bay
  sing a -- loud
}

verseTwo = \lyricmode {
  \set stanza = "2."
  Ev -- ening wind __
  calms the sea
  rest in peace
}

\score {
  <<
    \new ChordNames \harmonies
    \new Voice = "mel" { \melody }
    \new Lyrics \lyricsto "mel" \verseOne
    \new Lyrics \lyricsto "mel" \verseTwo
  >>
}
"#;

        let songs = import_bytes(ly.as_bytes(), "harbor_morning.ly").expect("parse LilyPond");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Harbor Morning");
        assert_eq!(song.languages["en"].subtitle, "Synthetic Lead Sheet");
        assert_eq!(song.musical.original_key, "G");
        assert_eq!(song.musical.time_signature, "4/4");
        assert_eq!(song.musical.bpm, "104");
        assert_eq!(song.metadata.copyright, "2026 Demo Engraving");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "composer" && c.name == "Nora Example"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "lyricist" && c.name == "Lukas Test"));

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].label, "Verse 1");
        assert_eq!(
            sections[0].chordpro,
            "[G]Morning [D/F#]light\n[Em7]wakes the bay\n[Cmaj7]sing aloud"
        );
        assert_eq!(sections[1].label, "Verse 2");
        assert_eq!(
            sections[1].chordpro,
            "[G]Evening [D/F#]wind\n[Em7]calms the sea\n[Cmaj7]rest in peace"
        );
    }

    #[test]
    fn supports_german_pitch_language_inline_addlyrics_and_stanza_splitting() {
        let ly = r#"
\version "2.22.0"
\language "deutsch"

\header {
  title = "Abendruhe"
}

\score {
  <<
    \chords { h1:m | b2 f2 }
    \relative c' {
      \key h \minor
      \time 3/4
      \tempo 4 = 80
      h4 d fis2 | b,2 f'2
    }
    \addlyrics {
      \set stanza = "1."
      Ru -- he kommt
      \set stanza = "Refrain"
      Lob und Licht
    }
  >>
}
"#;

        let songs = import_bytes(ly.as_bytes(), "abendruhe.ly").expect("parse German LilyPond");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.musical.original_key, "Bm");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(song.musical.bpm, "80");

        let sections = &song.languages["de"].sections;
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].section_type, "verse");
        assert_eq!(sections[0].chordpro, "[Bm]Ruhe kommt");
        assert_eq!(sections[1].section_type, "refrain");
        assert_eq!(sections[1].chordpro, "[Bb]Lob [F]und Licht");
    }

    #[test]
    fn rejects_non_lilypond_and_instrumental_files() {
        assert!(matches!(
            import_bytes(b"<song><title>XML</title></song>", "song.xml"),
            Err(LilyPondError::NotLilyPond)
        ));
        assert!(matches!(
            import_bytes(b"Just plain text without commands", "plain.txt"),
            Err(LilyPondError::NotLilyPond)
        ));

        let instrumental = r#"\version "2.24.0" \score { \relative c' { c4 d e f } }"#;
        assert!(matches!(
            import_bytes(instrumental.as_bytes(), "etude.ly"),
            Err(LilyPondError::NoLyricsFound)
        ));
    }
}
