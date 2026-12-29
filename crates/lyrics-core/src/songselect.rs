use std::collections::BTreeMap;

use thiserror::Error;
use uuid::Uuid;

use crate::chordpro::{create_section, parse_explicit_sections};
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, deduplicate_categories, sanitize_slug,
};

#[derive(Debug, Error)]
pub enum SongSelectError {
    #[error("CCLI SongSelect file is not valid UTF-8: {0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("Input is not a CCLI SongSelect ChordPro document")]
    NotChordPro,
}

/// Imports a CCLI SongSelect ChordPro file (`.txt`, `.cho`, `.chopro`, `.chordpro`, `.pro`)
/// into a ProjectorCraft [`Song`].
///
/// Handles CCLI-specific directives (`{ccli}`, `{ccli_license}`, `{footer}`, `{time}`,
/// `{comment: VERS 1}` section markers), trailing CCLI legal footer blocks, and SongSelect's
/// sheet-music chord-alignment spacing / syllable hyphens.
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, SongSelectError> {
    let text = std::str::from_utf8(input)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let song = parse_songselect_chordpro(text, filename)?;
    Ok(vec![song])
}

/// Parses a CCLI SongSelect ChordPro document string into a ProjectorCraft [`Song`].
pub fn parse_songselect_chordpro(text: &str, filename: &str) -> Result<Song, SongSelectError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_start = normalized.trim_start();
    if trimmed_start.is_empty()
        || trimmed_start.starts_with("<?xml")
        || trimmed_start.starts_with("<song")
        || trimmed_start.starts_with("{\"")
        || trimmed_start.starts_with("{\n")
    {
        return Err(SongSelectError::NotChordPro);
    }

    let raw_lines: Vec<&str> = normalized.lines().collect();
    let (content_lines, trailing_footer) = strip_trailing_ccli_footer(&raw_lines);

    let mut title = String::new();
    let mut subtitle = String::new();
    let mut explicit_language: Option<String> = None;
    let mut notes = Vec::new();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut custom_fields: BTreeMap<String, String> = BTreeMap::new();
    let mut ccli_song_number: Option<String> = None;
    let mut ccli_license: Option<String> = None;
    let mut ccli_footer: Option<String> = None;

    let mut body_lines: Vec<String> = Vec::new();
    let mut has_any_chordpro_marker = false;
    let mut has_explicit_environments = false;

    for &line in content_lines {
        let trimmed = line.trim();
        if let Some((directive, value)) = parse_directive_line(trimmed) {
            let key = directive.to_ascii_lowercase();
            match key.as_str() {
                "title" | "t" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        title = value.to_owned();
                    }
                }
                "subtitle" | "st" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        subtitle = value.to_owned();
                    }
                }
                "artist" | "a" | "author" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        push_credit(&mut metadata.credits, "artist", value);
                    }
                }
                "composer" | "music" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        push_credit(&mut metadata.credits, "composer", value);
                    }
                }
                "lyricist" | "words" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        push_credit(&mut metadata.credits, "lyricist", value);
                    }
                }
                "arranger" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        push_credit(&mut metadata.credits, "arranger", value);
                    }
                }
                "translator" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        push_credit(&mut metadata.credits, "translator", value);
                    }
                }
                "publisher" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        push_credit(&mut metadata.credits, "publisher", value);
                    }
                }
                "key" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        musical.original_key = value.to_owned();
                    }
                }
                "time" | "time_signature" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        musical.time_signature = value.to_owned();
                    }
                }
                "tempo" | "bpm" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        musical.bpm = value.to_owned();
                    }
                }
                "capo" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        musical.capo = value.to_owned();
                    }
                }
                "duration" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        musical.duration = value.to_owned();
                    }
                }
                "album" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        metadata.album = value.to_owned();
                    }
                }
                "track" | "track_number" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        metadata.track_number = value.to_owned();
                    }
                }
                "year" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        metadata.year = value.to_owned();
                    }
                }
                "copyright" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        metadata.copyright = strip_leading_copyright_symbol(value);
                    }
                }
                "ccli" | "ccli_song" | "ccli_song_number" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        ccli_song_number = Some(extract_ccli_number(value));
                    }
                }
                "ccli_license" | "ccli_licence" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        ccli_license = Some(value.to_owned());
                    }
                }
                "footer" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        // Some SongSelect variants embed "CCLI Song # 12345" inside {footer: ...}.
                        if ccli_song_number.is_none() {
                            if let Some(num) = parse_ccli_song_line(value) {
                                ccli_song_number = Some(num);
                            }
                        }
                        ccli_footer = Some(value.to_owned());
                    }
                }
                "language" | "lang" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        explicit_language = Some(normalize_lang_code(value));
                    }
                }
                "keywords" | "tags" => {
                    has_any_chordpro_marker = true;
                    for tag in value.split([',', ';']) {
                        let cleaned = tag.trim();
                        if !cleaned.is_empty() {
                            push_unique_ci(&mut metadata.tags, cleaned.to_owned());
                        }
                    }
                }
                "themes" | "categories" | "category" => {
                    has_any_chordpro_marker = true;
                    for cat in value.split([',', ';']) {
                        let cleaned = cat.trim();
                        if !cleaned.is_empty() {
                            metadata.categories.push(cleaned.to_owned());
                        }
                    }
                }
                "notes" | "note" => {
                    has_any_chordpro_marker = true;
                    if !value.is_empty() {
                        notes.push(value.to_owned());
                    }
                }
                "meta" => {
                    has_any_chordpro_marker = true;
                    if let Some((meta_key, meta_val)) = value.split_once(char::is_whitespace) {
                        apply_generic_meta(
                            meta_key.trim(),
                            meta_val.trim(),
                            &mut title,
                            &mut subtitle,
                            &mut explicit_language,
                            &mut metadata,
                            &mut musical,
                            &mut ccli_song_number,
                            &mut ccli_license,
                            &mut ccli_footer,
                        );
                    }
                }
                "start_of_verse" | "sov" | "start_of_chorus" | "soc" | "start_of_bridge"
                | "sob" | "start_of_tab" | "sot" | "start_of_grid" | "sog" | "end_of_verse"
                | "eov" | "end_of_chorus" | "eoc" | "end_of_bridge" | "eob" | "end_of_tab"
                | "eot" | "end_of_grid" | "eog" => {
                    has_any_chordpro_marker = true;
                    has_explicit_environments = true;
                    body_lines.push(trimmed.to_owned());
                }
                "comment" | "c" | "comment_italic" | "ci" | "comment_box" | "cb" => {
                    has_any_chordpro_marker = true;
                    body_lines.push(trimmed.to_owned());
                }
                _ => {
                    // Keep unrecognized directives out of lyric noise unless it's inline.
                }
            }
            continue;
        }

        if line.contains('[') && line.contains(']') {
            has_any_chordpro_marker = true;
        }
        body_lines.push(clean_songselect_lyric_line(line));
    }

    // Apply fallback values parsed from the trailing CCLI legal footer block.
    if ccli_song_number.is_none() {
        ccli_song_number = trailing_footer.ccli_song_number;
    }
    if ccli_license.is_none() {
        ccli_license = trailing_footer.ccli_license;
    }
    if metadata.copyright.is_empty() {
        if let Some(copyright) = trailing_footer.copyright {
            metadata.copyright = copyright;
        }
    }
    if ccli_footer.is_none() {
        ccli_footer = trailing_footer.footer_text;
    }

    if !has_any_chordpro_marker && ccli_song_number.is_none() {
        return Err(SongSelectError::NotChordPro);
    }

    if let Some(ref ccli_num) = ccli_song_number {
        if !ccli_num.is_empty() {
            metadata.legal_refs.push(LegalRef {
                scheme: "CCLI".to_owned(),
                value: ccli_num.clone(),
            });
            metadata.external_refs.push(Reference {
                source: "ccli_songselect".to_owned(),
                value: ccli_num.clone(),
            });
        }
    } else if !filename.trim().is_empty() {
        metadata.external_refs.push(Reference {
            source: "ccli_songselect_file".to_owned(),
            value: filename.trim().to_owned(),
        });
    }

    if let Some(license) = ccli_license.filter(|value| !value.trim().is_empty()) {
        custom_fields.insert("ccli_license".to_owned(), license);
    }
    if let Some(footer) = ccli_footer.filter(|value| !value.trim().is_empty()) {
        custom_fields.insert("ccli_footer".to_owned(), footer);
    }

    let (sections, arrangement) = if has_explicit_environments {
        let joined = trim_blank_edges(&body_lines).join("\n");
        let parsed = parse_explicit_sections(&joined);
        (parsed.sections, parsed.arrangement)
    } else {
        parse_songselect_comment_sections(&body_lines)
    };

    musical.default_arrangement = arrangement;

    let resolved_title = if title.trim().is_empty() {
        filename_stem(filename).to_owned()
    } else {
        title
    };

    let default_language = explicit_language.unwrap_or_else(|| {
        detect_songselect_language(&resolved_title, &body_lines, &normalized)
    });

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title: resolved_title.clone(),
            subtitle,
            alt_titles: Vec::new(),
            notes: notes.join("\n"),
            copyright: String::new(),
            sections,
        },
    );

    metadata.categories = deduplicate_categories(&metadata.categories);

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug: sanitize_slug(&resolved_title),
        data_type: "song".to_owned(),
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: (!custom_fields.is_empty()).then_some(custom_fields),
        technical: Technical::default(),
    })
}

#[derive(Default)]
struct TrailingCcliFooter {
    ccli_song_number: Option<String>,
    ccli_license: Option<String>,
    copyright: Option<String>,
    footer_text: Option<String>,
}

/// Detects and strips the plain-text CCLI legal block SongSelect appends at the bottom of exports:
/// ```text
/// CCLI Song # 4334482
/// © Words: Public Domain | Music: Public Domain
/// For use solely with the SongSelect® Terms of Use. All rights reserved. www.ccli.com
/// ```
fn strip_trailing_ccli_footer<'a>(lines: &'a [&'a str]) -> (&'a [&'a str], TrailingCcliFooter) {
    let mut end = lines.len();
    while end > 0 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    if end == 0 {
        return (&lines[..0], TrailingCcliFooter::default());
    }

    // Find the start of the final non-empty paragraph.
    let mut block_start = end;
    while block_start > 0 && !lines[block_start - 1].trim().is_empty() {
        block_start -= 1;
    }

    let trailing_block = &lines[block_start..end];
    let looks_like_ccli_footer = trailing_block.iter().any(|line| {
        let lower = line.trim().to_ascii_lowercase();
        lower.starts_with("ccli song")
            || lower.starts_with("ccli-lied")
            || lower.starts_with("ccli lied")
            || lower.starts_with("ccli #")
            || lower.contains("songselect")
            || lower.contains("www.ccli.com")
            || lower.starts_with("ccli license")
            || lower.starts_with("ccli-lizenz")
    });

    if !looks_like_ccli_footer {
        return (&lines[..end], TrailingCcliFooter::default());
    }

    let mut extracted = TrailingCcliFooter::default();
    let mut footer_lines = Vec::new();
    for &line in trailing_block {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(num) = parse_ccli_song_line(trimmed) {
            extracted.ccli_song_number = Some(num);
        } else if let Some(lic) = parse_ccli_license_line(trimmed) {
            extracted.ccli_license = Some(lic);
        } else if trimmed.starts_with('©')
            || trimmed.to_ascii_lowercase().starts_with("(c)")
            || trimmed.to_ascii_lowercase().starts_with("copyright")
        {
            extracted.copyright = Some(strip_leading_copyright_symbol(trimmed));
        } else {
            footer_lines.push(trimmed);
        }
    }
    if !footer_lines.is_empty() {
        extracted.footer_text = Some(footer_lines.join(" "));
    }

    let mut trimmed_end = block_start;
    while trimmed_end > 0 && lines[trimmed_end - 1].trim().is_empty() {
        trimmed_end -= 1;
    }

    (&lines[..trimmed_end], extracted)
}

fn parse_ccli_song_line(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let is_song_line = lower.starts_with("ccli song")
        || lower.starts_with("ccli-lied")
        || lower.starts_with("ccli lied")
        || lower.starts_with("ccli #");
    if !is_song_line {
        return None;
    }
    let digits = extract_ccli_number(line);
    (!digits.is_empty()).then_some(digits)
}

fn parse_ccli_license_line(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let is_license_line = lower.starts_with("ccli license")
        || lower.starts_with("ccli licence")
        || lower.starts_with("ccli-lizenz")
        || lower.starts_with("ccli lizenz");
    if !is_license_line {
        return None;
    }
    let digits = extract_ccli_number(line);
    (!digits.is_empty()).then_some(digits)
}

fn extract_ccli_number(raw: &str) -> String {
    let digits: String = raw.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        raw.trim().to_owned()
    } else {
        digits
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

fn parse_directive_line(trimmed: &str) -> Option<(&str, &str)> {
    let inner = trimmed.strip_prefix('{')?.strip_suffix('}')?;
    if inner.contains('}') || inner.contains('{') {
        return None;
    }
    if let Some((name, value)) = inner.split_once(':') {
        Some((name.trim(), value.trim()))
    } else {
        Some((inner.trim(), ""))
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_generic_meta(
    key: &str,
    value: &str,
    title: &mut String,
    subtitle: &mut String,
    explicit_language: &mut Option<String>,
    metadata: &mut Metadata,
    musical: &mut Musical,
    ccli_song_number: &mut Option<String>,
    ccli_license: &mut Option<String>,
    ccli_footer: &mut Option<String>,
) {
    if value.is_empty() {
        return;
    }
    match key.to_ascii_lowercase().as_str() {
        "title" => *title = value.to_owned(),
        "subtitle" => *subtitle = value.to_owned(),
        "artist" | "author" => push_credit(&mut metadata.credits, "artist", value),
        "composer" => push_credit(&mut metadata.credits, "composer", value),
        "lyricist" => push_credit(&mut metadata.credits, "lyricist", value),
        "arranger" => push_credit(&mut metadata.credits, "arranger", value),
        "publisher" => push_credit(&mut metadata.credits, "publisher", value),
        "key" => musical.original_key = value.to_owned(),
        "time" | "time_signature" => musical.time_signature = value.to_owned(),
        "tempo" | "bpm" => musical.bpm = value.to_owned(),
        "capo" => musical.capo = value.to_owned(),
        "duration" => musical.duration = value.to_owned(),
        "album" => metadata.album = value.to_owned(),
        "track" | "track_number" => metadata.track_number = value.to_owned(),
        "year" => metadata.year = value.to_owned(),
        "copyright" => metadata.copyright = strip_leading_copyright_symbol(value),
        "ccli" | "ccli_song" => *ccli_song_number = Some(extract_ccli_number(value)),
        "ccli_license" | "ccli_licence" => *ccli_license = Some(value.to_owned()),
        "footer" => *ccli_footer = Some(value.to_owned()),
        "language" | "lang" => *explicit_language = Some(normalize_lang_code(value)),
        _ => {}
    }
}

/// Parses CCLI SongSelect sections delimited by `{comment: VERS 1}`, `{comment: CHORUS}`, etc.
fn parse_songselect_comment_sections(lines: &[String]) -> (Vec<Section>, Vec<String>) {
    let mut sections: Vec<Section> = Vec::new();
    let mut current_heading: Option<(String, String)> = None;
    let mut current_lines: Vec<String> = Vec::new();
    let mut saw_any_heading = false;

    for line in lines {
        let trimmed = line.trim();
        if let Some((directive, value)) = parse_directive_line(trimmed) {
            if matches!(
                directive.to_ascii_lowercase().as_str(),
                "comment" | "c" | "comment_italic" | "ci" | "comment_box" | "cb"
            ) {
                if let Some((section_type, label)) = classify_songselect_heading(value) {
                    flush_songselect_section(
                        &mut sections,
                        current_heading.take(),
                        &mut current_lines,
                    );
                    current_heading = Some((section_type, label));
                    saw_any_heading = true;
                    continue;
                }
            }
        }
        current_lines.push(line.clone());
    }

    flush_songselect_section(&mut sections, current_heading.take(), &mut current_lines);

    if !saw_any_heading {
        let raw_body = trim_blank_edges(lines).join("\n");
        if raw_body.is_empty() {
            return (Vec::new(), Vec::new());
        }
        return (
            vec![Section {
                id: "raw".to_owned(),
                section_type: "raw".to_owned(),
                label: String::new(),
                chordpro: raw_body,
            }],
            vec!["raw".to_owned()],
        );
    }

    let arrangement = sections.iter().map(|s| s.id.clone()).collect();
    (sections, arrangement)
}

fn flush_songselect_section(
    sections: &mut Vec<Section>,
    heading: Option<(String, String)>,
    lines: &mut Vec<String>,
) {
    let body = trim_blank_edges(lines).join("\n");
    lines.clear();

    if let Some((section_type, label)) = heading {
        if body.is_empty() && section_type != "instrumental" {
            return;
        }
        let created = create_section(&section_type, &label, &body, sections);
        sections.push(created.section);
    } else if !body.is_empty() {
        let created = create_section("verse", "", &body, sections);
        sections.push(created.section);
    }
}

/// Classifies CCLI SongSelect `{comment: ...}` section headers into `(section_type, clean_label)`.
/// Returns `None` for normal performance comments (e.g. `{comment: Play softly}`).
fn classify_songselect_heading(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().trim_end_matches(':').trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.to_ascii_lowercase();
    let (prefix, rest) = split_heading_prefix(&normalized)?;

    let (section_type, base_label) = match prefix {
        "verse" | "vers" | "strophe" => ("verse", "Verse"),
        "pre-chorus" | "prechorus" | "pre chorus" => ("pre_chorus", "Pre-Chorus"),
        "post-chorus" | "postchorus" | "post chorus" => ("post_chorus", "Post-Chorus"),
        "chorus" => ("chorus", "Chorus"),
        "refrain" => ("refrain", "Refrain"),
        "bridge" | "brücke" | "bruecke" => ("bridge", "Bridge"),
        "intro" => ("intro", "Intro"),
        "outro" => ("outro", "Outro"),
        "ending" | "schluss" => ("ending", "Ending"),
        "coda" => ("coda", "Coda"),
        "tag" => ("tag", "Tag"),
        "instrumental" | "interlude" | "zwischenspiel" | "solo" | "turnaround" => {
            ("instrumental", "Instrumental")
        }
        "misc" | "vamp" => ("custom", "Misc"),
        _ => return None,
    };

    // Only treat as a section heading if the remainder is empty or a short identifier (e.g. "1", "2a", "1 & 2").
    let rest_trimmed = rest.trim();
    if !rest_trimmed.is_empty() {
        let word_count = rest_trimmed.split_whitespace().count();
        let looks_like_id = word_count <= 3
            && rest_trimmed.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '&' | '/' | '(' | ')')
            });
        if !looks_like_id {
            return None;
        }
    }

    let label = if rest_trimmed.is_empty() {
        base_label.to_owned()
    } else {
        format!("{base_label} {}", rest_trimmed.to_ascii_uppercase())
    };
    Some((section_type.to_owned(), label))
}

fn split_heading_prefix(normalized: &str) -> Option<(&'static str, &str)> {
    const PREFIXES: [&str; 24] = [
        "pre-chorus",
        "prechorus",
        "pre chorus",
        "post-chorus",
        "postchorus",
        "post chorus",
        "instrumental",
        "zwischenspiel",
        "interlude",
        "turnaround",
        "strophe",
        "refrain",
        "schluss",
        "bruecke",
        "brücke",
        "chorus",
        "bridge",
        "ending",
        "verse",
        "intro",
        "outro",
        "vers",
        "coda",
        "solo",
    ];
    for prefix in PREFIXES {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            if rest.is_empty() || rest.starts_with([' ', '-', ':', '#']) || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return Some((prefix, rest.trim_start_matches([' ', '-', ':', '#'])));
            }
        }
    }
    for prefix in ["tag", "misc", "vamp"] {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            if rest.is_empty() || rest.starts_with([' ', '-', ':', '#']) || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return Some((prefix, rest.trim_start_matches([' ', '-', ':', '#'])));
            }
        }
    }
    None
}

/// Cleans SongSelect's fixed-width sheet-music spacing and chord-split syllable hyphens
/// while preserving every `[Chord]` tag at its exact musical syllable position.
///
/// Examples:
/// - `[F]Großer Gott wir [C]loben      [F]dich ` → `[F]Großer Gott wir [C]loben [F]dich`
/// - `[F]Herr    [A7/E]wir  [Dm]preisen    [F/A]dei  [Bb]- ne [F/C]Stär - [C]ke `
///   → `[F]Herr [A7/E]wir [Dm]preisen [F/A]dei[Bb]ne [F/C]Stär[C]ke`
/// - `[Bb]So bleibst [F]du  [C7]  [Dm]in  [Gm/Bb]E  [F/C]-  [C]wig - [F]keit `
///   → `[Bb]So bleibst [F]du [C7] [Dm]in [Gm/Bb]E[F/C][C]wig[F]keit`
pub fn clean_songselect_lyric_line(line: &str) -> String {
    #[derive(Debug, Clone)]
    enum Token {
        Chord(String),
        Text(String),
    }

    // 1. Tokenize into [Chord] and Text segments, collapsing repeated spaces inside Text.
    let mut tokens: Vec<Token> = Vec::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        if let Some(start) = rest.find('[') {
            if start > 0 {
                tokens.push(Token::Text(collapse_spaces(&rest[..start])));
            }
            if let Some(end_rel) = rest[start..].find(']') {
                let end = start + end_rel + 1;
                tokens.push(Token::Chord(rest[start..end].to_owned()));
                rest = &rest[end..];
            } else {
                tokens.push(Token::Text(collapse_spaces(&rest[start..])));
                break;
            }
        } else {
            tokens.push(Token::Text(collapse_spaces(rest)));
            break;
        }
    }

    // 2. Rejoin SongSelect chord-split syllable hyphens:
    //    Pattern A: Text("...dei ") + Chord("[Bb]") + Text("- ne...")
    //               -> Text("...dei") + Chord("[Bb]") + Text("ne...")
    //    Pattern B: Text("...Stär - ") + Chord("[C]") + Text("ke...")
    //               -> Text("...Stär") + Chord("[C]") + Text("ke...")
    //    Pattern C: Text("...E ") + Chord("[F/C]") + Text("- ") + Chord("[C]") + Text("wig...")
    //               -> Text("...E") + Chord("[F/C]") + Chord("[C]") + Text("wig...")
    let mut i = 0;
    while i < tokens.len() {
        let is_hyphen_only_after_chord = matches!(&tokens[i], Token::Text(t) if t.trim() == "-")
            && i > 0
            && matches!(&tokens[i - 1], Token::Chord(_));

        if is_hyphen_only_after_chord {
            // Strip trailing space from the text preceding the chord (if any).
            if i >= 2 {
                if let Token::Text(prev_text) = &mut tokens[i - 2] {
                    let trimmed_end = prev_text.trim_end().len();
                    prev_text.truncate(trimmed_end);
                }
            }
            tokens.remove(i);
            continue;
        }

        // Pattern A: Text ending with word char + space before Chord, followed by Text starting with "- " or "-"
        if matches!(&tokens[i], Token::Chord(_)) {
            let next_starts_with_hyphen = i + 1 < tokens.len()
                && matches!(&tokens[i + 1], Token::Text(t) if t.trim_start().starts_with('-'));
            if next_starts_with_hyphen {
                if let Token::Text(next_text) = &mut tokens[i + 1] {
                    let stripped = next_text
                        .trim_start()
                        .strip_prefix('-')
                        .unwrap_or(next_text)
                        .trim_start()
                        .to_owned();
                    *next_text = stripped;
                }
                if i > 0 {
                    if let Token::Text(prev_text) = &mut tokens[i - 1] {
                        let trimmed_end = prev_text.trim_end().len();
                        prev_text.truncate(trimmed_end);
                    }
                }
            }

            // Pattern B: Text before Chord ending with " - " or " -" (syllable hyphen before chord)
            let prev_ends_with_hyphen = i > 0
                && matches!(&tokens[i - 1], Token::Text(t) if {
                    let s = t.trim_end();
                    s.ends_with(" -") || s == "-"
                });
            if prev_ends_with_hyphen {
                if let Token::Text(prev_text) = &mut tokens[i - 1] {
                    let trimmed = prev_text.trim_end();
                    let without_hyphen = trimmed
                        .strip_suffix('-')
                        .unwrap_or(trimmed)
                        .trim_end()
                        .to_owned();
                    *prev_text = without_hyphen;
                }
                if i + 1 < tokens.len() {
                    if let Token::Text(next_text) = &mut tokens[i + 1] {
                        let stripped = next_text.trim_start().to_owned();
                        *next_text = stripped;
                    }
                }
            }
        }

        i += 1;
    }

    let mut out = String::new();
    for token in tokens {
        match token {
            Token::Chord(c) => out.push_str(&c),
            Token::Text(t) => out.push_str(&t),
        }
    }
    out.trim().to_owned()
}

fn collapse_spaces(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn trim_blank_edges(lines: &[String]) -> &[String] {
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

fn detect_songselect_language(title: &str, body_lines: &[String], full_text: &str) -> String {
    let lower = full_text.to_ascii_lowercase();
    let has_german_chars = full_text
        .chars()
        .any(|c| matches!(c, 'ä' | 'ö' | 'ü' | 'ß' | 'Ä' | 'Ö' | 'Ü'));
    let has_german_heading = lower.contains("{comment: vers")
        || lower.contains("{comment: strophe")
        || lower.contains("{comment: brücke")
        || lower.contains("{comment: schluss")
        || lower.contains("ccli-lied");
    if has_german_chars || has_german_heading || title.chars().any(|c| matches!(c, 'ä' | 'ö' | 'ü' | 'ß')) {
        return "de".to_owned();
    }
    if body_lines
        .iter()
        .any(|l| l.to_ascii_lowercase().contains("{comment: verse"))
        || lower.contains("ccli song #")
    {
        return "en".to_owned();
    }
    "de".to_owned()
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
    for ext in [".chordpro", ".chopro", ".cho", ".pro", ".txt"] {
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

    const SYNTHETIC_GERMAN_SONGSELECT: &str = "\
{title: Morgenlicht am Horizont}\r\n\
{artist: Example Author, Second Author}\r\n\
{key: F}\r\n\
{time: 3/4}\r\n\
{ccli_license: }\r\n\
{ccli: 2000001}\r\n\
{copyright: Words: Example Words | Music: Example Music}\r\n\
{footer: For use solely with the Example Terms of Use. www.ccli.com}\r\n\
\r\n\
{comment: VERS 1}\r\n\
[F]Morgenlicht scheint [C]über      [F]uns \r\n\
[F]Sonne    [A7/E]wärmt  [Dm]heute    [F/A]un  [Bb]- ser [F/C]Le - [C]ben \r\n\
[Bb]Und wir [F]gehn  [C7]  [Dm]in  [Gm/Bb]E  [F/C]-  [C]wig - [F]keit \r\n\
\r\n\
{comment: VERS 2}\r\n\
[F]Alles erwacht im [C]hellen      [F]Glanz \r\n\
\r\n\
\r\n\
CCLI Song # 2000001\r\n\
© Words: Example Words | Music: Example Music\r\n\
For use solely with the Example Terms of Use. www.ccli.com\r\n";

    #[test]
    fn imports_songselect_with_ccli_metadata_sections_and_clean_lyrics() {
        let songs = import_bytes(
            SYNTHETIC_GERMAN_SONGSELECT.as_bytes(),
            "morgenlicht-chordpro-F.txt",
        )
        .expect("should import synthetic CCLI SongSelect file");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Morgenlicht am Horizont");
        assert_eq!(song.musical.original_key, "F");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(
            song.metadata.copyright,
            "Words: Example Words | Music: Example Music"
        );
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Example Author, Second Author"));

        // CCLI song number stored in legal_refs AND external_refs for reconciliation
        assert_eq!(song.metadata.legal_refs.len(), 1);
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "2000001");
        assert_eq!(song.metadata.external_refs[0].source, "ccli_songselect");
        assert_eq!(song.metadata.external_refs[0].value, "2000001");

        // Empty {ccli_license: } is not stored, {footer: ...} is preserved in custom_fields
        let custom = song.custom_fields.as_ref().expect("custom fields present");
        assert!(!custom.contains_key("ccli_license"));
        assert!(custom
            .get("ccli_footer")
            .is_some_and(|f| f.contains("Example Terms of Use")));

        // Sections parsed from {comment: VERS 1} / {comment: VERS 2}
        let sections = &song.languages["de"].sections;
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(sections[0].section_type, "verse");
        assert_eq!(sections[0].label, "Verse 1");
        assert_eq!(sections[1].id, "v2");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "v2"]);

        // Trailing CCLI legal footer must NOT appear in lyrics
        assert!(!sections[1].chordpro.contains("CCLI Song"));
        assert!(!sections[1].chordpro.contains("www.ccli.com"));

        // SongSelect syllable hyphens and alignment spaces cleaned while keeping chords intact
        let v1_lines: Vec<&str> = sections[0].chordpro.lines().collect();
        assert_eq!(v1_lines[0], "[F]Morgenlicht scheint [C]über [F]uns");
        assert_eq!(
            v1_lines[1],
            "[F]Sonne [A7/E]wärmt [Dm]heute [F/A]un[Bb]ser [F/C]Le[C]ben"
        );
        assert_eq!(
            v1_lines[2],
            "[Bb]Und wir [F]gehn [C7] [Dm]in [Gm/Bb]E[F/C][C]wig[F]keit"
        );
        // On Beamer (chords stripped), words read naturally without broken hyphens or double gaps
        assert_eq!(
            strip_chord_tags(v1_lines[1]),
            "Sonne wärmt heute unser Leben"
        );
        assert_eq!(strip_chord_tags(v1_lines[2]), "Und wir gehn in Ewigkeit");
    }

    #[test]
    fn imports_english_songselect_with_environments_and_ccli_license() {
        let content = "\
{title: Morning Horizon}
{subtitle: Acoustic Arrangement}
{artist: Example Artist}
{key: G}
{time: 4/4}
{tempo: 72}
{capo: 2}
{album: Example Album}
{year: 2024}
{ccli_license: 900001}
{copyright: © 2024 Example Songs Publishing}

{start_of_verse: Verse 1}
[G]Sunlight breaks a[C/G]cross the [G]hill
{end_of_verse}

{start_of_chorus: Chorus}
The [G/B]morning [C]calls us on
{end_of_chorus}

CCLI Song # 2000002
CCLI License # 900001
For use solely with the Example Terms of Use. www.ccli.com
";

        let song = parse_songselect_chordpro(content, "morning-horizon.cho").expect("parse");
        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].subtitle, "Acoustic Arrangement");
        assert_eq!(song.musical.bpm, "72");
        assert_eq!(song.musical.capo, "2");
        assert_eq!(song.metadata.album, "Example Album");
        assert_eq!(song.metadata.year, "2024");
        assert_eq!(song.metadata.copyright, "2024 Example Songs Publishing");
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "2000002");
        assert_eq!(
            song.custom_fields
                .as_ref()
                .and_then(|cf| cf.get("ccli_license"))
                .map(String::as_str),
            Some("900001")
        );
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1"]);
    }

    #[test]
    fn rejects_xml_and_json_inputs_cleanly() {
        assert!(matches!(
            parse_songselect_chordpro("<?xml version=\"1.0\"?><song/>", "x.xml"),
            Err(SongSelectError::NotChordPro)
        ));
        assert!(matches!(
            parse_songselect_chordpro("{\"title\": \"Song\"}", "x.json"),
            Err(SongSelectError::NotChordPro)
        ));
    }
}
