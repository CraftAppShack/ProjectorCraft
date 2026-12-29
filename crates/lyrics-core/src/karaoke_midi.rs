use std::collections::{BTreeMap, HashMap};

use thiserror::Error;
use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

#[derive(Debug, Error)]
pub enum KaraokeMidiError {
    #[error("Input is not a valid Standard MIDI / Karaoke (.kar, .mid) file")]
    NotMidi,
    #[error("MIDI / Karaoke file contains no embedded lyrics")]
    NoLyricsFound,
}

/// Imports a **MIDI Karaoke (`.kar`, `.mid`, `.midi`)** file (Standard MIDI File Format 0/1/2).
///
/// Pure-Rust SMF binary parser supporting:
/// - **Tune 1000 `.kar`** conventions: `@KMIDI KARAOKE FILE`, `@T` (Title / Artist), `@L` (Language),
///   `@I` (Info/Notes), `0xFF 0x01` Text Meta Events, `/` line breaks, and `\` stanza/verse breaks.
/// - **Standard SMF Lyrics**: `0xFF 0x05` Lyric Meta Events (preferred over `0x01` when present).
/// - **Musical Metadata**: `0xFF 0x51` Set Tempo (BPM), `0xFF 0x58` Time Signature, `0xFF 0x59`
///   Key Signature, `0xFF 0x02` Copyright, and `0xFF 0x03` Track Name.
/// - **Yamaha XF Chords**: `0xFF 0x7F` Sequencer-Specific Meta Events (`43 7B 01 cr ct bn bt`)
///   decoded and injected inline as ChordPro `[Chord]` tags at their exact MIDI tick positions.
/// - Automatic Chorus deduplication for repeated stanzas.
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, KaraokeMidiError> {
    let song = parse_karaoke_midi(input, filename)?;
    Ok(vec![song])
}

#[derive(Clone, Debug)]
struct MidiTextEvent {
    tick: u64,
    order: usize,
    text: String,
}

#[derive(Clone, Debug)]
struct MidiChordEvent {
    tick: u64,
    order: usize,
    chord: String,
}

/// Parses raw Standard MIDI File (`.kar` / `.mid`) bytes into a ProjectorCraft [`Song`].
pub fn parse_karaoke_midi(input: &[u8], filename: &str) -> Result<Song, KaraokeMidiError> {
    if input.len() < 14 || &input[0..4] != b"MThd" {
        return Err(KaraokeMidiError::NotMidi);
    }
    let header_len = u32::from_be_bytes([input[4], input[5], input[6], input[7]]) as usize;
    if header_len < 6 || input.len() < 8 + header_len {
        return Err(KaraokeMidiError::NotMidi);
    }

    let mut pos = 8 + header_len;
    let mut track_index = 0usize;
    let mut event_order = 0usize;

    let mut lyric_events: Vec<MidiTextEvent> = Vec::new();
    let mut text_events: Vec<MidiTextEvent> = Vec::new();
    let mut chord_events: Vec<MidiChordEvent> = Vec::new();
    let mut tune1000_titles: Vec<String> = Vec::new();
    let mut tune1000_info: Vec<String> = Vec::new();
    let mut tune1000_lang: Option<String> = None;
    let mut is_tune1000 = false;

    let mut track0_name = String::new();
    let mut copyright = String::new();
    let mut bpm: Option<u32> = None;
    let mut time_signature: Option<String> = None;
    let mut key_signature: Option<String> = None;

    while pos + 8 <= input.len() {
        let chunk_id = &input[pos..pos + 4];
        let chunk_len =
            u32::from_be_bytes([input[pos + 4], input[pos + 5], input[pos + 6], input[pos + 7]])
                as usize;
        pos += 8;
        let chunk_end = pos.saturating_add(chunk_len).min(input.len());
        let chunk = &input[pos..chunk_end];
        pos = chunk_end;

        if chunk_id != b"MTrk" {
            continue;
        }

        let mut cursor = 0usize;
        let mut abs_tick: u64 = 0;
        let mut running_status: u8 = 0;

        while cursor < chunk.len() {
            let Some(delta) = read_vlq(chunk, &mut cursor) else {
                break;
            };
            abs_tick = abs_tick.saturating_add(delta);
            if cursor >= chunk.len() {
                break;
            }

            let status = if chunk[cursor] & 0x80 != 0 {
                let s = chunk[cursor];
                cursor += 1;
                if s < 0xF0 {
                    running_status = s;
                }
                s
            } else if running_status != 0 {
                running_status
            } else {
                break;
            };

            match status {
                0x80..=0xBF | 0xE0..=0xEF => {
                    // 2-byte channel voice message
                    cursor = cursor.saturating_add(2).min(chunk.len());
                }
                0xC0..=0xDF => {
                    // 1-byte channel voice message
                    cursor = cursor.saturating_add(1).min(chunk.len());
                }
                0xF0 | 0xF7 => {
                    // SysEx event
                    let Some(len) = read_vlq(chunk, &mut cursor) else {
                        break;
                    };
                    cursor = cursor.saturating_add(len as usize).min(chunk.len());
                }
                0xFF => {
                    // Meta event: 0xFF <meta_type> <vlq len> <payload>
                    if cursor >= chunk.len() {
                        break;
                    }
                    let meta_type = chunk[cursor];
                    cursor += 1;
                    let Some(len) = read_vlq(chunk, &mut cursor) else {
                        break;
                    };
                    let data_end = cursor.saturating_add(len as usize).min(chunk.len());
                    let data = &chunk[cursor..data_end];
                    cursor = data_end;

                    match meta_type {
                        0x01 => {
                            // Text Event (used by Tune 1000 .kar headers AND lyrics)
                            let text = decode_utf8_or_cp1252(data);
                            let trimmed = text.trim();
                            if trimmed.starts_with("@KMIDI") {
                                is_tune1000 = true;
                            } else if let Some(rest) = trimmed.strip_prefix("@T") {
                                is_tune1000 = true;
                                let val = rest.trim();
                                if !val.is_empty() {
                                    tune1000_titles.push(val.to_owned());
                                }
                            } else if let Some(rest) = trimmed.strip_prefix("@L") {
                                is_tune1000 = true;
                                let val = rest.trim();
                                if !val.is_empty() && tune1000_lang.is_none() {
                                    tune1000_lang = Some(normalize_kar_language(val));
                                }
                            } else if let Some(rest) = trimmed.strip_prefix("@I") {
                                is_tune1000 = true;
                                let val = rest.trim();
                                if !val.is_empty() {
                                    tune1000_info.push(val.to_owned());
                                }
                            } else if trimmed.starts_with("@V")
                                || trimmed.starts_with("@K")
                                || trimmed.starts_with('%')
                            {
                                // Version/header control tags (`@V0100`, `@KMIDI...`)
                            } else if !text.is_empty() {
                                text_events.push(MidiTextEvent {
                                    tick: abs_tick,
                                    order: event_order,
                                    text,
                                });
                                event_order += 1;
                            }
                        }
                        0x02 => {
                            // Copyright Notice
                            if copyright.is_empty() {
                                copyright = strip_leading_copyright_symbol(&decode_utf8_or_cp1252(data));
                            }
                        }
                        0x03 => {
                            // Sequence / Track Name
                            if track_index == 0 && track0_name.is_empty() {
                                let name = decode_utf8_or_cp1252(data).trim().to_owned();
                                if !is_generic_midi_track_name(&name) {
                                    track0_name = name;
                                }
                            }
                        }
                        0x05 => {
                            // Standard SMF Lyric Meta Event
                            let text = decode_utf8_or_cp1252(data);
                            if !text.is_empty() {
                                lyric_events.push(MidiTextEvent {
                                    tick: abs_tick,
                                    order: event_order,
                                    text,
                                });
                                event_order += 1;
                            }
                        }
                        0x2F => {
                            // End of Track
                            break;
                        }
                        0x51 if data.len() == 3 => {
                            // Set Tempo (microseconds per quarter note)
                            if bpm.is_none() {
                                let us_per_quarter = ((data[0] as u32) << 16)
                                    | ((data[1] as u32) << 8)
                                    | (data[2] as u32);
                                if us_per_quarter > 0 {
                                    let computed =
                                        (60_000_000.0 / us_per_quarter as f64).round() as u32;
                                    if (20..=300).contains(&computed) {
                                        bpm = Some(computed);
                                    }
                                }
                            }
                        }
                        0x58 if data.len() >= 2 => {
                            // Time Signature: numerator / 2^denominator
                            if time_signature.is_none() {
                                let num = data[0];
                                let denom = 1u32.checked_shl(data[1] as u32).unwrap_or(4);
                                if num > 0 && denom > 0 {
                                    time_signature = Some(format!("{num}/{denom}"));
                                }
                            }
                        }
                        0x59 if data.len() == 2 => {
                            // Key Signature: sf (-7..=7), mi (0=Major, 1=Minor)
                            if key_signature.is_none() {
                                let sf = data[0] as i8;
                                let minor = data[1] != 0;
                                key_signature = midi_key_signature_name(sf, minor).map(str::to_owned);
                            }
                        }
                        0x7F => {
                            // Sequencer-Specific: Yamaha XF Chord Event `43 7B 01 cr ct bn bt`
                            if let Some(chord) = decode_yamaha_xf_chord(data) {
                                chord_events.push(MidiChordEvent {
                                    tick: abs_tick,
                                    order: event_order,
                                    chord,
                                });
                                event_order += 1;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {
                    // System common/realtime — advance safely
                    break;
                }
            }
        }

        track_index += 1;
    }

    // Prefer standard `0x05` Lyric events; fall back to `0x01` Text events (Tune 1000 `.kar`).
    let mut chosen_events = if !lyric_events.is_empty() {
        lyric_events
    } else if is_tune1000 || !text_events.is_empty() {
        // Filter out obvious single-event sequencer banners at tick 0 if timed text exists.
        let has_later_events = text_events.iter().any(|e| e.tick > 0);
        if has_later_events {
            text_events
                .into_iter()
                .filter(|e| {
                    e.tick > 0
                        || e.text.starts_with('/')
                        || e.text.starts_with('\\')
                        || !looks_like_midi_banner(&e.text)
                })
                .collect()
        } else {
            text_events
        }
    } else {
        Vec::new()
    };

    if chosen_events.is_empty() {
        return Err(KaraokeMidiError::NoLyricsFound);
    }

    chosen_events.sort_by_key(|e| (e.tick, e.order));
    chord_events.sort_by_key(|e| (e.tick, e.order));

    // Merge lyric syllables and optional Yamaha XF chords chronologically by MIDI tick.
    let raw_song_text = assemble_karaoke_text(&chosen_events, &chord_events);
    let stanzas = split_into_stanzas(&raw_song_text);
    if stanzas.is_empty() {
        return Err(KaraokeMidiError::NoLyricsFound);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();

    if !copyright.is_empty() {
        metadata.copyright = copyright;
    }
    if let Some(val) = bpm {
        musical.bpm = val.to_string();
    }
    if let Some(ts) = time_signature {
        musical.time_signature = ts;
    }
    if let Some(ks) = key_signature {
        musical.original_key = ks;
    }

    let mut title = String::new();
    let mut notes_parts = tune1000_info;

    if let Some(first_t) = tune1000_titles.first() {
        title = first_t.clone();
    }
    if let Some(second_t) = tune1000_titles.get(1) {
        push_credit(&mut metadata.credits, "artist", second_t);
    }
    if tune1000_titles.len() > 2 {
        for extra in &tune1000_titles[2..] {
            notes_parts.push(extra.clone());
        }
    }
    if title.is_empty() && !track0_name.is_empty() {
        title = track0_name;
    }
    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    // Build sections with automatic Chorus deduplication for repeated stanzas.
    let prepared: Vec<(String, String)> = stanzas
        .into_iter()
        .map(|body| {
            let key = normalize_comparison_key(&body);
            (body, key)
        })
        .collect();

    let mut counts: HashMap<String, usize> = HashMap::new();
    for (_, key) in &prepared {
        *counts.entry(key.clone()).or_insert(0) += 1;
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for (body, key) in prepared {
        let repeated = counts.get(&key).copied().unwrap_or(0) >= 2;
        let sec_type = if repeated { "chorus" } else { "verse" };
        let dedup_key = (sec_type.to_owned(), key);

        if let Some(existing_id) = seen.get(&dedup_key) {
            arrangement.push(existing_id.clone());
            continue;
        }

        let (id, ordinal) = next_section_id_and_ordinal(sec_type, &mut type_counters);
        let label = if sec_type == "chorus" {
            if ordinal == 1 {
                "Chorus".to_owned()
            } else {
                format!("Chorus {ordinal}")
            }
        } else {
            format!("Verse {ordinal}")
        };

        seen.insert(dedup_key, id.clone());
        arrangement.push(id.clone());
        sections.push(Section {
            id,
            section_type: sec_type.to_owned(),
            label,
            chordpro: body,
        });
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
    let default_language = tune1000_lang.unwrap_or_else(|| detect_language(&sample));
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

fn assemble_karaoke_text(
    lyrics: &[MidiTextEvent],
    chords: &[MidiChordEvent],
) -> String {
    let mut out = String::new();
    let mut chord_idx = 0usize;
    let mut last_emitted_chord: Option<&str> = None;

    for lyric in lyrics {
        // Check whether this lyric starts with a stanza/line break BEFORE inserting chords at this tick.
        let mut text = lyric.text.as_str();
        while let Some(rest) = text.strip_prefix('\\') {
            if !out.is_empty() && !out.ends_with("\n\n") {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
            }
            text = rest;
        }
        while let Some(rest) = text.strip_prefix('/') {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            text = rest;
        }

        // Inject any Yamaha XF chords whose tick <= lyric.tick.
        while chord_idx < chords.len() && chords[chord_idx].tick <= lyric.tick {
            let chord_sym = chords[chord_idx].chord.as_str();
            if last_emitted_chord != Some(chord_sym) {
                out.push('[');
                out.push_str(chord_sym);
                out.push(']');
                last_emitted_chord = Some(chord_sym);
            }
            chord_idx += 1;
        }

        // Normalize embedded CR/LF/slash breaks inside the syllable payload.
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        for ch in normalized.chars() {
            match ch {
                '\\' => {
                    if !out.is_empty() && !out.ends_with("\n\n") {
                        if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push('\n');
                    }
                }
                '/' => {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
                _ => out.push(ch),
            }
        }
    }

    out
}

fn split_into_stanzas(raw: &str) -> Vec<String> {
    let mut stanzas = Vec::new();
    let mut current: Vec<String> = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                stanzas.push(std::mem::take(&mut current).join("\n"));
            }
        } else {
            current.push(trimmed.to_owned());
        }
    }
    if !current.is_empty() {
        stanzas.push(current.join("\n"));
    }
    stanzas
}

fn read_vlq(data: &[u8], cursor: &mut usize) -> Option<u64> {
    let mut value: u64 = 0;
    for _ in 0..4 {
        if *cursor >= data.len() {
            return None;
        }
        let byte = data[*cursor];
        *cursor += 1;
        value = (value << 7) | ((byte & 0x7F) as u64);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    Some(value)
}

/// Decodes Yamaha XF Chord Meta-Event payload: `43 7B 01 cr ct bn bt`.
fn decode_yamaha_xf_chord(data: &[u8]) -> Option<String> {
    if data.len() < 7 || data[0] != 0x43 || data[1] != 0x7B || data[2] != 0x01 {
        return None;
    }
    let cr = data[3];
    let ct = data[4];
    let bn = data[5];

    if cr == 0x7F {
        return Some("N.C.".to_owned());
    }

    let root = decode_xf_note(cr)?;
    let quality = decode_xf_quality(ct);

    let mut chord = format!("{root}{quality}");
    if bn != 0x7F && bn != cr {
        if let Some(bass) = decode_xf_note(bn) {
            chord.push('/');
            chord.push_str(&bass);
        }
    }
    Some(chord)
}

fn decode_xf_note(byte: u8) -> Option<String> {
    let letter = match byte & 0x0F {
        1 => "C",
        2 => "D",
        3 => "E",
        4 => "F",
        5 => "G",
        6 => "A",
        7 => "B",
        _ => return None,
    };
    let accidental = match (byte >> 4) & 0x07 {
        1 => "bb",
        2 => "b",
        3 => "",
        4 => "#",
        5 => "##",
        _ => "",
    };
    Some(format!("{letter}{accidental}"))
}

fn decode_xf_quality(ct: u8) -> &'static str {
    match ct {
        0x00 => "",
        0x01 => "6",
        0x02 => "maj7",
        0x03 => "maj7#11",
        0x04 => "add9",
        0x05 => "maj9",
        0x06 => "6/9",
        0x07 => "aug",
        0x08 => "m",
        0x09 => "m6",
        0x0A => "m7",
        0x0B => "m7b5",
        0x0C => "m(add9)",
        0x0D => "m9",
        0x0E => "m11",
        0x0F => "mMaj7",
        0x10 => "mMaj9",
        0x11 => "dim",
        0x12 => "dim7",
        0x13 => "7",
        0x14 => "7sus4",
        0x15 => "7b5",
        0x16 => "9",
        0x17 => "7#11",
        0x18 => "13",
        0x19 => "7b9",
        0x1A => "7b13",
        0x1B => "7#9",
        0x1C => "maj7#5",
        0x1D => "7#5",
        0x1E | 0x1F => "5",
        0x20 => "sus4",
        0x21 => "sus2",
        _ => "",
    }
}

fn midi_key_signature_name(sf: i8, minor: bool) -> Option<&'static str> {
    match (sf, minor) {
        (-7, false) => Some("Cb"),
        (-6, false) => Some("Gb"),
        (-5, false) => Some("Db"),
        (-4, false) => Some("Ab"),
        (-3, false) => Some("Eb"),
        (-2, false) => Some("Bb"),
        (-1, false) => Some("F"),
        (0, false) => Some("C"),
        (1, false) => Some("G"),
        (2, false) => Some("D"),
        (3, false) => Some("A"),
        (4, false) => Some("E"),
        (5, false) => Some("B"),
        (6, false) => Some("F#"),
        (7, false) => Some("C#"),
        (-7, true) => Some("Abm"),
        (-6, true) => Some("Ebm"),
        (-5, true) => Some("Bbm"),
        (-4, true) => Some("Fm"),
        (-3, true) => Some("Cm"),
        (-2, true) => Some("Gm"),
        (-1, true) => Some("Dm"),
        (0, true) => Some("Am"),
        (1, true) => Some("Em"),
        (2, true) => Some("Bm"),
        (3, true) => Some("F#m"),
        (4, true) => Some("C#m"),
        (5, true) => Some("G#m"),
        (6, true) => Some("D#m"),
        (7, true) => Some("A#m"),
        _ => None,
    }
}

fn normalize_kar_language(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with("ger") || lower.starts_with("deu") || lower == "de" {
        "de".to_owned()
    } else if lower.starts_with("eng") || lower == "en" {
        "en".to_owned()
    } else if lower.starts_with("fre") || lower.starts_with("fra") || lower == "fr" {
        "fr".to_owned()
    } else if lower.starts_with("ita") || lower == "it" {
        "it".to_owned()
    } else if lower.starts_with("spa") || lower.starts_with("esp") || lower == "es" {
        "es".to_owned()
    } else if lower.len() == 2 && lower.chars().all(|c| c.is_ascii_alphabetic()) {
        lower
    } else {
        "en".to_owned()
    }
}

fn is_generic_midi_track_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.is_empty()
        || matches!(
            lower.as_str(),
            "soft karaoke" | "words" | "lyrics" | "melody" | "untitled" | "track 1" | "tempo"
        )
}

fn looks_like_midi_banner(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.starts_with("created by")
        || lower.starts_with("generated by")
        || lower.starts_with("midi ")
        || lower.starts_with("copyright")
}

fn next_section_id_and_ordinal(
    section_type: &str,
    counters: &mut BTreeMap<String, usize>,
) -> (String, usize) {
    let prefix = if section_type == "chorus" { "c" } else { "v" };
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    let ordinal = *count;
    (format!("{prefix}{ordinal}"), ordinal)
}

fn normalize_comparison_key(text: &str) -> String {
    // Ignore ChordPro `[...]` tags when comparing stanzas for Chorus deduplication.
    let mut plain = String::with_capacity(text.len());
    let mut in_bracket = false;
    for ch in text.chars() {
        match ch {
            '[' => in_bracket = true,
            ']' if in_bracket => in_bracket = false,
            _ if !in_bracket => plain.push(ch),
            _ => {}
        }
    }
    plain
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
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

    fn push_vlq(out: &mut Vec<u8>, mut value: u64) {
        let mut buf = [0u8; 4];
        let mut count = 0usize;
        buf[count] = (value & 0x7F) as u8;
        count += 1;
        value >>= 7;
        while value > 0 {
            buf[count] = ((value & 0x7F) as u8) | 0x80;
            count += 1;
            value >>= 7;
        }
        for i in (0..count).rev() {
            out.push(buf[i]);
        }
    }

    fn meta_event(delta: u64, meta_type: u8, payload: &[u8]) -> Vec<u8> {
        let mut ev = Vec::new();
        push_vlq(&mut ev, delta);
        ev.push(0xFF);
        ev.push(meta_type);
        push_vlq(&mut ev, payload.len() as u64);
        ev.extend_from_slice(payload);
        ev
    }

    fn build_smf(tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"MThd");
        out.extend_from_slice(&6u32.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes()); // Format 1
        out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        out.extend_from_slice(&480u16.to_be_bytes()); // 480 PPQ

        for track in tracks {
            let mut full = track.clone();
            full.extend_from_slice(&meta_event(0, 0x2F, &[]));
            out.extend_from_slice(b"MTrk");
            out.extend_from_slice(&(full.len() as u32).to_be_bytes());
            out.extend_from_slice(&full);
        }
        out
    }

    #[test]
    fn imports_tune1000_kar_with_headers_cp1252_umlauts_tempo_key_and_chorus_dedup() {
        // Track 0: tempo 120 BPM (500_000 us/qtr = 0x07A120), 3/4 time (3, 2^2=4), Key of D (2 sharps, major)
        let mut track0 = Vec::new();
        track0.extend_from_slice(&meta_event(0, 0x02, b"(c) 2025 Beispiel Musik"));
        track0.extend_from_slice(&meta_event(0, 0x51, &[0x07, 0xA1, 0x20]));
        track0.extend_from_slice(&meta_event(0, 0x58, &[3, 2, 24, 8]));
        track0.extend_from_slice(&meta_event(0, 0x59, &[2, 0]));

        // Track 1: Tune 1000 Soft Karaoke header + CP1252 German syllables
        let mut track1 = Vec::new();
        track1.extend_from_slice(&meta_event(0, 0x01, b"@KMIDI KARAOKE FILE"));
        track1.extend_from_slice(&meta_event(0, 0x01, b"@V0100"));
        track1.extend_from_slice(&meta_event(0, 0x01, b"@LGERM"));
        track1.extend_from_slice(&meta_event(0, 0x01, b"@TMorgenlied am See"));
        track1.extend_from_slice(&meta_event(0, 0x01, b"@TClara Muster"));
        track1.extend_from_slice(&meta_event(0, 0x01, b"@ILive Begleitung"));

        // Verse 1 (`\` starts stanza, `/` starts line 2; 0xFC = ü in CP1252)
        track1.extend_from_slice(&meta_event(480, 0x01, b"\\Fr\xfc"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"her "));
        track1.extend_from_slice(&meta_event(240, 0x01, b"Mor"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"gen"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"/hel"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"les Licht"));

        // Chorus (first time)
        track1.extend_from_slice(&meta_event(480, 0x01, b"\\Sin"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"ge "));
        track1.extend_from_slice(&meta_event(240, 0x01, b"froh"));

        // Verse 2
        track1.extend_from_slice(&meta_event(480, 0x01, b"\\Neu"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"er Tag"));

        // Chorus (repeated -> deduplicated!)
        track1.extend_from_slice(&meta_event(480, 0x01, b"\\Sin"));
        track1.extend_from_slice(&meta_event(240, 0x01, b"ge "));
        track1.extend_from_slice(&meta_event(240, 0x01, b"froh"));

        let smf = build_smf(&[track0, track1]);
        let songs = import_bytes(&smf, "morgenlied.kar").expect("import .kar");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.musical.bpm, "120");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(song.musical.original_key, "D");
        assert_eq!(song.metadata.copyright, "2025 Beispiel Musik");
        assert_eq!(song.metadata.credits[0].role, "artist");
        assert_eq!(song.metadata.credits[0].name, "Clara Muster");

        let layer = &song.languages["de"];
        assert_eq!(layer.title, "Morgenlied am See");
        assert_eq!(layer.notes, "Live Begleitung");
        assert_eq!(layer.sections.len(), 3);
        assert_eq!(layer.sections[0].chordpro, "Früher Morgen\nhelles Licht");
        assert_eq!(layer.sections[1].section_type, "chorus");
        assert_eq!(layer.sections[1].chordpro, "Singe froh");
        assert_eq!(layer.sections[2].chordpro, "Neuer Tag");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn imports_smf_mid_with_lyric_events_and_yamaha_xf_chords() {
        let mut track0 = Vec::new();
        track0.extend_from_slice(&meta_event(0, 0x03, b"Harbor Melody"));
        // Yamaha XF Chords:
        // Tick 480: G major (`0x35`, `0x00`, `0x7F`, `0x00`)
        track0.extend_from_slice(&meta_event(480, 0x7F, &[0x43, 0x7B, 0x01, 0x35, 0x00, 0x7F, 0x00]));
        // Tick 960: D/F# (`0x32` D, `0x00` maj, `0x44` F# bass, `0x00`)
        track0.extend_from_slice(&meta_event(480, 0x7F, &[0x43, 0x7B, 0x01, 0x32, 0x00, 0x44, 0x00]));
        // Tick 1440: Em7 (`0x33` E, `0x0A` m7, `0x7F`, `0x00`)
        track0.extend_from_slice(&meta_event(480, 0x7F, &[0x43, 0x7B, 0x01, 0x33, 0x0A, 0x7F, 0x00]));

        let mut track1 = Vec::new();
        track1.extend_from_slice(&meta_event(480, 0x05, b"Sail "));
        track1.extend_from_slice(&meta_event(240, 0x05, b"away "));
        track1.extend_from_slice(&meta_event(240, 0x05, b"across "));
        track1.extend_from_slice(&meta_event(480, 0x05, b"the bay"));

        let smf = build_smf(&[track0, track1]);
        let songs = import_bytes(&smf, "harbor.mid").expect("import .mid with XF chords");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.languages["en"].title, "Harbor Melody");
        assert_eq!(
            song.languages["en"].sections[0].chordpro,
            "[G]Sail away [D/F#]across [Em7]the bay"
        );
    }

    #[test]
    fn rejects_non_midi_and_instrumental_midi_without_lyrics() {
        assert!(matches!(
            import_bytes(b"Not a MIDI file", "song.mid"),
            Err(KaraokeMidiError::NotMidi)
        ));

        // Valid MIDI with only tempo event and no lyrics
        let empty_smf = build_smf(&[meta_event(0, 0x51, &[0x07, 0xA1, 0x20])]);
        assert!(matches!(
            import_bytes(&empty_smf, "instrumental.mid"),
            Err(KaraokeMidiError::NoLyricsFound)
        ));
    }
}
