//! Pure-Rust **UltraStar Deluxe / Karedi (`.txt`)** karaoke song importer.
//!
//! Supports UltraStar Format v1.0 / v1.1 / v1.2 / v2.0 (as created by Karedi, YASS,
//! UltraStar Creator, UltraSinger, and USDB):
//! - Case-insensitive `#HEADER:VALUE` tags (`#TITLE`, `#ARTIST`, `#CREATOR`/`#AUTHOR`,
//!   `#GENRE`, `#EDITION`, `#TAGS`, `#YEAR`, `#LANGUAGE`, `#BPM` with `.` or `,`,
//!   `#GAP`, `#RELATIVE:YES`, `#COMMENT`, `#P1`/`#P2` or `#DUETSINGERP1`/`#DUETSINGERP2`).
//! - All official note types: `:` (normal), `*` (golden), `F` (freestyle), `R` (rap),
//!   `G` (golden rap), plus `-` line breaks and `E` end-of-file marker.
//! - Preserves UltraStar's significant leading/trailing syllable whitespace (both trailing-space
//!   and Karedi/YASS leading-space conventions) and strips `~` melisma continuation markers.
//! - Supports `#RELATIVE:YES` timing, multi-singer duets (`P1`, `P2`, …) merged chronologically
//!   with unison line deduplication, timing-gap stanza splitting (≥ 5 s), and automatic Chorus
//!   deduplication into `default_arrangement`.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

/// Silence gap threshold (in ms) between consecutive lyric lines to start a new stanza.
const STANZA_GAP_MS: u64 = 5_000;

/// Errors returned when importing an UltraStar Deluxe / Karedi `.txt` file.
#[derive(Debug)]
pub enum UltraStarError {
    NotUltraStar,
    EmptyLyrics,
}

impl fmt::Display for UltraStarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUltraStar => {
                write!(f, "Input is not a valid UltraStar Deluxe / Karedi (.txt) file")
            }
            Self::EmptyLyrics => {
                write!(f, "UltraStar file contains no readable lyric syllables")
            }
        }
    }
}

impl std::error::Error for UltraStarError {}

#[derive(Debug, Clone)]
struct TimedLyricLine {
    player: u8,
    start_beat: i64,
    end_beat: i64,
    text: String,
}

/// Imports an UltraStar Deluxe / Karedi `.txt` file from raw bytes into a ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, UltraStarError> {
    if bytes.is_empty() || bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"MThd") {
        return Err(UltraStarError::NotUltraStar);
    }

    let raw = decode_utf8_or_cp1252(bytes);
    let song = parse_ultrastar(&raw, filename)?;
    Ok(vec![song])
}

/// Parses an UltraStar Deluxe / Karedi `.txt` string into a ProjectorCraft [`Song`].
pub fn parse_ultrastar(raw: &str, filename: &str) -> Result<Song, UltraStarError> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_start = normalized.trim_start();
    if trimmed_start.is_empty()
        || trimmed_start.starts_with("<?xml")
        || trimmed_start.starts_with("<song")
        || trimmed_start.starts_with("{\\rtf")
        || trimmed_start.starts_with("{\"")
    {
        return Err(UltraStarError::NotUltraStar);
    }

    let mut title = String::new();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut notes_parts: Vec<String> = Vec::new();
    let mut explicit_language: Option<String> = None;
    let mut raw_bpm: Option<f64> = None;
    let mut gap_ms: f64 = 0.0;
    let mut relative_mode = false;
    let mut header_count = 0usize;

    let mut current_player: u8 = 1;
    let mut beat_offset: i64 = 0;
    let mut saw_note_count = 0usize;

    let mut current_text = String::new();
    let mut current_start_beat: Option<i64> = None;
    let mut current_end_beat: i64 = 0;
    let mut lines: Vec<TimedLyricLine> = Vec::new();

    let flush_line = |lines: &mut Vec<TimedLyricLine>,
                      player: u8,
                      text: &mut String,
                      start: &mut Option<i64>,
                      end: &mut i64| {
        let cleaned = collapse_spaces(text);
        if !cleaned.is_empty() {
            if let Some(sb) = *start {
                lines.push(TimedLyricLine {
                    player,
                    start_beat: sb,
                    end_beat: (*end).max(sb),
                    text: cleaned,
                });
            }
        }
        text.clear();
        *start = None;
        *end = 0;
    };

    for raw_line in normalized.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // 1. Header tags (`#KEY:VALUE`)
        if let Some(rest) = trimmed.strip_prefix('#') {
            if let Some((raw_key, raw_val)) = rest.split_once(':') {
                let key = raw_key.trim().to_ascii_uppercase();
                let val = raw_val.trim();
                header_count += 1;

                match key.as_str() {
                    "TITLE" => {
                        if !val.is_empty() {
                            title = val.to_owned();
                        }
                    }
                    "ARTIST" => {
                        for name in val.split([';', '\n']) {
                            push_credit(&mut metadata.credits, "artist", name);
                        }
                    }
                    "CREATOR" | "AUTHOR" => {
                        if !val.is_empty() {
                            push_credit(&mut metadata.credits, "author", val);
                        }
                    }
                    "GENRE" => {
                        for g in val.split([',', ';', '/']) {
                            let cleaned = g.trim();
                            if !cleaned.is_empty()
                                && !metadata
                                    .genres
                                    .iter()
                                    .any(|e| e.eq_ignore_ascii_case(cleaned))
                            {
                                metadata.genres.push(cleaned.to_owned());
                            }
                        }
                    }
                    "EDITION" => {
                        let cleaned = val.trim();
                        if !cleaned.is_empty()
                            && !metadata
                                .categories
                                .iter()
                                .any(|c| c.eq_ignore_ascii_case(cleaned))
                        {
                            metadata.categories.push(cleaned.to_owned());
                        }
                    }
                    "TAGS" => {
                        for t in val.split([',', ';']) {
                            let cleaned = t.trim();
                            if !cleaned.is_empty()
                                && !metadata
                                    .tags
                                    .iter()
                                    .any(|e| e.eq_ignore_ascii_case(cleaned))
                            {
                                metadata.tags.push(cleaned.to_owned());
                            }
                        }
                    }
                    "YEAR" => {
                        let digits: String = val.chars().take_while(|c| c.is_ascii_digit()).collect();
                        if digits.len() == 4 {
                            metadata.year = digits;
                        }
                    }
                    "LANGUAGE" => {
                        if explicit_language.is_none() {
                            explicit_language = parse_ultrastar_language(val);
                        }
                    }
                    "BPM" => {
                        let normalized_num = val.replace(',', ".");
                        if let Ok(b) = normalized_num.parse::<f64>() {
                            if b > 0.0 && b.is_finite() {
                                raw_bpm = Some(b);
                            }
                        }
                    }
                    "GAP" => {
                        let normalized_num = val.replace(',', ".");
                        if let Ok(g) = normalized_num.parse::<f64>() {
                            if g >= 0.0 && g.is_finite() {
                                gap_ms = g;
                            }
                        }
                    }
                    "RELATIVE" => {
                        relative_mode = val.eq_ignore_ascii_case("yes")
                            || val.eq_ignore_ascii_case("true")
                            || val == "1";
                    }
                    "COMMENT" => {
                        if !val.is_empty() {
                            notes_parts.push(val.to_owned());
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }

        // 2. End-of-song marker (`E`)
        if trimmed == "E" {
            flush_line(
                &mut lines,
                current_player,
                &mut current_text,
                &mut current_start_beat,
                &mut current_end_beat,
            );
            break;
        }

        // 3. Duet player switch (`P1`, `P2`, `P 1`, `P 2`, …)
        if let Some(player_num) = parse_player_switch(trimmed) {
            flush_line(
                &mut lines,
                current_player,
                &mut current_text,
                &mut current_start_beat,
                &mut current_end_beat,
            );
            current_player = player_num;
            beat_offset = 0;
            continue;
        }

        // 4. Line break (`- <beat>` or `- <beat1> <beat2>`)
        if let Some(after_dash) = raw_line.trim_start().strip_prefix('-') {
            if after_dash.is_empty() || after_dash.starts_with(char::is_whitespace) {
                let mut nums = after_dash.split_whitespace();
                let first_beat = nums.next().and_then(|s| s.parse::<i64>().ok());
                let second_beat = nums.next().and_then(|s| s.parse::<i64>().ok());
                if first_beat.is_some() || after_dash.trim().is_empty() {
                    flush_line(
                        &mut lines,
                        current_player,
                        &mut current_text,
                        &mut current_start_beat,
                        &mut current_end_beat,
                    );
                    if relative_mode {
                        if let Some(rel_shift) = second_beat.or(first_beat) {
                            beat_offset = beat_offset.saturating_add(rel_shift);
                        }
                    }
                    continue;
                }
            }
        }

        // 5. Note line: `<Type> <StartBeat> <Duration> <Pitch> <Syllable>`
        if let Some((start_rel, duration, syllable)) = parse_note_line(raw_line) {
            saw_note_count += 1;
            let abs_start = if relative_mode {
                beat_offset.saturating_add(start_rel)
            } else {
                start_rel
            };
            let abs_end = abs_start.saturating_add(duration.max(0));

            if current_start_beat.is_none() {
                current_start_beat = Some(abs_start);
            }
            if abs_end > current_end_beat {
                current_end_beat = abs_end;
            }

            append_ultrastar_syllable(&mut current_text, syllable);
        }
    }

    flush_line(
        &mut lines,
        current_player,
        &mut current_text,
        &mut current_start_beat,
        &mut current_end_beat,
    );

    if saw_note_count == 0 || (header_count == 0 && saw_note_count < 2) {
        return Err(UltraStarError::NotUltraStar);
    }

    if lines.is_empty() {
        return Err(UltraStarError::EmptyLyrics);
    }

    // Sort chronologically (crucial for P1/P2 duets which are stored sequentially in UltraStar files).
    lines.sort_by_key(|l| (l.start_beat, l.player));

    // Deduplicate simultaneous unison duet lines (same normalized text overlapping in time across P1/P2).
    let merged_lines = merge_unison_duet_lines(lines);

    // Compute ms per UltraStar beat: `15_000 / BPM` (4 USDX beats per musical quarter note).
    let ms_per_beat = raw_bpm
        .filter(|&b| b > 0.0)
        .map(|b| 15_000.0 / b)
        .unwrap_or(125.0); // fallback equivalent to 120 USDX BPM

    // Format musical BPM (normalizing classic UltraStar 2x/4x grid BPM down into 40..=220).
    if let Some(b) = raw_bpm {
        let mut normalized_bpm = b;
        while normalized_bpm > 220.0 {
            normalized_bpm /= 2.0;
        }
        let rounded = normalized_bpm.round() as u32;
        if (20..=300).contains(&rounded) {
            musical.bpm = rounded.to_string();
        }
    }

    // Derive approximate duration from the final note's end beat
    if let Some(last_end_beat) = merged_lines.iter().map(|l| l.end_beat).max() {
        if last_end_beat > 0 {
            let total_ms = gap_ms + (last_end_beat as f64) * ms_per_beat;
            if total_ms >= 10_000.0 && total_ms.is_finite() {
                musical.duration = format_duration_secs((total_ms / 1000.0).round() as u64);
            }
        }
    }

    // Split lines into stanzas on timing gaps >= STANZA_GAP_MS
    let stanzas = split_lines_into_stanzas(&merged_lines, ms_per_beat);
    let (sections, arrangement) = deduplicate_stanzas_into_sections(stanzas);
    if sections.is_empty() {
        return Err(UltraStarError::EmptyLyrics);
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
    let default_language = explicit_language.unwrap_or_else(|| detect_language(&sample));
    let slug = sanitize_slug(&title);

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle: String::new(),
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

/// Parses an UltraStar note line `[Type] [StartBeat] [Duration] [Pitch] [Syllable]`,
/// carefully preserving leading and trailing spaces in `[Syllable]`.
fn parse_note_line(line: &str) -> Option<(i64, i64, &str)> {
    let trimmed_left = line.trim_start_matches([' ', '\t']);
    let mut chars = trimmed_left.chars();
    let note_type = chars.next()?;
    if !matches!(note_type, ':' | '*' | 'F' | 'R' | 'G') {
        return None;
    }

    let rest = chars.as_str();
    if !rest.starts_with([' ', '\t']) {
        return None;
    }

    // Consume 3 whitespace-separated fields: StartBeat, Duration, Pitch (signed integer or note name like C#4)
    let bytes = rest.as_bytes();
    let mut pos = 0usize;

    let start_tok = next_token(rest, &mut pos)?;
    let start_beat = start_tok.parse::<i64>().ok()?;

    let dur_tok = next_token(rest, &mut pos)?;
    let duration = dur_tok.parse::<i64>().ok()?;

    let pitch_tok = next_token(rest, &mut pos)?;
    if !is_valid_pitch_token(pitch_tok) {
        return None;
    }

    // Skip exactly ONE separator space before the syllable text (so a second space counts as a leading word-separator space!)
    let syllable = if pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
        &rest[pos + 1..]
    } else {
        &rest[pos..]
    };

    Some((start_beat, duration, syllable))
}

fn next_token<'a>(s: &'a str, pos: &mut usize) -> Option<&'a str> {
    let bytes = s.as_bytes();
    while *pos < bytes.len() && (bytes[*pos] == b' ' || bytes[*pos] == b'\t') {
        *pos += 1;
    }
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != b' ' && bytes[*pos] != b'\t' {
        *pos += 1;
    }
    if *pos > start {
        Some(&s[start..*pos])
    } else {
        None
    }
}

fn is_valid_pitch_token(tok: &str) -> bool {
    if tok.parse::<i32>().is_ok() {
        return true;
    }
    // Modern UltraStar / Karedi extensions also permit note names like `C4`, `F#3`, `Bb4`
    let b = tok.as_bytes();
    b.len() >= 2
        && b.len() <= 4
        && matches!(b[0].to_ascii_uppercase(), b'A'..=b'G')
        && b[b.len() - 1].is_ascii_digit()
}

fn parse_player_switch(trimmed: &str) -> Option<u8> {
    let rest = trimmed.strip_prefix('P').or_else(|| trimmed.strip_prefix('p'))?;
    let num_str = rest.trim();
    if num_str.len() == 1 && num_str.as_bytes()[0].is_ascii_digit() {
        let n = num_str.parse::<u8>().ok()?;
        if (1..=9).contains(&n) {
            return Some(n);
        }
    }
    None
}

/// Appends an UltraStar syllable onto the current lyric line:
/// - Strips `~` melisma continuation markers (which represent sustained vowels without new text)
/// - Preserves significant leading/trailing spaces between words
/// - Joins syllables connected by trailing `-` directly when appropriate.
fn append_ultrastar_syllable(out: &mut String, raw_syl: &str) {
    // Pure tilde `~` (with optional spaces) marks a held melisma syllable in UltraStar/Karedi.
    if raw_syl.trim() == "~" {
        if raw_syl.ends_with(' ') && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        return;
    }

    let cleaned = raw_syl.replace('~', "");
    if cleaned.is_empty() {
        return;
    }

    // If the previous syllable ended with a soft syllable hyphen (e.g. `He-` followed by `llo`),
    // remove the hyphen when joining directly without spaces.
    if out.ends_with('-')
        && !cleaned.starts_with(' ')
        && out
            .chars()
            .rev()
            .nth(1)
            .is_some_and(char::is_alphabetic)
        && cleaned.chars().next().is_some_and(char::is_alphabetic)
    {
        out.pop();
    }

    out.push_str(&cleaned);
}

fn merge_unison_duet_lines(lines: Vec<TimedLyricLine>) -> Vec<TimedLyricLine> {
    let mut merged: Vec<TimedLyricLine> = Vec::with_capacity(lines.len());
    for line in lines {
        let norm = normalize_line(&line.text);
        let is_unison_duplicate = merged.last().is_some_and(|prev| {
            prev.player != line.player
                && normalize_line(&prev.text) == norm
                && line.start_beat <= prev.end_beat + 4
        });
        if is_unison_duplicate {
            if let Some(prev) = merged.last_mut() {
                prev.end_beat = prev.end_beat.max(line.end_beat);
            }
            continue;
        }
        merged.push(line);
    }
    merged
}

fn split_lines_into_stanzas(lines: &[TimedLyricLine], ms_per_beat: f64) -> Vec<Vec<String>> {
    let mut stanzas: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut prev_end_beat: Option<i64> = None;

    for line in lines {
        if let Some(prev_end) = prev_end_beat {
            let beat_gap = line.start_beat.saturating_sub(prev_end);
            let gap_ms = (beat_gap as f64) * ms_per_beat;
            if gap_ms >= STANZA_GAP_MS as f64 && !current.is_empty() {
                stanzas.push(std::mem::take(&mut current));
            }
        }
        current.push(line.text.clone());
        prev_end_beat = Some(line.end_beat);
    }

    if !current.is_empty() {
        stanzas.push(current);
    }
    stanzas
}

fn deduplicate_stanzas_into_sections(stanzas: Vec<Vec<String>>) -> (Vec<Section>, Vec<String>) {
    let mut freq: HashMap<String, usize> = HashMap::new();
    for lines in &stanzas {
        let key = normalize_stanza(lines);
        *freq.entry(key).or_insert(0) += 1;
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut verse_count = 0usize;
    let mut chorus_count = 0usize;
    let mut seen: HashMap<String, String> = HashMap::new();

    for lines in stanzas {
        let body = lines.join("\n");
        if body.trim().is_empty() {
            continue;
        }
        let norm = normalize_stanza(&lines);
        if let Some(existing_id) = seen.get(&norm) {
            arrangement.push(existing_id.clone());
            continue;
        }

        let is_repeated = freq.get(&norm).copied().unwrap_or(0) >= 2;
        let (id, section_type, label) = if is_repeated {
            chorus_count += 1;
            let lbl = if chorus_count == 1 {
                "Chorus".to_owned()
            } else {
                format!("Chorus {chorus_count}")
            };
            (format!("c{chorus_count}"), "chorus".to_owned(), lbl)
        } else {
            verse_count += 1;
            (
                format!("v{verse_count}"),
                "verse".to_owned(),
                format!("Verse {verse_count}"),
            )
        };

        seen.insert(norm, id.clone());
        arrangement.push(id.clone());
        sections.push(Section {
            id,
            section_type,
            label,
            chordpro: body,
        });
    }

    (sections, arrangement)
}

fn parse_ultrastar_language(raw: &str) -> Option<String> {
    let first = raw
        .split([',', ';', '/', '&'])
        .next()?
        .trim()
        .to_ascii_lowercase();
    match first.as_str() {
        "en" | "english" | "englisch" => Some("en".to_owned()),
        "de" | "german" | "deutsch" => Some("de".to_owned()),
        "fr" | "french" | "français" | "francais" | "französisch" => Some("fr".to_owned()),
        "es" | "spanish" | "español" | "espanol" | "spanisch" => Some("es".to_owned()),
        "it" | "italian" | "italiano" | "italienisch" => Some("it".to_owned()),
        "pt" | "portuguese" | "português" => Some("pt".to_owned()),
        "nl" | "dutch" | "nederlands" => Some("nl".to_owned()),
        "pl" | "polish" | "polski" => Some("pl".to_owned()),
        "sv" | "swedish" | "svenska" => Some("sv".to_owned()),
        "ja" | "japanese" => Some("ja".to_owned()),
        "ko" | "korean" => Some("ko".to_owned()),
        other => {
            let base = other.split(['-', '_']).next().unwrap_or("");
            if base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic()) {
                Some(base.to_owned())
            } else {
                None
            }
        }
    }
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_line(line: &str) -> String {
    collapse_spaces(line).to_ascii_lowercase()
}

fn normalize_stanza(lines: &[String]) -> String {
    lines
        .iter()
        .map(|l| normalize_line(l))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_duration_secs(total_secs: u64) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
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
            | "mein" | "meine" | "herr" | "gott" | "lob" | "preist" | "ewigkeit" | "ruhe" => {
                de_hits += 1;
            }
            "the" | "and" | "you" | "your" | "with" | "this" | "that" | "from" | "grace"
            | "lord" | "praise" | "sing" | "heart" | "soul" | "glory" => {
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
    fn imports_ultrastar_song_with_metadata_karedi_leading_spaces_and_chorus_dedup() {
        // BPM 240 -> 62.5 ms/beat -> 80 beats = 5000 ms (stanza gap)
        let txt = concat!(
            "#VERSION:1.1.0\n",
            "#TITLE:Starlight Harbor\n",
            "#ARTIST:Clara Demo\n",
            "#CREATOR:Karedi Mapper\n",
            "#GENRE:Pop, Acoustic\n",
            "#EDITION:Stage Classics\n",
            "#YEAR:2025\n",
            "#LANGUAGE:English\n",
            "#BPM:240,0\n",
            "#GAP:2000\n",
            "#COMMENT:Synthetic USDX fixture\n",
            ": 0 4 5 Mor\n",
            ": 4 4 7 ning\n",
            ": 8 4 9  light\n",
            ": 12 4 9 ~\n",
            "- 18\n",
            "* 20 4 10 Wakes\n",
            ": 24 4 9  the\n",
            ": 28 4 7  sea\n",
            "- 35\n",
            // 90-beat gap -> 5.6 s -> new stanza (Chorus)
            ": 125 4 12 Sing \n",
            "* 129 4 14 to\n",
            ": 133 4 12 ge\n",
            ": 137 4 10 ther\n",
            "- 145\n",
            // 90-beat gap -> Verse 2
            "F 235 4 5 Ev\n",
            "R 239 4 5 ery \n",
            "G 243 4 7 wave\n",
            "- 250\n",
            // 90-beat gap -> repeated Chorus
            ": 340 4 12 Sing \n",
            "* 344 4 14 to\n",
            ": 348 4 12 ge\n",
            ": 352 4 10 ther\n",
            "E\n"
        );

        let songs = import_bytes(txt.as_bytes(), "starlight_harbor.txt")
            .expect("parse UltraStar file");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Starlight Harbor");
        assert_eq!(song.metadata.year, "2025");
        assert_eq!(song.musical.bpm, "120");
        assert!(song.metadata.genres.iter().any(|g| g == "Pop"));
        assert!(song.metadata.categories.iter().any(|c| c == "Stage Classics"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Clara Demo"));

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(sections[0].chordpro, "Morning light\nWakes the sea");
        assert_eq!(sections[1].id, "c1");
        assert_eq!(sections[1].section_type, "chorus");
        assert_eq!(sections[1].chordpro, "Sing together");
        assert_eq!(sections[2].id, "v2");
        assert_eq!(sections[2].chordpro, "Every wave");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn supports_duet_p1_p2_and_relative_mode() {
        let duet = concat!(
            "#TITLE:Duett Beispiel\n",
            "#ARTIST:Anna & Ben\n",
            "#LANGUAGE:German\n",
            "#BPM:150\n",
            "#P1:Anna\n",
            "#P2:Ben\n",
            "P1\n",
            ": 0 4 5 Ru-\n",
            ": 4 4 7 he \n",
            ": 8 4 9 hier\n",
            "- 15\n",
            ": 20 4 5 Alle \n",
            ": 24 4 7 sin\n",
            ": 28 4 9 gen\n",
            "- 35\n",
            "P2\n",
            ": 20 4 12 Alle \n",
            ": 24 4 14 sin\n",
            ": 28 4 16 gen\n",
            "- 35\n",
            ": 100 4 12 Ne\n",
            ": 104 4 14 uer \n",
            ": 108 4 12 Tag\n",
            "E\n"
        );
        let songs = import_bytes(duet.as_bytes(), "duett.txt").expect("parse duet");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].default_language, "de");
        let sections = &songs[0].languages["de"].sections;
        assert_eq!(sections.len(), 2);
        // Unison line "Alle singen" across P1 and P2 is deduplicated cleanly
        assert_eq!(sections[0].chordpro, "Ruhe hier\nAlle singen");
        assert_eq!(sections[1].chordpro, "Neuer Tag");

        let rel = concat!(
            "#TITLE:Relative Test\n",
            "#BPM:150\n",
            "#RELATIVE:YES\n",
            ": 0 4 5 First \n",
            ": 4 4 7 line\n",
            "- 10\n",
            ": 0 4 5 Se\n",
            ": 4 4 7 cond\n",
            "E\n"
        );
        let rel_songs = import_bytes(rel.as_bytes(), "relative.txt").expect("parse relative");
        assert_eq!(
            rel_songs[0].languages["en"].sections[0].chordpro,
            "First line\nSecond"
        );
    }

    #[test]
    fn rejects_non_ultrastar_plain_text() {
        assert!(matches!(
            import_bytes(b"[Verse 1]\nJust ordinary lyrics\n", "plain.txt"),
            Err(UltraStarError::NotUltraStar)
        ));
    }
}
