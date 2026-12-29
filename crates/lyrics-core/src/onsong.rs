use std::collections::BTreeMap;

use thiserror::Error;
use uuid::Uuid;

use crate::chordpro::{create_section, is_chord_token};
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, deduplicate_categories, sanitize_slug,
};

#[derive(Debug, Error)]
pub enum OnSongError {
    #[error("Input is not valid UTF-8: {0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("Input is empty or not a valid OnSong / chords-over-lyrics document")]
    InvalidFormat,
}

/// Imports an **OnSong** file (`.onsong`, `.txt`) according to the official OnSong specification:
/// - Metadata block before the first blank line (`Name: Value`, positional Title/Artist, or `{directive: value}`).
/// - Supports `Flow:` (both shorthand `I, V1, C, V2, C, B, C` and longhand `Verse 1, Chorus`).
/// - Supports both chords-over-lyrics and inline `[Chord]` notation, `*` / `;` / `{comment:}` instructions,
///   and section headers (`Verse 1:`, `Chorus:`, `Bridge:`, etc.).
pub fn import_onsong_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, OnSongError> {
    let text = std::str::from_utf8(input)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let song = parse_onsong(text, filename)?;
    Ok(vec![song])
}

/// Imports a **generic chords-over-lyrics** song (plain-text copy & paste or `.txt` files):
/// - Does NOT consume positional title/artist lines so raw pasted chords + lyrics stay intact.
/// - Recognizes `[Verse 1]`, `[Chorus]`, `[Bridge]`, `Verse 1:`, `Chorus:`, and optional explicit
///   metadata headers (`Title:`, `Artist:`, `Key:`, `Capo:`, `Tempo:`, `Tuning:`).
/// - Converts space-aligned chord lines above lyric lines into clean inline ChordPro `[Chord]` tags.
pub fn import_chords_over_lyrics_bytes(
    input: &[u8],
    filename: &str,
) -> Result<Vec<Song>, OnSongError> {
    let text = std::str::from_utf8(input)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let song = parse_chords_over_lyrics(text, filename)?;
    Ok(vec![song])
}

/// Parses an OnSong document string into a ProjectorCraft [`Song`].
pub fn parse_onsong(text: &str, filename: &str) -> Result<Song, OnSongError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    validate_not_xml_or_json(&normalized)?;

    let lines: Vec<&str> = normalized.lines().collect();
    let mut header_end = 0usize;
    while header_end < lines.len() && lines[header_end].trim().is_empty() {
        header_end += 1;
    }
    let first_non_empty = header_end;
    while header_end < lines.len() && !lines[header_end].trim().is_empty() {
        header_end += 1;
    }

    let first_block = &lines[first_non_empty..header_end];
    let mut parsed_meta = ParsedHeaderMeta::default();
    let mut positional_lines: Vec<&str> = Vec::new();
    let mut header_consumed_first_block = false;

    // Official OnSong spec: metadata sits in the very first block before the first blank line.
    // Check whether the first block looks like metadata (or title/artist) rather than song body.
    let first_block_is_body = first_block.iter().any(|l| {
        let t = l.trim();
        is_section_heading_line(t).is_some()
            || is_chord_over_lyrics_line(t)
            || (t.contains('[') && t.contains(']') && !t.starts_with('{'))
    });

    if !first_block_is_body && !first_block.is_empty() {
        header_consumed_first_block = true;
        for &raw in first_block {
            let trimmed = raw.trim();
            if let Some((directive, value)) = parse_brace_directive(trimmed) {
                apply_onsong_meta(&mut parsed_meta, directive, value);
            } else if let Some((key, value)) = parse_colon_meta(trimmed) {
                apply_onsong_meta(&mut parsed_meta, key, value);
            } else if !trimmed.is_empty() {
                positional_lines.push(trimmed);
            }
        }
        // Per OnSong spec: untagged first line = Title, second line = Artist/Byline.
        if parsed_meta.title.is_empty() && !positional_lines.is_empty() {
            parsed_meta.title = positional_lines[0].to_owned();
        }
        if !parsed_meta
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist")
            && positional_lines.len() >= 2
        {
            push_credit(&mut parsed_meta.metadata.credits, "artist", positional_lines[1]);
        }
    }

    let body_slice = if header_consumed_first_block {
        &lines[header_end..]
    } else {
        &lines[first_non_empty..]
    };

    build_song_from_body(parsed_meta, body_slice, filename, true)
}

/// Parses generic chords-over-lyrics (plain-text copy & paste or `.txt`) into a [`Song`].
pub fn parse_chords_over_lyrics(text: &str, filename: &str) -> Result<Song, OnSongError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    validate_not_xml_or_json(&normalized)?;

    // Strip BBCode-style chord wrappers `[ch]G[/ch]` -> `G` if present in copied text.
    let cleaned = normalized.replace("[ch]", "").replace("[/ch]", "");
    let lines: Vec<&str> = cleaned.lines().collect();

    let mut parsed_meta = ParsedHeaderMeta::default();
    let mut body_start = 0usize;

    // Consume ONLY explicit known metadata lines at the very top (e.g. Title:, Artist:, Key:, Capo:, Tuning:).
    while body_start < lines.len() {
        let trimmed = lines[body_start].trim();
        if trimmed.is_empty() {
            body_start += 1;
            continue;
        }
        if let Some((directive, value)) = parse_brace_directive(trimmed) {
            if is_known_header_key(directive) {
                apply_onsong_meta(&mut parsed_meta, directive, value);
                body_start += 1;
                continue;
            }
            break;
        }
        if let Some((key, value)) = parse_colon_meta(trimmed) {
            if is_known_header_key(key) {
                apply_onsong_meta(&mut parsed_meta, key, value);
                body_start += 1;
                continue;
            }
        }
        break;
    }

    build_song_from_body(parsed_meta, &lines[body_start..], filename, false)
}

#[derive(Default)]
struct ParsedHeaderMeta {
    title: String,
    subtitle: String,
    explicit_language: Option<String>,
    notes: Vec<String>,
    flow_tokens: Vec<String>,
    metadata: Metadata,
    musical: Musical,
    custom_fields: BTreeMap<String, String>,
    ccli_number: Option<String>,
}

fn build_song_from_body(
    mut meta: ParsedHeaderMeta,
    body_lines: &[&str],
    filename: &str,
    is_onsong: bool,
) -> Result<Song, OnSongError> {
    let parsed_sections = parse_chords_over_lyrics_sections(body_lines, &mut meta);

    let resolved_title = if !meta.title.trim().is_empty() {
        meta.title.trim().to_owned()
    } else {
        let stem = filename_stem(filename);
        if !stem.is_empty() {
            stem.to_owned()
        } else {
            "Untitled Song".to_owned()
        }
    };

    // Resolve OnSong Flow: (shorthand or longhand) into canonical section IDs.
    meta.musical.default_arrangement =
        resolve_flow(&meta.flow_tokens, &parsed_sections);

    let sections: Vec<Section> = parsed_sections.into_iter().map(|s| s.section).collect();

    if sections.is_empty() && meta.title.trim().is_empty() {
        return Err(OnSongError::InvalidFormat);
    }

    if let Some(ref ccli) = meta.ccli_number {
        meta.metadata.legal_refs.push(LegalRef {
            scheme: "CCLI".to_owned(),
            value: ccli.clone(),
        });
        meta.metadata.external_refs.push(Reference {
            source: if is_onsong {
                "onsong_ccli"
            } else {
                "chords_over_lyrics_ccli"
            }
            .to_owned(),
            value: ccli.clone(),
        });
    } else if !filename.trim().is_empty() {
        meta.metadata.external_refs.push(Reference {
            source: if is_onsong {
                "onsong_file"
            } else {
                "chords_over_lyrics_file"
            }
            .to_owned(),
            value: filename.trim().to_owned(),
        });
    }

    let full_sample = format!(
        "{} {}",
        resolved_title,
        sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    );
    let default_language = meta
        .explicit_language
        .unwrap_or_else(|| detect_language(&full_sample));

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title: resolved_title.clone(),
            subtitle: meta.subtitle,
            alt_titles: Vec::new(),
            notes: meta.notes.join("\n"),
            copyright: String::new(),
            sections,
        },
    );

    meta.metadata.categories = deduplicate_categories(&meta.metadata.categories);

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug: sanitize_slug(&resolved_title),
        data_type: "song".to_owned(),
        metadata: meta.metadata,
        musical: meta.musical,
        default_language,
        languages,
        custom_fields: (!meta.custom_fields.is_empty()).then_some(meta.custom_fields),
        technical: Technical::default(),
    })
}

struct ParsedSectionEntry {
    raw_heading: String,
    section: Section,
}

fn parse_chords_over_lyrics_sections(
    body_lines: &[&str],
    meta: &mut ParsedHeaderMeta,
) -> Vec<ParsedSectionEntry> {
    let mut entries: Vec<ParsedSectionEntry> = Vec::new();
    let mut existing_sections: Vec<Section> = Vec::new();
    let mut current_heading: Option<(String, String, String)> = None;
    let mut current_lines: Vec<String> = Vec::new();
    let mut saw_any_heading = false;

    let mut idx = 0usize;
    while idx < body_lines.len() {
        let raw = body_lines[idx];
        let trimmed = raw.trim();

        // OnSong forced page break ("----")
        if trimmed == "----" || trimmed == "---" {
            idx += 1;
            continue;
        }

        if trimmed.is_empty() {
            if current_lines.last().is_some_and(|l| !l.is_empty()) {
                current_lines.push(String::new());
            }
            idx += 1;
            continue;
        }

        // Inline ChordPro directive inside body (e.g. {comment: Intro - Klavier alleine})
        if let Some((directive, value)) = parse_brace_directive(trimmed) {
            let lower = directive.to_ascii_lowercase();
            if matches!(lower.as_str(), "comment" | "c" | "comment_italic" | "ci") {
                if !value.is_empty() {
                    // Check if the next non-empty line is a section heading; if current section is empty,
                    // keep comments cleanly attached or inside the current section.
                    current_lines.push(format!("{{comment: {value}}}"));
                }
                idx += 1;
                continue;
            }
            if is_known_header_key(&lower) {
                apply_onsong_meta(meta, directive, value);
                idx += 1;
                continue;
            }
        }

        // Section heading ("Verse 1:", "Chorus:", "[Verse 1]", "[Chorus]", "Intro:", etc.)
        if let Some((section_type, label, raw_heading)) = is_section_heading_line(trimmed) {
            // Preserve any leading {comment: ...} written immediately before a section heading
            // (like `{comment: Intro - Klavier alleine}\nIntro:` in OnSong).
            let leading_comments = take_trailing_comment_only_lines(&mut current_lines);
            flush_section_entry(
                &mut entries,
                &mut existing_sections,
                current_heading.take(),
                &mut current_lines,
            );
            current_heading = Some((section_type, label, raw_heading));
            current_lines.extend(leading_comments);
            saw_any_heading = true;
            idx += 1;
            continue;
        }

        // OnSong musical instruction starting with '*' or ';' or '//'
        if let Some(instr) = parse_onsong_instruction(trimmed) {
            current_lines.push(format!("{{comment: {instr}}}"));
            idx += 1;
            continue;
        }

        // Already-bracketed ChordPro line (e.g. "[F]Alles, was dich [C/E]preisen [Dm]kann,")
        if contains_inline_chord_tag(trimmed) {
            current_lines.push(trimmed.to_owned());
            idx += 1;
            continue;
        }

        // Chords-over-lyrics detection!
        if is_chord_over_lyrics_line(raw) {
            if let Some(&next_raw) = body_lines.get(idx + 1) {
                let next_trimmed = next_raw.trim();
                let next_is_lyric = !next_trimmed.is_empty()
                    && is_section_heading_line(next_trimmed).is_none()
                    && parse_brace_directive(next_trimmed).is_none()
                    && parse_onsong_instruction(next_trimmed).is_none()
                    && !is_chord_over_lyrics_line(next_raw)
                    && !contains_inline_chord_tag(next_trimmed);
                if next_is_lyric {
                    current_lines.push(merge_chord_line_over_lyrics(raw, next_raw));
                    idx += 2;
                    continue;
                }
            }
            // Standalone chord progression (e.g. Intro / Instrumental: "F  C/E  Dm  Bb  C  F")
            current_lines.push(format_standalone_chord_line(raw));
            idx += 1;
            continue;
        }

        // Plain lyric line
        current_lines.push(trimmed.to_owned());
        idx += 1;
    }

    flush_section_entry(
        &mut entries,
        &mut existing_sections,
        current_heading.take(),
        &mut current_lines,
    );

    if !saw_any_heading && !entries.is_empty() {
        // Combine into a single raw section when no explicit section headers were present,
        // unless multiple paragraphs exist with chords — keep clean single "raw" section so user
        // can either project immediately or run Auto-Detect Sections.
        if entries.len() == 1 && entries[0].raw_heading.is_empty() {
            entries[0].section.id = "raw".to_owned();
            entries[0].section.section_type = "raw".to_owned();
            entries[0].section.label.clear();
        }
    }

    entries
}

/// If `lines` ends with one or more `{comment: ...}` lines after a blank line (or at the start
/// before any section), pulls them out so they attach to the upcoming section heading.
fn take_trailing_comment_only_lines(lines: &mut Vec<String>) -> Vec<String> {
    let mut end = lines.len();
    while end > 0 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && lines[start - 1].trim().starts_with("{comment:") {
        start -= 1;
    }
    if start == end {
        return Vec::new();
    }
    // Only pull if preceded by start-of-buffer or a blank line.
    if start == 0 || lines[start - 1].trim().is_empty() {
        let pulled: Vec<String> = lines[start..end].to_vec();
        lines.truncate(start);
        pulled
    } else {
        Vec::new()
    }
}

fn flush_section_entry(
    entries: &mut Vec<ParsedSectionEntry>,
    existing_sections: &mut Vec<Section>,
    heading: Option<(String, String, String)>,
    lines: &mut Vec<String>,
) {
    let body = trim_blank_lines(lines).join("\n");
    lines.clear();

    if let Some((section_type, label, raw_heading)) = heading {
        if body.is_empty() && section_type != "instrumental" && section_type != "intro" {
            return;
        }
        let created = create_section(&section_type, &label, &body, existing_sections);
        existing_sections.push(created.section.clone());
        entries.push(ParsedSectionEntry {
            raw_heading,
            section: created.section,
        });
    } else if !body.is_empty() {
        let created = create_section("verse", "", &body, existing_sections);
        existing_sections.push(created.section.clone());
        entries.push(ParsedSectionEntry {
            raw_heading: String::new(),
            section: created.section,
        });
    }
}

/// Detects whether a line is a pure chords-over-lyrics line (e.g. `F  C/E  Dm  Bb  C  F`).
///
/// Requires uppercase root notes (`A..=H`) on chord tokens so lowercase prose words like
/// `"a"` or `"am"` are never mistaken for chords.
pub fn is_chord_over_lyrics_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut chord_count = 0usize;
    let mut total_tokens = 0usize;

    for raw_token in trimmed.split_whitespace() {
        total_tokens += 1;
        // Allow bar lines, beat slashes, and repeat markers alongside chords.
        if matches!(raw_token, "|" | "||" | "/" | "-" | "–" | "•" | "*") {
            continue;
        }
        let stripped = raw_token.trim_matches(|c: char| matches!(c, '(' | ')' | '|' | ',' | '.'));
        if stripped.is_empty() {
            continue;
        }
        // Repeat markers like "2x" or "x2" on chord lines.
        if is_repeat_marker(stripped) {
            continue;
        }
        if is_uppercase_chord_token(stripped) {
            chord_count += 1;
        } else {
            return false;
        }
    }

    if chord_count == 0 {
        return false;
    }
    // Guard against a single uppercase English pronoun "A" on a line by itself without context,
    // while allowing real single-chord lines like "G", "Dm", "C/E", or indented "   A".
    if total_tokens == 1 && trimmed == "A" && !line.starts_with(' ') {
        return false;
    }
    true
}

fn is_uppercase_chord_token(token: &str) -> bool {
    let Some(first) = token.chars().next() else {
        return false;
    };
    if token.eq_ignore_ascii_case("N.C.") || token.eq_ignore_ascii_case("NC") {
        return true;
    }
    if !matches!(first, 'A' | 'B' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H') {
        return false;
    }
    is_chord_token(token)
}

fn is_repeat_marker(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    if let Some(rest) = lower.strip_suffix('x') {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    if let Some(rest) = lower.strip_prefix('x') {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    false
}

/// Merges a space-aligned chord line directly above a lyric line into inline ChordPro `[Chord]` tags.
///
/// Uses Unicode character column offsets (never raw byte indices) so umlauts and accented letters
/// align cleanly. Chords extending past the end of the lyric line are appended cleanly at the end.
pub fn merge_chord_line_over_lyrics(chord_line: &str, lyric_line: &str) -> String {
    let chords = extract_positioned_chords(chord_line);
    if chords.is_empty() {
        return lyric_line.trim().to_owned();
    }

    // Preserve any leading indentation offset shared by both lines by stripping only common leading spaces.
    let lyric_lead = lyric_line.chars().take_while(|&c| c == ' ').count();
    let first_chord_col = chords[0].0;
    let common_indent = lyric_lead.min(first_chord_col);

    let lyric_chars: Vec<char> = lyric_line
        .chars()
        .skip(common_indent)
        .collect::<String>()
        .trim_end()
        .chars()
        .collect();

    let mut out = String::with_capacity(lyric_line.len() + chords.len() * 6);
    let mut cursor = 0usize;

    for (raw_col, symbol) in chords {
        let col = raw_col.saturating_sub(common_indent);
        if col <= lyric_chars.len() {
            if col > cursor {
                for &ch in &lyric_chars[cursor..col] {
                    out.push(ch);
                }
                cursor = col;
            }
            out.push('[');
            out.push_str(&symbol);
            out.push(']');
        } else {
            // Flush remaining lyrics first, then append trailing chord separated by a space.
            if cursor < lyric_chars.len() {
                for &ch in &lyric_chars[cursor..] {
                    out.push(ch);
                }
                cursor = lyric_chars.len();
            }
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push('[');
            out.push_str(&symbol);
            out.push(']');
        }
    }

    if cursor < lyric_chars.len() {
        for &ch in &lyric_chars[cursor..] {
            out.push(ch);
        }
    }

    out.trim().to_owned()
}

fn extract_positioned_chords(chord_line: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = chord_line.chars().collect();
    let mut result = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        let raw: String = chars[start..i].iter().collect();
        let cleaned = raw.trim_matches(|c: char| matches!(c, '|' | ','));
        if !cleaned.is_empty() && is_uppercase_chord_token(cleaned) {
            result.push((start, cleaned.to_owned()));
        }
    }
    result
}

fn format_standalone_chord_line(chord_line: &str) -> String {
    chord_line
        .split_whitespace()
        .map(|token| {
            let cleaned = token.trim_matches(|c: char| matches!(c, '|' | ','));
            if !cleaned.is_empty() && is_uppercase_chord_token(cleaned) {
                format!("[{cleaned}]")
            } else {
                token.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn contains_inline_chord_tag(trimmed: &str) -> bool {
    let mut rest = trimmed;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else {
            break;
        };
        let inside = &after[..end];
        if is_uppercase_chord_token(inside) {
            return true;
        }
        rest = &after[end + 1..];
    }
    false
}

fn parse_onsong_instruction(trimmed: &str) -> Option<&str> {
    if let Some(rest) = trimmed.strip_prefix('*') {
        let text = rest.trim();
        if !text.is_empty() {
            return Some(text);
        }
    }
    if let Some(rest) = trimmed.strip_prefix(';') {
        let text = rest.trim();
        if !text.is_empty() {
            return Some(text);
        }
    }
    if let Some(rest) = trimmed.strip_prefix("//") {
        let text = rest.trim();
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

fn is_section_heading_line(trimmed: &str) -> Option<(String, String, String)> {
    // Form 1: Bracketed heading (common chord-sheet style): "[Verse 1]", "[Chorus]", "[Bridge]"
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if !inner.contains('[') && !inner.contains(']') && !is_uppercase_chord_token(inner.trim()) {
            if let Some((sec_type, label)) = classify_heading_text(inner) {
                return Some((sec_type, label, inner.trim().to_owned()));
            }
        }
        return None;
    }

    // Form 2: OnSong colon-terminated heading: "Verse 1:", "Chorus:", "Intro:", "Pre-Chorus:"
    if let Some(before_colon) = trimmed.strip_suffix(':') {
        let candidate = before_colon.trim();
        if !candidate.is_empty() && !candidate.contains(':') {
            if let Some((sec_type, label)) = classify_heading_text(candidate) {
                return Some((sec_type, label, candidate.to_owned()));
            }
        }
    }

    None
}

fn classify_heading_text(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().trim_end_matches(':').trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.to_ascii_lowercase();
    const PREFIXES: [(&str, &str, &str); 23] = [
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("prechorus", "pre_chorus", "Pre-Chorus"),
        ("pre chorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("postchorus", "post_chorus", "Post-Chorus"),
        ("post chorus", "post_chorus", "Post-Chorus"),
        ("instrumental", "instrumental", "Instrumental"),
        ("zwischenspiel", "instrumental", "Instrumental"),
        ("interlude", "instrumental", "Instrumental"),
        ("turnaround", "instrumental", "Instrumental"),
        ("strophe", "verse", "Verse"),
        ("refrain", "refrain", "Refrain"),
        ("schluss", "ending", "Ending"),
        ("chorus", "chorus", "Chorus"),
        ("bridge", "bridge", "Bridge"),
        ("brücke", "bridge", "Bridge"),
        ("ending", "ending", "Ending"),
        ("verse", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
        ("vers", "verse", "Verse"),
        ("coda", "coda", "Coda"),
        ("solo", "instrumental", "Instrumental"),
    ];

    for (prefix, section_type, base_label) in PREFIXES {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            if rest.is_empty()
                || rest.starts_with([' ', '-', '#'])
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let suffix = rest.trim_start_matches([' ', '-', '#']).trim();
                let words = suffix.split_whitespace().count();
                if words > 3 {
                    continue;
                }
                let label = if suffix.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {}", suffix.to_ascii_uppercase())
                };
                return Some((section_type.to_owned(), label));
            }
        }
    }

    if normalized == "tag" || normalized.starts_with("tag ") {
        let suffix = normalized.strip_prefix("tag").unwrap_or("").trim();
        if suffix.split_whitespace().count() <= 2 {
            let label = if suffix.is_empty() {
                "Tag".to_owned()
            } else {
                format!("Tag {}", suffix.to_ascii_uppercase())
            };
            return Some(("tag".to_owned(), label));
        }
    }

    None
}

/// Resolves OnSong `Flow:` tokens (shorthand `I, V1, C, V2, C, B, C` or longhand `Verse 1, Chorus`)
/// onto the parsed section IDs.
fn resolve_flow(flow_tokens: &[String], sections: &[ParsedSectionEntry]) -> Vec<String> {
    if flow_tokens.is_empty() {
        return sections.iter().map(|e| e.section.id.clone()).collect();
    }

    let mut resolved = Vec::new();
    for token in flow_tokens {
        let cleaned = token.trim();
        if cleaned.is_empty()
            || cleaned == "----"
            || (cleaned.starts_with('(') && cleaned.ends_with(')'))
        {
            continue;
        }
        let lower = cleaned.to_ascii_lowercase();

        // 1. Direct match by section ID, raw heading, or label
        if let Some(entry) = sections.iter().find(|e| {
            e.section.id.eq_ignore_ascii_case(&lower)
                || e.raw_heading.eq_ignore_ascii_case(cleaned)
                || e.section.label.eq_ignore_ascii_case(cleaned)
        }) {
            resolved.push(entry.section.id.clone());
            continue;
        }

        // 2. Single-letter / shorthand OnSong flow tokens (e.g. "I" -> i1, "C" -> c1, "B" -> b1, "V1" -> v1)
        if let Some(target_type) = map_flow_shorthand_to_type(&lower) {
            if let Some(entry) = sections
                .iter()
                .find(|e| e.section.section_type == target_type)
            {
                resolved.push(entry.section.id.clone());
                continue;
            }
        }

        // 3. Longhand heading classification fallback
        if let Some((sec_type, label)) = classify_heading_text(cleaned) {
            if let Some(entry) = sections.iter().find(|e| {
                e.section.label.eq_ignore_ascii_case(&label)
                    || e.section.section_type == sec_type
            }) {
                resolved.push(entry.section.id.clone());
            }
        }
    }

    if resolved.is_empty() {
        sections.iter().map(|e| e.section.id.clone()).collect()
    } else {
        resolved
    }
}

fn map_flow_shorthand_to_type(lower: &str) -> Option<&'static str> {
    match lower {
        "i" | "in" => Some("intro"),
        "v" => Some("verse"),
        "c" | "ch" => Some("chorus"),
        "r" | "ref" => Some("refrain"),
        "p" | "pc" | "pre" => Some("pre_chorus"),
        "b" | "br" => Some("bridge"),
        "o" | "out" => Some("outro"),
        "e" | "end" => Some("ending"),
        "t" => Some("tag"),
        "inst" | "s" => Some("instrumental"),
        _ => None,
    }
}

fn parse_brace_directive(trimmed: &str) -> Option<(&str, &str)> {
    let inner = trimmed.strip_prefix('{')?.strip_suffix('}')?;
    if inner.contains('{') || inner.contains('}') {
        return None;
    }
    if let Some((k, v)) = inner.split_once(':') {
        Some((k.trim(), v.trim()))
    } else {
        Some((inner.trim(), ""))
    }
}

fn parse_colon_meta(trimmed: &str) -> Option<(&str, &str)> {
    let (key, val) = trimmed.split_once(':')?;
    let key = key.trim();
    let val = val.trim();
    if key.is_empty() || val.is_empty() {
        return None;
    }
    // Avoid mistaking section headings ("Verse 1:") or timestamps ("3:15") for metadata.
    if key.len() > 24 || !key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '#')) {
        return None;
    }
    Some((key, val))
}

fn is_known_header_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "title"
            | "t"
            | "subtitle"
            | "st"
            | "artist"
            | "a"
            | "by"
            | "author"
            | "composer"
            | "lyricist"
            | "arranger"
            | "translator"
            | "publisher"
            | "key"
            | "k"
            | "originalkey"
            | "transposedkey"
            | "in"
            | "tempo"
            | "bpm"
            | "time"
            | "time_signature"
            | "capo"
            | "duration"
            | "flow"
            | "ccli"
            | "ccli song #"
            | "ccli #"
            | "copyright"
            | "footer"
            | "keywords"
            | "tags"
            | "topic"
            | "topics"
            | "categories"
            | "book"
            | "songbook"
            | "number"
            | "album"
            | "track"
            | "year"
            | "metadata"
            | "notes"
            | "note"
            | "language"
            | "lang"
            | "tuning"
    )
}

fn apply_onsong_meta(meta: &mut ParsedHeaderMeta, key: &str, value: &str) {
    let val = value.trim();
    if val.is_empty() {
        return;
    }
    match key.to_ascii_lowercase().as_str() {
        "title" | "t" => meta.title = val.to_owned(),
        "subtitle" | "st" => meta.subtitle = val.to_owned(),
        "artist" | "a" | "by" | "author" => push_credit(&mut meta.metadata.credits, "artist", val),
        "composer" => push_credit(&mut meta.metadata.credits, "composer", val),
        "lyricist" => push_credit(&mut meta.metadata.credits, "lyricist", val),
        "arranger" => push_credit(&mut meta.metadata.credits, "arranger", val),
        "translator" => push_credit(&mut meta.metadata.credits, "translator", val),
        "publisher" => push_credit(&mut meta.metadata.credits, "publisher", val),
        "key" | "k" | "originalkey" => meta.musical.original_key = val.to_owned(),
        "transposedkey" | "in" => meta.musical.last_played_key = val.to_owned(),
        "tempo" | "bpm" => meta.musical.bpm = val.to_owned(),
        "time" | "time_signature" => meta.musical.time_signature = val.to_owned(),
        "capo" => meta.musical.capo = normalize_capo(val),
        "duration" => meta.musical.duration = val.to_owned(),
        "flow" => {
            if val.contains(',') {
                meta.flow_tokens = val
                    .split(',')
                    .map(|t| t.trim().to_owned())
                    .filter(|t| !t.is_empty())
                    .collect();
            } else {
                meta.flow_tokens = val
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
            }
        }
        "ccli" | "ccli song #" | "ccli #" => {
            let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
            meta.ccli_number = Some(if digits.is_empty() {
                val.to_owned()
            } else {
                digits
            });
        }
        "copyright" => {
            meta.metadata.copyright = val
                .trim_start_matches('©')
                .trim_start_matches("(c)")
                .trim_start_matches("(C)")
                .trim()
                .to_owned();
        }
        "footer" => {
            meta.custom_fields
                .insert("onsong_footer".to_owned(), val.to_owned());
        }
        "keywords" | "tags" => {
            for tag in val.split([',', ';']) {
                let cleaned = tag.trim();
                if !cleaned.is_empty() {
                    push_unique_ci(&mut meta.metadata.tags, cleaned.to_owned());
                }
            }
        }
        "topic" | "topics" | "categories" => {
            for cat in val.split([',', ';']) {
                let cleaned = cat.trim();
                if !cleaned.is_empty() {
                    meta.metadata.categories.push(cleaned.to_owned());
                }
            }
        }
        "book" | "songbook" => {
            for book in val.split([',', ';']) {
                let cleaned = book.trim();
                if !cleaned.is_empty() {
                    meta.metadata.references.push(Reference {
                        source: "Book".to_owned(),
                        value: cleaned.to_owned(),
                    });
                }
            }
        }
        "number" => {
            meta.metadata.references.push(Reference {
                source: "Number".to_owned(),
                value: val.to_owned(),
            });
        }
        "album" => meta.metadata.album = val.to_owned(),
        "track" => meta.metadata.track_number = val.to_owned(),
        "year" => meta.metadata.year = val.to_owned(),
        "metadata" => {
            meta.custom_fields
                .insert("onsong_metadata".to_owned(), val.to_owned());
        }
        "tuning" => {
            meta.custom_fields
                .insert("tuning".to_owned(), val.to_owned());
        }
        "notes" | "note" => meta.notes.push(val.to_owned()),
        "language" | "lang" => meta.explicit_language = Some(normalize_lang_code(val)),
        _ => {}
    }
}

fn normalize_capo(raw: &str) -> String {
    let trimmed = raw.trim();
    // Common plain-text chord sheets often write "Capo: 2nd fret" -> "2"
    let leading_digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !leading_digits.is_empty()
        && trimmed[leading_digits.len()..]
            .to_ascii_lowercase()
            .contains("fret")
    {
        return leading_digits;
    }
    trimmed.to_owned()
}

fn validate_not_xml_or_json(normalized: &str) -> Result<(), OnSongError> {
    let trimmed = normalized.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with("<?xml")
        || trimmed.starts_with("<song")
        || trimmed.starts_with("{\"")
        || trimmed.starts_with("{\n")
    {
        return Err(OnSongError::InvalidFormat);
    }
    Ok(())
}

fn detect_language(sample: &str) -> String {
    if sample
        .chars()
        .any(|c| matches!(c, 'ä' | 'ö' | 'ü' | 'ß' | 'Ä' | 'Ö' | 'Ü'))
    {
        return "de".to_owned();
    }
    let lower = sample.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let de_hits = words
        .iter()
        .filter(|&&w| matches!(w, "und" | "der" | "die" | "das" | "wir" | "dich" | "deine"))
        .count();
    let en_hits = words
        .iter()
        .filter(|&&w| matches!(w, "the" | "and" | "you" | "your" | "we" | "our" | "with"))
        .count();
    if en_hits > de_hits {
        "en".to_owned()
    } else {
        "de".to_owned()
    }
}

fn trim_blank_lines(lines: &[String]) -> &[String] {
    let start = lines
        .iter()
        .position(|line| !line.trim().is_empty())
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .map(|idx| idx + 1)
        .unwrap_or(start);
    &lines[start..end]
}

fn push_credit(credits: &mut Vec<Credit>, role: &str, name: &str) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    if !credits
        .iter()
        .any(|c| c.role == role && c.name.eq_ignore_ascii_case(trimmed))
    {
        credits.push(Credit {
            role: role.to_owned(),
            name: trimmed.to_owned(),
            language: None,
        });
    }
}

fn push_unique_ci(list: &mut Vec<String>, candidate: String) {
    if !list
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&candidate))
    {
        list.push(candidate);
    }
}

fn normalize_lang_code(raw: &str) -> String {
    raw.trim()
        .replace('_', "-")
        .split('-')
        .next()
        .unwrap_or("en")
        .to_ascii_lowercase()
}

fn filename_stem(filename: &str) -> &str {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    for ext in [".onsong", ".chordpro", ".chopro", ".cho", ".crd", ".txt"] {
        if let Some(stem) = base.strip_suffix(ext) {
            return stem;
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chordpro::strip_chord_tags;

    #[test]
    fn imports_onsong_with_positional_header_flow_mixed_chords_and_instructions() {
        let onsong = "\
Morgenlicht über dem Tal
Example Author (2026)
Key: F
Tempo: 95
Time: 3/4
Capo: 3
Duration: 3:45
Flow: I, V1, C, V2, C, B, C
CCLI: 4000001
Copyright: 2026 Example Publishing
Keywords: Morning, Acoustic, Sample
Book: Example Songbook
Number: 12
Metadata: Arr. 2026

{comment: Intro - Piano solo}
Intro:
F       C/E     Dm      Bb      C       F

Verse 1:
F             C/E          Dm
Helles Licht scheint über uns,
Bb            F/A          Gm7     C
leise weht der Morgenwind.

Chorus:
       C7          F           Bb
Klar und weit ist dieser Tag,
        Gm7        C           F
alle Schatten weichen nun.

Verse 2:
[F]Hoch am Himmel [C/E]steht das [Dm]Licht,
[Bb]trägt uns durch die [C]neue [F]Zeit

Bridge:
*Guitars and drums enter
Dm              Bb
Singen wir gemeinsam nun! (2x)
";

        let songs =
            import_onsong_bytes(onsong.as_bytes(), "morning-light.onsong").expect("parse onsong");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Morgenlicht über dem Tal");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Example Author (2026)"));
        assert_eq!(song.musical.original_key, "F");
        assert_eq!(song.musical.bpm, "95");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(song.musical.capo, "3");
        assert_eq!(song.musical.duration, "3:45");
        assert_eq!(song.metadata.copyright, "2026 Example Publishing");
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "4000001");
        assert_eq!(song.metadata.tags, vec!["Morning", "Acoustic", "Sample"]);
        assert!(song
            .metadata
            .references
            .iter()
            .any(|r| r.source == "Book" && r.value == "Example Songbook"));
        assert!(song
            .metadata
            .references
            .iter()
            .any(|r| r.source == "Number" && r.value == "12"));
        assert_eq!(
            song.custom_fields
                .as_ref()
                .and_then(|cf| cf.get("onsong_metadata"))
                .map(String::as_str),
            Some("Arr. 2026")
        );

        // Flow shorthand I, V1, C, V2, C, B, C resolved to canonical section IDs
        assert_eq!(
            song.musical.default_arrangement,
            vec!["i1", "v1", "c1", "v2", "c1", "b1", "c1"]
        );

        let sections = &song.languages["de"].sections;
        // Intro preserves leading comment + standalone chord progression
        assert_eq!(sections[0].id, "i1");
        assert!(sections[0]
            .chordpro
            .contains("{comment: Intro - Piano solo}"));
        assert!(sections[0]
            .chordpro
            .contains("[F] [C/E] [Dm] [Bb] [C] [F]"));

        // Verse 1 merges chords-over-lyrics cleanly (including trailing chord C past line end)
        let v1_lines: Vec<&str> = sections[1].chordpro.lines().collect();
        assert_eq!(
            strip_chord_tags(v1_lines[0]),
            "Helles Licht scheint über uns,"
        );
        assert!(v1_lines[0].contains("[F]"));
        assert!(v1_lines[0].contains("[C/E]"));
        assert!(v1_lines[0].contains("[Dm]"));
        assert!(v1_lines[1].contains("[Bb]"));
        assert!(v1_lines[1].contains("[F/A]"));
        assert!(v1_lines[1].contains("[Gm7]"));
        assert!(v1_lines[1].ends_with("[C]"));

        // Verse 2 keeps already-bracketed ChordPro untouched
        assert!(sections[3]
            .chordpro
            .contains("[F]Hoch am Himmel [C/E]steht das [Dm]Licht,"));

        // Bridge converts leading '*' musical instruction into {comment: ...}
        assert!(sections[4]
            .chordpro
            .contains("{comment: Guitars and drums enter}"));
        assert!(sections[4].chordpro.contains("[Dm]Singen wir"));
    }

    #[test]
    fn imports_generic_chords_over_lyrics_copy_paste_without_header() {
        let pasted_chart = "\
[Intro]
G   D/F#   Em7   C

[Verse 1]
G              D/F#
Sunlight breaks across the hill
Em7            C
Morning echoes clear and still

[Chorus]
C          G
We sing a brand new melody
D          Em7        C
Rising up across the sea
";

        let songs =
            import_chords_over_lyrics_bytes(pasted_chart.as_bytes(), "Sunrise Over Hills.txt")
                .expect("parse generic chords-over-lyrics");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Sunrise Over Hills");
        assert_eq!(song.musical.default_arrangement, vec!["i1", "v1", "c1"]);

        let sections = &song.languages["en"].sections;
        assert_eq!(sections[0].chordpro, "[G] [D/F#] [Em7] [C]");
        assert_eq!(
            sections[1].chordpro,
            "[G]Sunlight breaks[D/F#] across the hill\n[Em7]Morning echoes [C]clear and still"
        );
        assert_eq!(
            strip_chord_tags(sections[1].chordpro.lines().next().unwrap()),
            "Sunlight breaks across the hill"
        );
        assert!(sections[2]
            .chordpro
            .contains("[D]Rising up a[Em7]cross the s[C]ea"));
    }

    #[test]
    fn rejects_xml_and_json_in_onsong_importer() {
        assert!(matches!(
            parse_onsong("<?xml version=\"1.0\"?><song/>", "x.xml"),
            Err(OnSongError::InvalidFormat)
        ));
        assert!(matches!(
            parse_chords_over_lyrics("{\"title\": \"Song\"}", "x.json"),
            Err(OnSongError::InvalidFormat)
        ));
    }
}
