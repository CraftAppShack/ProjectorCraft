use std::collections::{BTreeMap, HashMap};

use thiserror::Error;
use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

/// Gap threshold (in ms) used to infer a stanza boundary when an `.lrc` file contains no
/// explicit empty-line clear timestamps (`[mm:ss.xx]`).
const IMPLICIT_STANZA_GAP_MS: u64 = 10_000;

#[derive(Debug, Error)]
pub enum LrcError {
    #[error("Input is not a valid LRC (.lrc) lyrics file")]
    NotLrc,
    #[error("LRC file contains no readable lyric lines")]
    EmptyLyrics,
}

/// Imports a synchronized **LyRiCs (`.lrc`)** file (UTF-8 or Windows-1252).
///
/// Supports standard and Enhanced LRC:
/// - ID metadata tags: `[ti:]`, `[ar:]`, `[al:]`, `[au:]`, `[length:]`, `[by:]`, `[la:]`/`[lang:]`,
///   `[offset:]`, `[re:]`, `[ve:]`, and `[#...]` comments.
/// - Single and chained line timestamps (`[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss:xx]`, `[mm:ss]`)
///   expanded chronologically.
/// - Enhanced LRC word-level timestamps (`<mm:ss.xx>`) stripped cleanly while preserving text.
/// - Empty timestamp clear markers (`[01:00.00]`) and blank lines split stanzas; repeated
///   stanzas (≥ 2 occurrences) are automatically classified as deduplicated `chorus` sections.
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, LrcError> {
    let text = decode_utf8_or_cp1252(input);
    let song = parse_lrc(&text, filename)?;
    Ok(vec![song])
}

/// Parses an LRC string into a ProjectorCraft [`Song`].
pub fn parse_lrc(text: &str, filename: &str) -> Result<Song, LrcError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_start = normalized.trim_start();
    if trimmed_start.is_empty()
        || trimmed_start.starts_with("<?xml")
        || trimmed_start.starts_with("<song")
        || trimmed_start.starts_with("{\"")
        || trimmed_start.starts_with("{\n")
    {
        return Err(LrcError::NotLrc);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut custom_fields: BTreeMap<String, String> = BTreeMap::new();
    let mut title = String::new();
    let mut explicit_language: Option<String> = None;
    let mut saw_lrc_marker = false;
    let mut has_explicit_clear_marker = false;

    #[derive(Clone)]
    struct TimedLine {
        time_ms: u64,
        order: usize,
        text: String,
    }

    let mut timed_lines: Vec<TimedLine> = Vec::new();
    let mut untimed_lines: Vec<String> = Vec::new();
    let mut seq_order = 0usize;

    for raw_line in normalized.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !untimed_lines.is_empty() {
                untimed_lines.push(String::new());
            }
            continue;
        }

        // LRC comment line `[#...]`
        if trimmed.starts_with("[#") && trimmed.ends_with(']') {
            saw_lrc_marker = true;
            continue;
        }

        // Extract one or more leading `[mm:ss.xx]` timestamps (multi-timestamp repetition support).
        let (timestamps, remainder) = extract_leading_timestamps(trimmed);
        if !timestamps.is_empty() {
            saw_lrc_marker = true;
            let cleaned = strip_enhanced_word_timestamps(remainder).trim().to_owned();
            if cleaned.is_empty() {
                has_explicit_clear_marker = true;
            }
            for ts in timestamps {
                timed_lines.push(TimedLine {
                    time_ms: ts,
                    order: seq_order,
                    text: cleaned.clone(),
                });
                seq_order += 1;
            }
            continue;
        }

        // Check standard LRC ID metadata tag `[tag:value]`.
        if let Some((tag, val)) = parse_id_tag(trimmed) {
            saw_lrc_marker = true;
            match tag {
                "ti" | "title" => title = val.to_owned(),
                "ar" | "artist" => {
                    for name in split_names(val) {
                        push_credit(&mut metadata.credits, "artist", &name);
                    }
                }
                "au" | "author" => {
                    for name in split_names(val) {
                        push_credit(&mut metadata.credits, "author", &name);
                    }
                }
                "al" | "album" => metadata.album = val.to_owned(),
                "length" => musical.duration = val.to_owned(),
                "by" => {
                    custom_fields.insert("lrc_by".to_owned(), val.to_owned());
                }
                "la" | "lang" | "language" => {
                    explicit_language = Some(normalize_lang_code(val));
                }
                "offset" | "re" | "ve" | "tool" | "version" => {}
                _ => {}
            }
            continue;
        }

        // Untimed lyric line (fallback for malformed or partially synced `.lrc` files).
        let cleaned = strip_enhanced_word_timestamps(trimmed).trim().to_owned();
        if !cleaned.is_empty() {
            untimed_lines.push(cleaned);
        }
    }

    if !saw_lrc_marker {
        return Err(LrcError::NotLrc);
    }

    // Build chronological stanza blocks.
    let stanzas: Vec<Vec<String>> = if !timed_lines.is_empty() {
        timed_lines.sort_by_key(|item| (item.time_ms, item.order));
        let mut blocks: Vec<Vec<String>> = Vec::new();
        let mut current: Vec<String> = Vec::new();
        let mut prev_time_ms: Option<u64> = None;

        for item in timed_lines {
            if item.text.is_empty() {
                if !current.is_empty() {
                    blocks.push(std::mem::take(&mut current));
                }
                prev_time_ms = Some(item.time_ms);
                continue;
            }
            if !has_explicit_clear_marker {
                if let Some(prev) = prev_time_ms {
                    if item.time_ms.saturating_sub(prev) >= IMPLICIT_STANZA_GAP_MS
                        && !current.is_empty()
                    {
                        blocks.push(std::mem::take(&mut current));
                    }
                }
            }
            current.push(item.text);
            prev_time_ms = Some(item.time_ms);
        }
        if !current.is_empty() {
            blocks.push(current);
        }
        blocks
    } else {
        let mut blocks: Vec<Vec<String>> = Vec::new();
        let mut current: Vec<String> = Vec::new();
        for line in untimed_lines {
            if line.is_empty() {
                if !current.is_empty() {
                    blocks.push(std::mem::take(&mut current));
                }
            } else {
                current.push(line);
            }
        }
        if !current.is_empty() {
            blocks.push(current);
        }
        blocks
    };

    if stanzas.is_empty() {
        return Err(LrcError::EmptyLyrics);
    }

    // Classify stanzas (repeated >= 2 -> Chorus, deduplicated; unique -> Verse).
    let prepared: Vec<(Option<(String, String)>, String, String)> = stanzas
        .into_iter()
        .filter_map(|lines| {
            let joined = lines.join("\n");
            let trimmed = joined.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (explicit_heading, body) = split_optional_heading(trimmed);
            let body_trimmed = body.trim().to_owned();
            if body_trimmed.is_empty() {
                return None;
            }
            let key = normalize_comparison_key(&body_trimmed);
            Some((explicit_heading, body_trimmed, key))
        })
        .collect();

    if prepared.is_empty() {
        return Err(LrcError::EmptyLyrics);
    }

    let mut counts: HashMap<String, usize> = HashMap::new();
    for (_, _, key) in &prepared {
        *counts.entry(key.clone()).or_insert(0) += 1;
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for (explicit_heading, body, key) in prepared {
        let repeated = counts.get(&key).copied().unwrap_or(0) >= 2;
        let (sec_type, explicit_label) = if let Some((t, l)) = explicit_heading {
            (t, Some(l))
        } else if repeated {
            ("chorus".to_owned(), None)
        } else {
            ("verse".to_owned(), None)
        };

        let dedup_key = (sec_type.clone(), key);
        if let Some(existing_id) = seen.get(&dedup_key) {
            arrangement.push(existing_id.clone());
            continue;
        }

        let (id, ordinal) = next_section_id_and_ordinal(&sec_type, &mut type_counters);
        let label = explicit_label.unwrap_or_else(|| match sec_type.as_str() {
            "chorus" => {
                if ordinal == 1 {
                    "Chorus".to_owned()
                } else {
                    format!("Chorus {ordinal}")
                }
            }
            "verse" => format!("Verse {ordinal}"),
            "bridge" => {
                if ordinal == 1 {
                    "Bridge".to_owned()
                } else {
                    format!("Bridge {ordinal}")
                }
            }
            "pre_chorus" => "Pre-Chorus".to_owned(),
            "post_chorus" => "Post-Chorus".to_owned(),
            "refrain" => "Refrain".to_owned(),
            "intro" => "Intro".to_owned(),
            "outro" => "Outro".to_owned(),
            "ending" => "Ending".to_owned(),
            "coda" => "Coda".to_owned(),
            "tag" => "Tag".to_owned(),
            _ => format!("Section {ordinal}"),
        });

        seen.insert(dedup_key, id.clone());
        arrangement.push(id.clone());
        sections.push(Section {
            id,
            section_type: sec_type,
            label,
            chordpro: body,
        });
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
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: if custom_fields.is_empty() {
            None
        } else {
            Some(custom_fields)
        },
        technical: Technical::default(),
    })
}

/// Extracts all chained leading `[mm:ss.xx]` timestamps from an LRC line and returns `(timestamps_ms, rest)`.
fn extract_leading_timestamps(mut line: &str) -> (Vec<u64>, &str) {
    let mut result = Vec::new();
    loop {
        let trimmed = line.trim_start();
        let Some(after_open) = trimmed.strip_prefix('[') else {
            break;
        };
        let Some(close_idx) = after_open.find(']') else {
            break;
        };
        let inside = &after_open[..close_idx];
        let Some(ms) = parse_lrc_timestamp_ms(inside) else {
            break;
        };
        result.push(ms);
        line = &after_open[close_idx + 1..];
    }
    (result, line)
}

/// Parses `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`, or `mm:ss` into milliseconds.
fn parse_lrc_timestamp_ms(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let (min_str, rest) = trimmed.split_once(':')?;
    if min_str.is_empty() || !min_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = min_str.parse().ok()?;

    let (sec_str, frac_str) = if let Some((s, f)) = rest.split_once('.') {
        (s, Some(f))
    } else if let Some((s, f)) = rest.split_once(':') {
        (s, Some(f))
    } else {
        (rest, None)
    };

    if sec_str.is_empty() || sec_str.len() > 2 || !sec_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = sec_str.parse().ok()?;
    if seconds >= 60 {
        return None;
    }

    let millis: u64 = if let Some(frac) = frac_str {
        if frac.is_empty() || frac.len() > 3 || !frac.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let val: u64 = frac.parse().ok()?;
        match frac.len() {
            1 => val * 100,
            2 => val * 10,
            3 => val,
            _ => return None,
        }
    } else {
        0
    };

    Some(minutes * 60_000 + seconds * 1_000 + millis)
}

/// Strips Enhanced LRC inline word timestamps `<mm:ss.xx>` while keeping lyrics untouched.
fn strip_enhanced_word_timestamps(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else {
            out.push('<');
            rest = after;
            continue;
        };
        let inside = &after[..end];
        if parse_lrc_timestamp_ms(inside).is_some() {
            rest = &after[end + 1..];
        } else {
            out.push('<');
            out.push_str(inside);
            out.push('>');
            rest = &after[end + 1..];
        }
    }
    out.push_str(rest);
    out
}

fn parse_id_tag(trimmed: &str) -> Option<(&'static str, &str)> {
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains('[') || inner.contains(']') {
        return None;
    }
    let (raw_key, raw_val) = inner.split_once(':')?;
    let val = raw_val.trim();
    let key = match raw_key.trim().to_ascii_lowercase().as_str() {
        "ti" => "ti",
        "title" => "title",
        "ar" => "ar",
        "artist" => "artist",
        "au" => "au",
        "author" => "author",
        "al" => "al",
        "album" => "album",
        "length" => "length",
        "by" => "by",
        "offset" => "offset",
        "re" => "re",
        "ve" => "ve",
        "tool" => "tool",
        "version" => "version",
        "la" => "la",
        "lang" => "lang",
        "language" => "language",
        _ => return None,
    };
    if val.is_empty() && !matches!(key, "offset" | "re" | "ve") {
        return None;
    }
    Some((key, val))
}

fn split_optional_heading(text: &str) -> (Option<(String, String)>, String) {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return (None, String::new());
    };
    let rest: Vec<&str> = lines.collect();
    if rest.is_empty() {
        return (None, text.to_owned());
    }
    let trimmed = first.trim();
    let candidate = if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        inner.trim()
    } else if let Some(before) = trimmed.strip_suffix(':') {
        before.trim()
    } else {
        return (None, text.to_owned());
    };

    let normalized = candidate.to_ascii_lowercase();
    const PREFIXES: &[(&str, &str, &str)] = &[
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("chorus", "chorus", "Chorus"),
        ("refrain", "refrain", "Refrain"),
        ("bridge", "bridge", "Bridge"),
        ("brücke", "bridge", "Bridge"),
        ("verse", "verse", "Verse"),
        ("strophe", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
        ("ending", "ending", "Ending"),
        ("coda", "coda", "Coda"),
        ("tag", "tag", "Tag"),
    ];

    for &(prefix, sec_type, base_label) in PREFIXES {
        if let Some(rem) = normalized.strip_prefix(prefix) {
            if rem.is_empty()
                || rem.starts_with([' ', '-', '#'])
                || rem.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let suffix = rem.trim_start_matches([' ', '-', '#']).trim();
                let label = if suffix.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {}", suffix.to_ascii_uppercase())
                };
                return (Some((sec_type.to_owned(), label)), rest.join("\n"));
            }
        }
    }

    (None, text.to_owned())
}

fn next_section_id_and_ordinal(
    section_type: &str,
    counters: &mut BTreeMap<String, usize>,
) -> (String, usize) {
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
    let ordinal = *count;
    (format!("{prefix}{ordinal}"), ordinal)
}

fn normalize_comparison_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn split_names(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split([';', '/']) {
        let cleaned = part.trim();
        if !cleaned.is_empty() {
            out.push(cleaned.to_owned());
        }
    }
    if out.is_empty() && !raw.trim().is_empty() {
        out.push(raw.trim().to_owned());
    }
    out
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

fn normalize_lang_code(raw: &str) -> String {
    let cleaned = raw.trim().to_ascii_lowercase();
    let primary = cleaned.split(['-', '_']).next().unwrap_or(&cleaned);
    match primary {
        "deutsch" | "german" | "deu" | "ger" => "de".to_owned(),
        "english" | "eng" => "en".to_owned(),
        "français" | "francais" | "french" | "fra" | "fre" => "fr".to_owned(),
        "español" | "espanol" | "spanish" | "spa" => "es".to_owned(),
        "italiano" | "italian" | "ita" => "it".to_owned(),
        other if other.len() == 2 && other.chars().all(|c| c.is_ascii_alphabetic()) => {
            other.to_owned()
        }
        _ => "en".to_owned(),
    }
}

fn fallback_title_from_filename(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = name
        .rsplit_once('.')
        .filter(|(base, ext)| !base.is_empty() && ext.len() <= 8)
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
    fn imports_standard_and_enhanced_lrc_with_id_tags_and_repeated_timestamps() {
        let lrc = "\
[ti:Summer Harbor]
[ar:Clara Sample]
[al:Coastal Echoes]
[au:Jonas Demo]
[length:03:24]
[by:SyncTool]
[offset:+150]
[#Synthetic test comment]
[00:10.00]Golden waves roll toward the shore
[00:14.50]<00:14.50>Lanterns <00:15.10>glow <00:15.70>along <00:16.20>the <00:16.80>pier
[00:20.00]
[00:25.00][01:10.00]Sing out loud into the night
[00:29.00][01:14.00]Hold the melody so bright
[00:34.00]
[00:45.00]Footsteps fading in the sand
[00:49.50]Warm wind drifting off the land
[00:55.00]
[01:20.00]
";

        let songs = import_bytes(lrc.as_bytes(), "summer.lrc").expect("import LRC");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Summer Harbor");
        assert_eq!(song.metadata.album, "Coastal Echoes");
        assert_eq!(song.musical.duration, "03:24");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Clara Sample"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "author" && c.name == "Jonas Demo"));
        assert_eq!(
            song.custom_fields.as_ref().unwrap().get("lrc_by").map(String::as_str),
            Some("SyncTool")
        );

        let sections = &song.languages["en"].sections;
        // 3 unique sections: Verse 1, Chorus (deduplicated from chained timestamps!), Verse 2
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(
            sections[0].chordpro,
            "Golden waves roll toward the shore\nLanterns glow along the pier"
        );
        assert_eq!(sections[1].id, "c1");
        assert_eq!(sections[1].section_type, "chorus");
        assert_eq!(
            sections[1].chordpro,
            "Sing out loud into the night\nHold the melody so bright"
        );
        assert_eq!(sections[2].id, "v2");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn rejects_non_lrc_inputs() {
        assert!(matches!(
            import_bytes(b"Plain text without timestamps", "plain.txt"),
            Err(LrcError::NotLrc)
        ));
        assert!(matches!(
            import_bytes(b"<?xml version=\"1.0\"?><song/>", "song.xml"),
            Err(LrcError::NotLrc)
        ));
    }
}
