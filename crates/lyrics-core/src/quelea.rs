use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use thiserror::Error;
use uuid::Uuid;
use zip::ZipArchive;

use crate::chordpro::is_chord_token;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Section, Song,
    Technical, sanitize_slug,
};

const MAX_ARCHIVE_XML_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum QueleaError {
    #[error("Invalid Quelea XML syntax: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("Could not read Quelea .qsp ZIP archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Quelea .qsp archive contains no valid Quelea song XML files")]
    EmptyArchive,
    #[error("Input is not a Quelea song XML or .qsp archive")]
    NotQuelea,
}

/// Imports a **Quelea Song Pack (`.qsp` ZIP archive)** or a standalone **Quelea XML** file
/// (`<song>` or `<songs>`).
///
/// Supports Quelea's native XML structure:
/// - Metadata: `<title>`, `<author>`, `<copyright>`, `<ccli>`, `<year>`, `<publisher>`, `<key>`,
///   `<capo>`, `<info>`, `<sequence>`.
/// - Structured sections: `<lyrics><section title="Verse 1" capitalise="true"><lyrics>...</lyrics></section></lyrics>`.
/// - Chords-over-lyrics inside section text, plus Quelea explicit line-type suffixes
///   (`//chords`, `//lyrics`, `//title`) and inline `[Chord]` tags.
/// - Native multilingual layers via both `<translationoptions><lang>...</lang><lyrics>...</lyrics></translationoptions>`
///   and `<translation><name>...</name><tlyrics>...</tlyrics></translation>`.
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, QueleaError> {
    if is_zip_archive(input, filename) {
        return import_qsp_archive_bytes(input);
    }
    let text = decode_utf8_or_cp1252(input);
    parse_quelea_xml(&text, filename, None)
}

fn is_zip_archive(input: &[u8], filename: &str) -> bool {
    let has_zip_magic = input.starts_with(b"PK\x03\x04")
        || input.starts_with(b"PK\x05\x06")
        || input.starts_with(b"PK\x07\x08");
    if has_zip_magic {
        return true;
    }
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".qsp") || lower.ends_with(".zip")
}

/// Extracts and parses all Quelea XML song entries from a `.qsp` ZIP archive.
pub fn import_qsp_archive_bytes(input: &[u8]) -> Result<Vec<Song>, QueleaError> {
    let mut archive = ZipArchive::new(Cursor::new(input))?;
    let mut indexed_paths: Vec<(String, usize)> = Vec::with_capacity(archive.len());

    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if entry.is_dir() || entry.size() == 0 || entry.size() > MAX_ARCHIVE_XML_BYTES {
            continue;
        }
        let normalized_path = entry.name().replace('\\', "/");
        if should_skip_qsp_entry(&normalized_path) {
            continue;
        }
        indexed_paths.push((normalized_path, i));
    }

    indexed_paths.sort_by(|a, b| a.0.cmp(&b.0));

    let mut songs = Vec::new();
    for (path, index) in indexed_paths {
        let mut entry = archive.by_index(index)?;
        let mut bytes = Vec::with_capacity(entry.size().min(65536) as usize);
        if entry.read_to_end(&mut bytes).is_err() || bytes.contains(&0) {
            continue;
        }
        let text = decode_utf8_or_cp1252(&bytes);
        let file_name = path.rsplit('/').next().unwrap_or(&path);
        let folder_lang_hint = extract_folder_lang_hint(&path);
        if let Ok(parsed) = parse_quelea_xml(&text, file_name, folder_lang_hint.as_deref()) {
            songs.extend(parsed);
        }
    }

    if songs.is_empty() {
        return Err(QueleaError::EmptyArchive);
    }

    Ok(songs)
}

/// Parses a Quelea XML document (`<song>` or `<songs><song>...</song></songs>`) into one or more
/// ProjectorCraft [`Song`]s.
pub fn parse_quelea_xml(
    xml: &str,
    filename: &str,
    lang_hint: Option<&str>,
) -> Result<Vec<Song>, QueleaError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() || !trimmed.contains('<') {
        return Err(QueleaError::NotQuelea);
    }

    let sanitized_storage: String;
    let doc = match Document::parse(trimmed) {
        Ok(doc) => doc,
        Err(first_err) => {
            sanitized_storage = escape_bare_ampersands(trimmed);
            match Document::parse(&sanitized_storage) {
                Ok(doc) => doc,
                Err(_) => return Err(QueleaError::XmlParse(first_err)),
            }
        }
    };

    let root = doc.root_element();
    let root_name = root.tag_name().name();

    if root_name.eq_ignore_ascii_case("songs") {
        let mut out = Vec::new();
        for song_node in root
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("song"))
        {
            if let Ok(song) = parse_quelea_song_node(song_node, filename, lang_hint) {
                out.push(song);
            }
        }
        if out.is_empty() {
            return Err(QueleaError::NotQuelea);
        }
        return Ok(out);
    }

    if root_name.eq_ignore_ascii_case("song") {
        let song = parse_quelea_song_node(root, filename, lang_hint)?;
        return Ok(vec![song]);
    }

    Err(QueleaError::NotQuelea)
}

fn parse_quelea_song_node(
    root: Node<'_, '_>,
    filename: &str,
    lang_hint: Option<&str>,
) -> Result<Song, QueleaError> {
    // Reject OpenLyrics XML cleanly.
    if let Some(ns) = root.tag_name().namespace() {
        if ns.to_ascii_lowercase().contains("openlyrics.info") {
            return Err(QueleaError::NotQuelea);
        }
    }
    if child_by_name_ci(root, "properties").is_some() {
        return Err(QueleaError::NotQuelea);
    }

    let lyrics_node = child_by_name_ci(root, "lyrics");
    let has_section_elements = lyrics_node.is_some_and(|node| {
        node.children()
            .any(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("section"))
    });
    let has_verse_elements = lyrics_node.is_some_and(|node| {
        node.children()
            .any(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("verse"))
    });
    if has_verse_elements {
        // OpenLyrics or OpenLP SongXML, not Quelea.
        return Err(QueleaError::NotQuelea);
    }

    let has_quelea_markers = has_section_elements
        || child_by_name_ci(root, "updateInDB").is_some()
        || child_by_name_ci(root, "translationoptions").is_some()
        || child_by_name_ci(root, "translation").is_some()
        || child_by_name_ci(root, "sequence").is_some();

    if !has_quelea_markers {
        // Distinguish from OpenSong flat `<lyrics>[V1]\n.G ...</lyrics>`.
        return Err(QueleaError::NotQuelea);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut title = String::new();
    let mut notes = String::new();
    let mut sequence_raw = String::new();

    for child in root.children().filter(Node::is_element) {
        let tag = child.tag_name().name().to_ascii_lowercase();
        if matches!(
            tag.as_str(),
            "lyrics" | "translationoptions" | "translation" | "updateindb" | "theme"
        ) {
            continue;
        }
        let text = collect_element_text(child);
        let value = text.trim();
        if value.is_empty() {
            continue;
        }

        match tag.as_str() {
            "title" => title = value.to_owned(),
            "author" => {
                for author in split_authors(value) {
                    push_credit(&mut metadata.credits, "author", &author);
                }
            }
            "publisher" => push_credit(&mut metadata.credits, "publisher", value),
            "copyright" => metadata.copyright = strip_leading_copyright_symbol(value),
            "ccli" => {
                let ccli = extract_ccli_number(value);
                if !ccli.is_empty() {
                    metadata.legal_refs.push(LegalRef {
                        scheme: "CCLI".to_owned(),
                        value: ccli,
                    });
                }
            }
            "year" => metadata.year = value.to_owned(),
            "key" => musical.original_key = value.to_owned(),
            "capo" => {
                let capo = normalize_capo(value);
                if !capo.is_empty() && capo != "0" {
                    musical.capo = capo;
                }
            }
            "info" | "notes" => {
                if !notes.is_empty() {
                    notes.push('\n');
                }
                notes.push_str(value);
            }
            "sequence" => sequence_raw = value.to_owned(),
            _ => {}
        }
    }

    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    // Parse primary language sections.
    let mut primary_counters: BTreeMap<String, usize> = BTreeMap::new();
    let primary_entries = lyrics_node
        .map(|node| parse_lyrics_node(node, &mut primary_counters, None))
        .unwrap_or_default();

    let primary_sections: Vec<Section> = primary_entries
        .iter()
        .map(|entry| entry.section.clone())
        .collect();

    if primary_sections.is_empty() && title.is_empty() {
        return Err(QueleaError::NotQuelea);
    }

    // Map normalized section heading/label -> section ID so translation layers reuse identical IDs.
    let mut heading_to_id: HashMap<String, String> = HashMap::new();
    for entry in &primary_entries {
        for alias in &entry.aliases {
            heading_to_id
                .entry(alias.to_ascii_lowercase())
                .or_insert_with(|| entry.section.id.clone());
        }
    }

    musical.default_arrangement = resolve_sequence(&sequence_raw, &primary_entries);

    let sample_text = format!(
        "{title}\n{}",
        primary_sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let default_language = lang_hint
        .map(normalize_lang_code)
        .unwrap_or_else(|| detect_language(&sample_text));

    let mut languages: BTreeMap<String, LanguageLayer> = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title: title.clone(),
            subtitle: String::new(),
            alt_titles: Vec::new(),
            notes,
            copyright: String::new(),
            sections: primary_sections,
        },
    );

    // Parse native Quelea translations (`<translationoptions>` and `<translation>`).
    for child in root.children().filter(Node::is_element) {
        let tag = child.tag_name().name().to_ascii_lowercase();
        if tag == "translationoptions" {
            if let Some((lang_code, sections)) =
                parse_translationoptions_node(child, &heading_to_id)
            {
                if lang_code != default_language && !sections.is_empty() {
                    languages.entry(lang_code).or_insert_with(|| LanguageLayer {
                        title: title.clone(),
                        subtitle: String::new(),
                        alt_titles: Vec::new(),
                        notes: String::new(),
                        copyright: String::new(),
                        sections,
                    });
                }
            }
        } else if tag == "translation" {
            if let Some((lang_code, sections)) = parse_translation_node(child, &heading_to_id) {
                if lang_code != default_language && !sections.is_empty() {
                    languages.entry(lang_code).or_insert_with(|| LanguageLayer {
                        title: title.clone(),
                        subtitle: String::new(),
                        alt_titles: Vec::new(),
                        notes: String::new(),
                        copyright: String::new(),
                        sections,
                    });
                }
            }
        }
    }

    let slug = sanitize_slug(&title);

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

struct ParsedSectionEntry {
    section: Section,
    aliases: Vec<String>,
}

fn parse_lyrics_node(
    lyrics_node: Node<'_, '_>,
    counters: &mut BTreeMap<String, usize>,
    shared_ids: Option<&HashMap<String, String>>,
) -> Vec<ParsedSectionEntry> {
    let section_nodes: Vec<Node<'_, '_>> = lyrics_node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("section"))
        .collect();

    if !section_nodes.is_empty() {
        let mut entries = Vec::new();
        let mut used_ids = std::collections::BTreeSet::new();

        for sec_node in section_nodes {
            let raw_title = sec_node.attribute("title").unwrap_or("").trim();
            let raw_text = child_by_name_ci(sec_node, "lyrics")
                .map(collect_element_text)
                .unwrap_or_else(|| collect_element_text(sec_node));

            let chordpro = convert_quelea_section_text(&raw_text);
            if chordpro.is_empty() {
                continue;
            }

            let (section_type, label) = if raw_title.is_empty() {
                ("verse".to_owned(), "Verse".to_owned())
            } else {
                classify_section_title(raw_title)
            };

            let id = resolve_section_id(
                &section_type,
                raw_title,
                &label,
                shared_ids,
                &mut used_ids,
                counters,
            );

            let mut aliases = vec![id.clone(), label.clone()];
            if !raw_title.is_empty() && !raw_title.eq_ignore_ascii_case(&label) {
                aliases.push(raw_title.to_owned());
            }

            entries.push(ParsedSectionEntry {
                section: Section {
                    id,
                    section_type,
                    label,
                    chordpro,
                },
                aliases,
            });
        }
        return entries;
    }

    // Fallback: plain-text `<lyrics>` block (separated by blank lines or `[Section]` headings).
    let raw_text = collect_element_text(lyrics_node);
    parse_plain_quelea_lyrics(&raw_text, counters, shared_ids)
}

fn parse_translationoptions_node(
    node: Node<'_, '_>,
    shared_ids: &HashMap<String, String>,
) -> Option<(String, Vec<Section>)> {
    let lang_raw = child_by_name_ci(node, "lang")
        .map(collect_element_text)
        .unwrap_or_default();
    let lang_trimmed = lang_raw.trim();
    if lang_trimmed.is_empty() {
        return None;
    }
    let lang_code = normalize_lang_code(lang_trimmed);
    let lyrics_node = child_by_name_ci(node, "lyrics")?;
    let mut counters = BTreeMap::new();
    let entries = parse_lyrics_node(lyrics_node, &mut counters, Some(shared_ids));
    Some((lang_code, entries.into_iter().map(|e| e.section).collect()))
}

fn parse_translation_node(
    node: Node<'_, '_>,
    shared_ids: &HashMap<String, String>,
) -> Option<(String, Vec<Section>)> {
    let name_raw = child_by_name_ci(node, "name")
        .or_else(|| child_by_name_ci(node, "lang"))
        .map(collect_element_text)
        .unwrap_or_default();
    let name_trimmed = name_raw.trim();
    if name_trimmed.is_empty() {
        return None;
    }
    let lang_code = normalize_lang_code(name_trimmed);
    let tlyrics_node = child_by_name_ci(node, "tlyrics")
        .or_else(|| child_by_name_ci(node, "lyrics"))?;
    let mut counters = BTreeMap::new();
    let entries = parse_lyrics_node(tlyrics_node, &mut counters, Some(shared_ids));
    Some((lang_code, entries.into_iter().map(|e| e.section).collect()))
}

fn parse_plain_quelea_lyrics(
    raw: &str,
    counters: &mut BTreeMap<String, usize>,
    shared_ids: Option<&HashMap<String, String>>,
) -> Vec<ParsedSectionEntry> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut entries = Vec::new();
    let mut used_ids = std::collections::BTreeSet::new();

    for chunk in normalized.split("\n\n") {
        let lines: Vec<&str> = chunk.lines().collect();
        if lines.iter().all(|l| l.trim().is_empty()) {
            continue;
        }
        let first_trimmed = lines[0].trim();
        let (raw_title, body_slice) = if let Some(inner) = first_trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
        {
            if !inner.contains('[') && !inner.contains(']') && !is_chord_line_token(inner.trim()) {
                (inner.trim(), &lines[1..])
            } else {
                ("", &lines[..])
            }
        } else if let Some(before_tag) = first_trimmed.strip_suffix("//title") {
            (before_tag.trim(), &lines[1..])
        } else {
            ("", &lines[..])
        };

        let chordpro = convert_quelea_section_text(&body_slice.join("\n"));
        if chordpro.is_empty() {
            continue;
        }

        let (section_type, label) = if raw_title.is_empty() {
            let num = counters.get("v").copied().unwrap_or(0) + 1;
            ("verse".to_owned(), format!("Verse {num}"))
        } else {
            classify_section_title(raw_title)
        };
        let id = resolve_section_id(
            &section_type,
            raw_title,
            &label,
            shared_ids,
            &mut used_ids,
            counters,
        );
        let mut aliases = vec![id.clone(), label.clone()];
        if !raw_title.is_empty() {
            aliases.push(raw_title.to_owned());
        }
        entries.push(ParsedSectionEntry {
            section: Section {
                id,
                section_type,
                label,
                chordpro,
            },
            aliases,
        });
    }

    entries
}

/// Converts a Quelea section's text into clean ChordPro:
/// - Handles `//chords`, `//lyrics`, `//title` explicit line-type suffixes.
/// - Merges chords-over-lyrics lines by column position into inline `[Chord]` tags.
/// - Converts Quelea `<>` slide breaks into blank lines.
fn convert_quelea_section_text(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut output: Vec<String> = Vec::new();
    let mut pending_chord_line: Option<String> = None;

    for raw_line in normalized.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if let Some(chords) = pending_chord_line.take() {
                output.push(format_standalone_chord_line(&chords));
            }
            if !output.is_empty() && !output.last().is_some_and(String::is_empty) {
                output.push(String::new());
            }
            continue;
        }

        if trimmed == "<>" {
            if let Some(chords) = pending_chord_line.take() {
                output.push(format_standalone_chord_line(&chords));
            }
            if !output.is_empty() && !output.last().is_some_and(String::is_empty) {
                output.push(String::new());
            }
            continue;
        }

        // Check explicit Quelea line-type overrides: `//chords`, `//lyrics`, `//title`.
        if let Some(before) = strip_suffix_ci(raw_line, "//title") {
            let _ = before;
            continue;
        }

        let (line_content, forced_chords, forced_lyrics) =
            if let Some(before) = strip_suffix_ci(raw_line, "//chords") {
                (before.trim_end(), true, false)
            } else if let Some(before) = strip_suffix_ci(raw_line, "//lyrics") {
                (before.trim_end(), false, true)
            } else {
                (raw_line, false, false)
            };

        let is_chord_line = forced_chords || (!forced_lyrics && is_quelea_chord_line(line_content));
        if is_chord_line {
            if let Some(prev) = pending_chord_line.take() {
                output.push(format_standalone_chord_line(&prev));
            }
            pending_chord_line = Some(line_content.to_owned());
            continue;
        }

        if let Some(chords) = pending_chord_line.take() {
            output.push(merge_chord_and_lyric_line(&chords, line_content));
        } else {
            output.push(line_content.trim().to_owned());
        }
    }

    if let Some(chords) = pending_chord_line.take() {
        output.push(format_standalone_chord_line(&chords));
    }

    while output.last().is_some_and(String::is_empty) {
        output.pop();
    }

    output.join("\n")
}

fn strip_suffix_ci<'a>(line: &'a str, suffix: &str) -> Option<&'a str> {
    let trimmed = line.trim_end();
    if trimmed.len() >= suffix.len()
        && trimmed[trimmed.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    {
        Some(&trimmed[..trimmed.len() - suffix.len()])
    } else {
        None
    }
}

fn is_quelea_chord_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.contains('[') {
        return false;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.is_empty() {
        return false;
    }
    // Single-letter token like `"A"` alone could be a lyric word unless indented or accompanied.
    if tokens.len() == 1 && matches!(tokens[0], "A" | "a" | "I") {
        return false;
    }
    tokens.iter().all(|tok| {
        let cleaned = tok.trim_matches(|c: char| matches!(c, '|' | ',' | '(' | ')'));
        !cleaned.is_empty() && is_chord_line_token(cleaned)
    })
}

fn is_chord_line_token(token: &str) -> bool {
    if token.eq_ignore_ascii_case("N.C.") || token.eq_ignore_ascii_case("NC") {
        return true;
    }
    let first = token.chars().next().unwrap_or_default();
    if !matches!(first, 'A'..='G' | 'H') {
        return false;
    }
    is_chord_token(token)
}

fn merge_chord_and_lyric_line(chord_line: &str, lyric_line: &str) -> String {
    let positioned = extract_positioned_chords(chord_line);
    if positioned.is_empty() {
        return lyric_line.trim().to_owned();
    }

    let lyric_chars: Vec<char> = lyric_line.chars().collect();
    let mut out = String::with_capacity(lyric_line.len() + positioned.len() * 6);
    let mut cursor = 0usize;

    for (col, symbol) in positioned {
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
        let cleaned = raw.trim_matches(|c: char| matches!(c, '|' | ',' | '(' | ')'));
        if !cleaned.is_empty() && is_chord_line_token(cleaned) {
            result.push((start, cleaned.to_owned()));
        }
    }
    result
}

fn format_standalone_chord_line(chord_line: &str) -> String {
    chord_line
        .split_whitespace()
        .map(|token| {
            let cleaned = token.trim_matches(|c: char| matches!(c, '|' | ',' | '(' | ')'));
            if !cleaned.is_empty() && is_chord_line_token(cleaned) {
                format!("[{cleaned}]")
            } else {
                token.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn classify_section_title(raw: &str) -> (String, String) {
    let normalized = raw.trim().to_ascii_lowercase();
    const PREFIXES: &[(&str, &str, &str)] = &[
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("prechorus", "pre_chorus", "Pre-Chorus"),
        ("pre chorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("postchorus", "post_chorus", "Post-Chorus"),
        ("post chorus", "post_chorus", "Post-Chorus"),
        ("instrumental", "instrumental", "Instrumental"),
        ("zwischenspiel", "instrumental", "Instrumental"),
        ("interlude", "instrumental", "Instrumental"),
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
        ("tag", "tag", "Tag"),
        ("solo", "instrumental", "Instrumental"),
    ];

    for &(prefix, section_type, base_label) in PREFIXES {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            if rest.is_empty()
                || rest.starts_with([' ', '-', '#'])
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let suffix = rest.trim_start_matches([' ', '-', '#']).trim();
                let label = if suffix.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {}", suffix.to_ascii_uppercase())
                };
                return (section_type.to_owned(), label);
            }
        }
    }

    // Shorthand single-letter labels like `v1`, `c1`, `b1`.
    let upper = raw.trim().to_ascii_uppercase();
    let mut chars = upper.chars();
    if let Some(first) = chars.next() {
        let rest: String = chars.collect();
        if rest.is_empty() || rest.chars().all(|c| c.is_ascii_digit()) {
            let mapped = match first {
                'V' => Some(("verse", "Verse")),
                'C' => Some(("chorus", "Chorus")),
                'B' => Some(("bridge", "Bridge")),
                'P' => Some(("pre_chorus", "Pre-Chorus")),
                'T' => Some(("tag", "Tag")),
                'E' => Some(("ending", "Ending")),
                'I' => Some(("intro", "Intro")),
                'O' => Some(("outro", "Outro")),
                'R' => Some(("refrain", "Refrain")),
                _ => None,
            };
            if let Some((sec_type, base_label)) = mapped {
                let label = if rest.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {rest}")
                };
                return (sec_type.to_owned(), label);
            }
        }
    }

    ("other".to_owned(), raw.trim().to_owned())
}

fn resolve_section_id(
    section_type: &str,
    raw_title: &str,
    label: &str,
    shared_ids: Option<&HashMap<String, String>>,
    used_ids: &mut std::collections::BTreeSet<String>,
    counters: &mut BTreeMap<String, usize>,
) -> String {
    if let Some(map) = shared_ids {
        for key in [raw_title, label] {
            if !key.is_empty() {
                if let Some(shared) = map.get(&key.to_ascii_lowercase()) {
                    if used_ids.insert(shared.clone()) {
                        return shared.clone();
                    }
                }
            }
        }
    }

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
        "instrumental" => "inst",
        _ => "s",
    };

    loop {
        let count = counters.entry(prefix.to_owned()).or_insert(0);
        *count += 1;
        let candidate = format!("{prefix}{count}");
        if used_ids.insert(candidate.clone()) {
            return candidate;
        }
    }
}

fn resolve_sequence(sequence_raw: &str, entries: &[ParsedSectionEntry]) -> Vec<String> {
    if sequence_raw.trim().is_empty() {
        return entries.iter().map(|e| e.section.id.clone()).collect();
    }

    let mut resolved = Vec::new();
    for token in sequence_raw.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';'));
        if cleaned.is_empty() {
            continue;
        }
        if let Some(entry) = entries.iter().find(|e| {
            e.aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(cleaned))
        }) {
            resolved.push(entry.section.id.clone());
            continue;
        }
        let (target_type, target_label) = classify_section_title(cleaned);
        if let Some(entry) = entries.iter().find(|e| {
            e.section.label.eq_ignore_ascii_case(&target_label)
                || e.section.section_type == target_type
        }) {
            resolved.push(entry.section.id.clone());
        }
    }

    if resolved.is_empty() {
        entries.iter().map(|e| e.section.id.clone()).collect()
    } else {
        resolved
    }
}

fn should_skip_qsp_entry(normalized_path: &str) -> bool {
    let segments: Vec<&str> = normalized_path
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        return true;
    }
    if segments
        .iter()
        .any(|seg| seg.eq_ignore_ascii_case("__MACOSX") || seg.starts_with('.'))
    {
        return true;
    }
    let file_name = segments.last().copied().unwrap_or_default();
    if let Some((_, ext)) = file_name.rsplit_once('.') {
        !ext.eq_ignore_ascii_case("xml")
    } else {
        false
    }
}

fn extract_folder_lang_hint(normalized_path: &str) -> Option<String> {
    let segments: Vec<&str> = normalized_path
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segments.len() >= 2 {
        let dir = segments[0].trim();
        if dir.len() == 2 && dir.chars().all(|c| c.is_ascii_alphabetic()) {
            return Some(dir.to_ascii_lowercase());
        }
    }
    None
}

fn child_by_name_ci<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name().eq_ignore_ascii_case(name))
}

fn collect_element_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for descendant in node.descendants().filter(Node::is_text) {
        if let Some(text) = descendant.text() {
            out.push_str(text);
        }
    }
    out
}

fn escape_bare_ampersands(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() + 16);
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let rest = &xml[i + 1..];
            let is_valid_entity = rest.starts_with("amp;")
                || rest.starts_with("lt;")
                || rest.starts_with("gt;")
                || rest.starts_with("quot;")
                || rest.starts_with("apos;")
                || is_numeric_char_ref(rest);
            if is_valid_entity {
                out.push('&');
            } else {
                out.push_str("&amp;");
            }
            i += 1;
        } else {
            let ch = xml[i..].chars().next().unwrap_or_default();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_numeric_char_ref(after_amp: &str) -> bool {
    let Some(rest) = after_amp.strip_prefix('#') else {
        return false;
    };
    let Some(semi) = rest.find(';') else {
        return false;
    };
    if semi == 0 || semi > 8 {
        return false;
    }
    let digits = &rest[..semi];
    if let Some(hex) = digits.strip_prefix('x').or_else(|| digits.strip_prefix('X')) {
        !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit())
    } else {
        digits.chars().all(|c| c.is_ascii_digit())
    }
}

fn split_authors(raw: &str) -> Vec<String> {
    let mut result = Vec::new();
    for part in raw.split([';', '/', ',']) {
        let cleaned = part.trim();
        if !cleaned.is_empty() {
            result.push(cleaned.to_owned());
        }
    }
    if result.is_empty() && !raw.trim().is_empty() {
        result.push(raw.trim().to_owned());
    }
    result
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

fn extract_ccli_number(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        raw.trim().to_owned()
    } else {
        digits
    }
}

fn normalize_capo(raw: &str) -> String {
    let trimmed = raw.trim();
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

fn normalize_lang_code(raw: &str) -> String {
    let cleaned = raw.trim().to_ascii_lowercase();
    let primary = cleaned.split(['-', '_', ' ']).next().unwrap_or(&cleaned);
    match primary {
        "deutsch" | "german" | "deu" | "ger" => "de".to_owned(),
        "english" | "eng" => "en".to_owned(),
        "français" | "francais" | "french" | "fra" | "fre" => "fr".to_owned(),
        "español" | "espanol" | "spanish" | "spa" => "es".to_owned(),
        "italiano" | "italian" | "ita" => "it".to_owned(),
        "português" | "portugues" | "portuguese" | "por" => "pt".to_owned(),
        "nederlands" | "dutch" | "nld" | "dut" => "nl".to_owned(),
        "polski" | "polish" | "pol" => "pl".to_owned(),
        "russian" | "русский" | "rus" => "ru".to_owned(),
        "turkish" | "türkçe" | "tur" => "tr".to_owned(),
        other if (2..=3).contains(&other.len()) && other.chars().all(|c| c.is_ascii_alphabetic()) => {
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
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn imports_quelea_qsp_zip_archive_with_multilingual_translationoptions_and_metadata() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();

            zip.start_file("de/morgenlicht.xml", opts).unwrap();
            zip.write_all(
                r#"<song><updateInDB>true</updateInDB>
<title>Morgenlicht im Tal</title>
<author>Clara Muster, Jonas Beispiel</author>
<copyright>2025 Beispiel Verlag</copyright>
<ccli>554433</ccli>
<year>2025</year>
<key>Em</key>
<capo>2</capo>
<info>Ruhig beginnen</info>
<sequence>v1 c1 v2 c1</sequence>
<lyrics>
<section title="Verse 1" capitalise="true"><lyrics>Em          C
Helles Licht am frühen Morgen,
G           D
Frieden liegt auf diesem Land.
</lyrics></section>
<section title="Chorus 1" capitalise="true"><lyrics>C           G
Wir erheben unsre Stimme,
D           Em
singen froh im hellen Tag.
</lyrics></section>
<section title="Verse 2" capitalise="true"><lyrics>Em          C
Neue Wege liegen offen.
</lyrics></section>
</lyrics>
<translationoptions><lang>en</lang><lyrics>
<section title="Verse 1" capitalise="true"><lyrics>Bright light in the early morning,
Peace rests gently on this land.
</lyrics></section>
<section title="Chorus 1" capitalise="true"><lyrics>We lift up our grateful voices,
Singing gladly in the day.
</lyrics></section>
</lyrics></translationoptions>
<translationoptions><lang>fr-FR</lang><lyrics>
<section title="Verse 1" capitalise="true"><lyrics>Lumière claire au petit matin.
</lyrics></section>
</lyrics></translationoptions>
</song>"#
                    .as_bytes(),
            )
            .unwrap();

            // Non-XML metadata entry that must be skipped silently
            zip.start_file("__MACOSX/de/._morgenlicht.xml", opts)
                .unwrap();
            zip.write_all(b"appledouble").unwrap();

            zip.finish().unwrap();
        }

        let songs = import_bytes(buf.get_ref(), "Quelea_de.qsp").expect("import Quelea .qsp");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages.len(), 3);
        assert!(song.languages.contains_key("de"));
        assert!(song.languages.contains_key("en"));
        assert!(song.languages.contains_key("fr"));

        assert_eq!(song.musical.original_key, "Em");
        assert_eq!(song.musical.capo, "2");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
        assert_eq!(song.metadata.year, "2025");
        assert_eq!(song.metadata.copyright, "2025 Beispiel Verlag");
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "554433");
        assert_eq!(song.metadata.credits.len(), 2);
        assert_eq!(song.languages["de"].notes, "Ruhig beginnen");

        // Primary German layer merged chords-over-lyrics cleanly
        let de_v1 = &song.languages["de"].sections[0];
        assert_eq!(de_v1.id, "v1");
        assert!(de_v1
            .chordpro
            .starts_with("[Em]Helles Licht[C] am frühen Morgen,"));

        // English and French translations share identical section IDs (`v1`, `c1`)
        assert_eq!(song.languages["en"].sections[0].id, "v1");
        assert_eq!(song.languages["en"].sections[1].id, "c1");
        assert_eq!(song.languages["fr"].sections[0].id, "v1");
    }

    #[test]
    fn supports_quelea_line_type_overrides_slide_breaks_and_desktop_translation_tags() {
        let xml = r#"<songs>
<song>
  <title>Lantern Harbor</title>
  <author>Alex Sample</author>
  <publisher>Harbor Press</publisher>
  <key>G</key>
  <lyrics>
    <section title="Verse 1" capitalise="true"><lyrics>G     D //chords
Harbor lights shine in the mist //lyrics
&lt;&gt;
C     G //chords
Safe at shore we rest at last //lyrics</lyrics></section>
  </lyrics>
  <translation>
    <name>German</name>
    <tlyrics>
      <section title="Verse 1"><lyrics>Hafenlichter leuchten klar</lyrics></section>
    </tlyrics>
  </translation>
</song>
</songs>"#;

        let songs = import_bytes(xml.as_bytes(), "pack.xml").expect("import Quelea XML");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages.len(), 2);
        assert!(song.languages.contains_key("de"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "publisher" && c.name == "Harbor Press"));

        let v1 = &song.languages["en"].sections[0].chordpro;
        assert!(v1.contains("[G]Harbor[D] lights shine in the mist"));
        assert!(v1.contains("\n\n[C]Safe a[G]t shore we rest at last"));
        assert!(!v1.contains("//chords"));
        assert!(!v1.contains("//lyrics"));
        assert!(!v1.contains("<>"));
    }

    #[test]
    fn rejects_openlyrics_opensong_and_non_xml_inputs() {
        let openlyrics = r#"<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.9">
  <properties><titles><title>Test</title></titles></properties>
  <lyrics><verse name="v1"><lines>Hello</lines></verse></lyrics>
</song>"#;
        assert!(matches!(
            import_bytes(openlyrics.as_bytes(), "song.xml"),
            Err(QueleaError::NotQuelea)
        ));

        let opensong = r#"<song><title>OpenSong Test</title><lyrics>[V1]
.G   C
 Plain OpenSong line</lyrics></song>"#;
        assert!(matches!(
            import_bytes(opensong.as_bytes(), "song.xml"),
            Err(QueleaError::NotQuelea)
        ));
    }
}
