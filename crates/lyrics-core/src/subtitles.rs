//! Pure-Rust **YouTube / Subtitle (`.vtt`, `.srt`)** lyrics importer.
//!
//! Supports both **WebVTT (`.vtt`)** and **SubRip (`.srt`)** subtitle files, including
//! YouTube auto-generated captions:
//! - Parses WebVTT headers (`WEBVTT`, `Language:`, `Kind:`), skipping `NOTE`, `STYLE`,
//!   and `REGION` blocks as well as inline `<00:00:01.200>` / `<c>` / `<v>` / HTML / ASS tags.
//! - Parses SubRip (`.srt`) numbered cues (`HH:MM:SS,mmm --> HH:MM:SS,mmm`), HTML tags,
//!   and `{...}` ASS overrides.
//! - Decodes common HTML entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&#39;`, `&nbsp;`, numeric)
//!   and strips decorative music notes (`♪`, `♫`).
//! - Deduplicates YouTube's progressive roll-up caption repetitions (`Line A` -> `Line A\nLine B`)
//!   while preserving genuine repeated refrains later in the song.
//! - Ignores non-lyric cues (`[Music]`, `[Musik]`, `[Applause]`, etc.) while using them and
//!   timing gaps (≥ 5 s after cue end) as stanza boundaries, with automatic Chorus deduplication.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

/// Gap threshold (in ms) from the end of one cue to the start of the next cue to start a new stanza.
const STANZA_GAP_MS: u64 = 5_000;
/// Maximum gap (in ms) within which an identical consecutive line is treated as a YouTube
/// roll-up caption duplicate rather than an intentional repeated lyric line.
const ROLLUP_DUPLICATE_WINDOW_MS: u64 = 2_500;

/// Errors produced when importing a WebVTT (`.vtt`) or SubRip (`.srt`) subtitle file.
#[derive(Debug)]
pub enum SubtitleError {
    NotSubtitle,
    EmptyLyrics,
}

impl fmt::Display for SubtitleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSubtitle => {
                write!(f, "Input is not a valid WebVTT (.vtt) or SubRip (.srt) subtitle file")
            }
            Self::EmptyLyrics => {
                write!(f, "Subtitle file contains no usable lyric lines")
            }
        }
    }
}

impl std::error::Error for SubtitleError {}

#[derive(Debug, Clone)]
struct SubtitleCue {
    start_ms: u64,
    end_ms: u64,
    lines: Vec<String>,
}

/// Imports a WebVTT (`.vtt`) or SubRip (`.srt`) subtitle file into a ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, SubtitleError> {
    if bytes.is_empty() || bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"MThd") {
        return Err(SubtitleError::NotSubtitle);
    }

    let raw = decode_utf8_or_cp1252(bytes);
    let song = parse_subtitles(&raw, filename)?;
    Ok(vec![song])
}

/// Parses a WebVTT or SubRip subtitle string into a ProjectorCraft [`Song`].
pub fn parse_subtitles(raw: &str, filename: &str) -> Result<Song, SubtitleError> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with("<?xml")
        || trimmed.starts_with("<song")
        || trimmed.starts_with("{\\rtf")
        || trimmed.starts_with("{\"")
    {
        return Err(SubtitleError::NotSubtitle);
    }

    let is_vtt = trimmed.starts_with("WEBVTT");
    let mut explicit_language: Option<String> = None;
    let mut cues: Vec<SubtitleCue> = Vec::new();

    let lines: Vec<&str> = normalized.lines().collect();
    let mut i = 0usize;

    // Parse optional WebVTT header block
    if is_vtt {
        // Advance to the `WEBVTT` line
        while i < lines.len() && !lines[i].trim_start().starts_with("WEBVTT") {
            i += 1;
        }
        if i < lines.len() {
            i += 1;
        }
        // Read header metadata lines until first blank line or cue timestamp
        while i < lines.len() {
            let line = lines[i].trim();
            if line.is_empty() {
                i += 1;
                break;
            }
            if parse_timestamp_range(line).is_some() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("language") {
                    if let Some(code) = normalize_language_code(v) {
                        explicit_language = Some(code);
                    }
                }
            }
            i += 1;
        }
    }

    // Parse cue blocks (shared for WebVTT and SubRip)
    while i < lines.len() {
        let line = lines[i].trim();
        if line.is_empty() {
            i += 1;
            continue;
        }

        // Skip WebVTT `NOTE`, `STYLE`, and `REGION` blocks
        if is_vtt
            && (line == "NOTE"
                || line.starts_with("NOTE ")
                || line.starts_with("NOTE\t")
                || line == "STYLE"
                || line.starts_with("STYLE ")
                || line == "REGION"
                || line.starts_with("REGION "))
        {
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() {
                i += 1;
            }
            continue;
        }

        // Check if current line is a timestamp range, or if current line is a cue identifier / SRT number
        // followed by a timestamp range on the next line.
        let timing = if let Some(t) = parse_timestamp_range(line) {
            i += 1;
            Some(t)
        } else if i + 1 < lines.len() {
            if let Some(t) = parse_timestamp_range(lines[i + 1].trim()) {
                i += 2;
                Some(t)
            } else {
                i += 1;
                None
            }
        } else {
            i += 1;
            None
        };

        let Some((start_ms, end_ms)) = timing else {
            continue;
        };

        let mut cue_lines: Vec<String> = Vec::new();
        while i < lines.len() {
            let text_line = lines[i];
            if text_line.trim().is_empty() {
                i += 1;
                break;
            }
            // Guard against missing blank lines between malformed cues
            if parse_timestamp_range(text_line.trim()).is_some() {
                break;
            }
            let cleaned = clean_subtitle_line(text_line);
            if !cleaned.is_empty() {
                cue_lines.push(cleaned);
            }
            i += 1;
        }

        cues.push(SubtitleCue {
            start_ms,
            end_ms: end_ms.max(start_ms),
            lines: cue_lines,
        });
    }

    if cues.is_empty() {
        return Err(SubtitleError::NotSubtitle);
    }

    let last_end_ms = cues.iter().map(|c| c.end_ms).max().unwrap_or(0);

    // Flatten cues into stanza-grouped lyric lines while removing YouTube roll-up duplicates
    // and non-lyric annotations (`[Music]`, `[Applause]`, etc.).
    let stanzas = extract_stanzas_from_cues(&cues);
    if stanzas.is_empty() {
        return Err(SubtitleError::EmptyLyrics);
    }

    let (sections, arrangement) = deduplicate_stanzas_into_sections(stanzas);
    if sections.is_empty() {
        return Err(SubtitleError::EmptyLyrics);
    }

    let title = fallback_title_from_filename(filename);
    let mut musical = Musical::default();
    musical.default_arrangement = arrangement;
    if last_end_ms >= 10_000 {
        musical.duration = format_duration_secs((last_end_ms + 500) / 1000);
    }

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
            notes: String::new(),
            copyright: String::new(),
            sections,
        },
    );

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug,
        data_type: "song".to_owned(),
        metadata: Metadata::default(),
        musical,
        default_language,
        languages,
        custom_fields: None,
        technical: Technical::default(),
    })
}

/// Parses a WebVTT or SRT cue timing line such as:
/// - `00:01:02.500 --> 00:01:05.000 align:start position:0%`
/// - `01:02.500 --> 01:05.000`
/// - `00:01:02,500 --> 00:01:05,000`
fn parse_timestamp_range(line: &str) -> Option<(u64, u64)> {
    let (left, right) = line.split_once("-->")?;
    let start_tok = left.trim().split_whitespace().next()?;
    let end_tok = right.trim().split_whitespace().next()?;
    let start_ms = parse_subtitle_timestamp(start_tok)?;
    let end_ms = parse_subtitle_timestamp(end_tok)?;
    Some((start_ms, end_ms))
}

fn parse_subtitle_timestamp(tok: &str) -> Option<u64> {
    let (hms, frac) = tok
        .split_once('.')
        .or_else(|| tok.split_once(','))
        .unwrap_or((tok, "0"));

    let parts: Vec<&str> = hms.split(':').collect();
    let (hours, mins, secs) = match parts.as_slice() {
        [m, s] => (0u64, m.parse::<u64>().ok()?, s.parse::<u64>().ok()?),
        [h, m, s] => (
            h.parse::<u64>().ok()?,
            m.parse::<u64>().ok()?,
            s.parse::<u64>().ok()?,
        ),
        _ => return None,
    };

    let ms_digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).collect();
    let ms = match ms_digits.len() {
        0 => 0u64,
        1 => ms_digits.parse::<u64>().ok()? * 100,
        2 => ms_digits.parse::<u64>().ok()? * 10,
        _ => ms_digits[..3].parse::<u64>().ok()?,
    };

    Some(hours * 3_600_000 + mins * 60_000 + secs * 1_000 + ms)
}

/// Strips WebVTT/HTML tags (`<c>`, `<00:00:01.000>`, `<i>`, `<v ...>`) and ASS overrides (`{\an8}`),
/// decodes HTML entities, and trims decorative music note symbols (`♪`, `♫`).
fn clean_subtitle_line(raw: &str) -> String {
    let no_tags = strip_angle_and_ass_tags(raw);
    let decoded = decode_html_entities(&no_tags);
    let without_notes = decoded
        .replace(['♪', '♫', '♬', '♩', '\u{00A0}'], " ");
    let collapsed: String = without_notes
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    collapsed.trim().to_owned()
}

fn strip_angle_and_ass_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            for c in chars.by_ref() {
                if c == '>' {
                    break;
                }
            }
            continue;
        }
        if ch == '{' && chars.peek() == Some(&'\\') {
            for c in chars.by_ref() {
                if c == '}' {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel_end) = s[i + 1..].find(';') {
                if rel_end <= 10 {
                    let entity = &s[i + 1..i + 1 + rel_end];
                    if let Some(decoded) = decode_entity(entity) {
                        out.push_str(&decoded);
                        i += rel_end + 2;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn decode_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_owned()),
        "lt" => Some("<".to_owned()),
        "gt" => Some(">".to_owned()),
        "quot" => Some("\"".to_owned()),
        "apos" => Some("'".to_owned()),
        "nbsp" => Some(" ".to_owned()),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
        }
        _ if entity.starts_with('#') => entity[1..]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string()),
        _ => None,
    }
}

fn is_non_lyric_annotation(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .or_else(|| trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')))
        .map(str::trim);

    let Some(inner) = inner else {
        return false;
    };
    let lower = inner.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "music"
            | "musik"
            | "applause"
            | "applaus"
            | "laughter"
            | "gelächter"
            | "cheering"
            | "jubel"
            | "instrumental"
            | "singing"
            | "gesang"
            | "guitar"
            | "piano"
            | "music playing"
            | "upbeat music"
            | "soft music"
    ) || lower.ends_with(" music")
        || lower.ends_with(" musik")
}

fn extract_stanzas_from_cues(cues: &[SubtitleCue]) -> Vec<Vec<String>> {
    let mut stanzas: Vec<Vec<String>> = Vec::new();
    let mut current_stanza: Vec<String> = Vec::new();
    let mut prev_lyric_end_ms: Option<u64> = None;

    for cue in cues {
        // Filter out non-lyric cues like `[Music]`, `[Musik]`, `[Applause]`
        let lyric_lines: Vec<&String> = cue
            .lines
            .iter()
            .filter(|l| !is_non_lyric_annotation(l))
            .collect();

        if lyric_lines.is_empty() {
            // An explicit `[Music]` / instrumental break ends the current stanza cleanly
            if !current_stanza.is_empty()
                && cue.lines.iter().any(|l| is_non_lyric_annotation(l))
            {
                stanzas.push(std::mem::take(&mut current_stanza));
            }
            continue;
        }

        // Start a new stanza on significant silence gaps between spoken/sung cues
        if let Some(prev_end) = prev_lyric_end_ms {
            if cue.start_ms.saturating_sub(prev_end) >= STANZA_GAP_MS
                && !current_stanza.is_empty()
            {
                stanzas.push(std::mem::take(&mut current_stanza));
            }
        }

        let within_rollup_window = prev_lyric_end_ms
            .is_some_and(|prev_end| cue.start_ms.saturating_sub(prev_end) <= ROLLUP_DUPLICATE_WINDOW_MS);

        for line in lyric_lines {
            let norm_new = normalize_line(line);
            if norm_new.is_empty() {
                continue;
            }

            if within_rollup_window {
                if let Some(last) = current_stanza.last_mut() {
                    let norm_last = normalize_line(last);
                    // 1. Exact YouTube roll-up repeat (`Line A` repeated as top line of next cue)
                    if norm_new == norm_last {
                        continue;
                    }
                    // 2. Progressive caption buildup (`Walking` -> `Walking down the road`)
                    if norm_new.starts_with(&norm_last)
                        && norm_new.as_bytes().get(norm_last.len()) == Some(&b' ')
                    {
                        *last = line.clone();
                        continue;
                    }
                }
                // Also check second-to-last line in case of 2-line YouTube roll-up overlap
                if current_stanza.len() >= 2 {
                    let prev2_norm = normalize_line(&current_stanza[current_stanza.len() - 2]);
                    if norm_new == prev2_norm {
                        continue;
                    }
                }
            }

            current_stanza.push(line.clone());
        }

        prev_lyric_end_ms = Some(cue.end_ms);
    }

    if !current_stanza.is_empty() {
        stanzas.push(current_stanza);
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

fn normalize_line(line: &str) -> String {
    line.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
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

fn normalize_language_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let base = trimmed.split(['-', '_']).next().unwrap_or("");
    if base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic()) {
        Some(base.to_owned())
    } else {
        None
    }
}

fn fallback_title_from_filename(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    // Strip `.en.vtt` / `.de.srt` language suffix patterns common in yt-dlp / YouTube downloads
    let mut stem = name
        .strip_suffix(".vtt")
        .or_else(|| name.strip_suffix(".VTT"))
        .or_else(|| name.strip_suffix(".srt"))
        .or_else(|| name.strip_suffix(".SRT"))
        .unwrap_or(name);
    if let Some((base, lang_ext)) = stem.rsplit_once('.') {
        if !base.is_empty()
            && (lang_ext.len() == 2
                || (lang_ext.len() == 5
                    && (lang_ext.as_bytes()[2] == b'-' || lang_ext.as_bytes()[2] == b'_')))
            && lang_ext
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '_')
        {
            stem = base;
        }
    }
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
    fn imports_youtube_webvtt_with_rollup_dedup_inline_tags_and_chorus_detection() {
        let vtt = r#"WEBVTT
Kind: captions
Language: en

NOTE Auto-generated synthetic caption test

00:00:01.000 --> 00:00:03.000
[Music]

00:00:05.000 --> 00:00:07.500 align:start position:0%
♪ Walking<00:00:05.400><c> down</c><00:00:05.900><c> the</c><00:00:06.200><c> quiet</c><00:00:06.800><c> road</c> ♪

00:00:07.500 --> 00:00:07.510 align:start position:0%
Walking down the quiet road

00:00:07.510 --> 00:00:10.000 align:start position:0%
Walking down the quiet road
Carrying<00:00:08.100><c> the</c><00:00:08.500><c> morning</c><00:00:09.000><c> light</c>

00:00:18.000 --> 00:00:21.000
Sing &amp; rejoice together

00:00:29.000 --> 00:00:32.000
Every shadow fades away

00:00:40.000 --> 00:00:43.000
Sing &amp; rejoice together
"#;

        let songs = import_bytes(vtt.as_bytes(), "Morning_Walk.en.vtt").expect("parse YouTube VTT");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Morning Walk");
        assert_eq!(song.musical.duration, "0:43");

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(
            sections[0].chordpro,
            "Walking down the quiet road\nCarrying the morning light"
        );
        assert_eq!(sections[1].id, "c1");
        assert_eq!(sections[1].section_type, "chorus");
        assert_eq!(sections[1].chordpro, "Sing & rejoice together");
        assert_eq!(sections[2].id, "v2");
        assert_eq!(sections[2].chordpro, "Every shadow fades away");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn imports_subrip_srt_with_html_tags_music_breaks_and_german_detection() {
        let srt = "\u{FEFF}1\r\n00:00:02,000 --> 00:00:05,500\r\n<i>♪ Leise zieht die Nacht ♪</i>\r\n{\\an8}Und der Himmel wacht\r\n\r\n2\r\n00:00:06,000 --> 00:00:08,000\r\n[Musik]\r\n\r\n3\r\n00:00:10,000 --> 00:00:14,000\r\nLob und Ruhe für mein Herz\r\n";

        let songs = import_bytes(srt.as_bytes(), "Abendruhe.de.srt").expect("parse SRT");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Abendruhe");
        let sections = &song.languages["de"].sections;
        assert_eq!(sections.len(), 2);
        assert_eq!(
            sections[0].chordpro,
            "Leise zieht die Nacht\nUnd der Himmel wacht"
        );
        assert_eq!(sections[1].chordpro, "Lob und Ruhe für mein Herz");
    }

    #[test]
    fn rejects_non_subtitle_and_music_only_subtitles() {
        assert!(matches!(
            import_bytes(b"Just plain text without timestamps", "notes.txt"),
            Err(SubtitleError::NotSubtitle)
        ));
        assert!(matches!(
            import_bytes(b"WEBVTT\n\n00:00:01.000 --> 00:00:04.000\n[Music]\n", "inst.vtt"),
            Err(SubtitleError::EmptyLyrics)
        ));
    }
}
