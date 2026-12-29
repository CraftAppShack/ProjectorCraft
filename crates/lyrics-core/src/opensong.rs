use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use thiserror::Error;
use uuid::Uuid;
use zip::ZipArchive;

use crate::chordpro::is_chord_token;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, deduplicate_categories, sanitize_slug,
};

#[derive(Debug, Error)]
pub enum OpenSongError {
    #[error("Invalid OpenSong XML syntax: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("Could not read OpenSong .osb ZIP archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("OpenSong .osb archive contains no valid OpenSong song files")]
    EmptyArchive,
    #[error("Input is not an OpenSong XML <song> document")]
    NotOpenSong,
}

const MAX_ARCHIVE_SONG_BYTES: u64 = 4 * 1024 * 1024;

/// Imports an **OpenSong** song file or an **OpenSongApp `.osb` backup archive** (ZIP containing
/// OpenSong song files under `Songs/`).
///
/// Follows the official OpenSong XML song specification:
/// - XML metadata wrapper (`<song>`, `<title>`, `<aka>`, `<author>`, `<copyright>`, `<presentation>`,
///   `<hymn_number>`, `<capo>`, `<tempo>`, `<timesig>`/`<time_sig>`, `<ccli>`, `<theme>`/`<alttheme>`,
///   `<key>`, `<key_line>`, `<user1>`..`<user3>`, `<notes>`).
/// - Plain-text `<lyrics>` body with OpenSong line prefixes:
///   - `[V1]`, `[C]`, `[B]`, `[P]`, `[T]`, `[E]`, `[I]`, `[O]` section headers,
///   - `.` chord lines aligned by column over lyric lines,
///   - ` ` lyric lines and `1`..`9` numbered multi-verse lines sharing a chord line,
///   - `;` comments (converted to `{comment: ...}`),
///   - `_` chord-alignment fillers (stripped after column alignment),
///   - `||` slide breaks and `|` line breaks,
///   - `---` column breaks and `-!!` page breaks (ignored).
/// - Tolerates real-world exporter quirks such as unescaped `&` in XML, embedded bracketed
///   section headers (`[V3]\n [Chorus]`), duplicate chord-only lyric lines, and consistent
///   one-space chord-line shifts (`. `).
/// - For `.osb` / ZIP archives, imports all valid OpenSong songs, maps `Songs/<Folder>/`
///   subfolders to song categories, and skips non-song folders (`Sets/`, `Backgrounds/`, etc.).
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, OpenSongError> {
    if is_zip_archive(input, filename) {
        return import_osb_archive_bytes(input);
    }
    let text = decode_utf8_or_cp1252(input);
    let song = parse_opensong_xml(&text, filename)?;
    Ok(vec![song])
}

fn is_zip_archive(input: &[u8], filename: &str) -> bool {
    let has_zip_magic = input.starts_with(b"PK\x03\x04")
        || input.starts_with(b"PK\x05\x06")
        || input.starts_with(b"PK\x07\x08");
    if has_zip_magic {
        return true;
    }
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".osb") || lower.ends_with(".zip")
}

/// Extracts and parses all valid OpenSong song entries from an OpenSongApp `.osb` ZIP archive.
pub fn import_osb_archive_bytes(input: &[u8]) -> Result<Vec<Song>, OpenSongError> {
    let mut archive = ZipArchive::new(Cursor::new(input))?;
    let mut indexed_paths: Vec<(String, usize)> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if entry.is_dir() || entry.size() == 0 || entry.size() > MAX_ARCHIVE_SONG_BYTES {
            continue;
        }
        let normalized_path = entry.name().replace('\\', "/");
        if should_skip_archive_entry(&normalized_path) {
            continue;
        }
        indexed_paths.push((normalized_path, i));
    }

    indexed_paths.sort_by(|a, b| a.0.cmp(&b.0));

    let mut songs = Vec::new();
    for (path, index) in indexed_paths {
        let mut entry = archive.by_index(index)?;
        let mut bytes = Vec::with_capacity(entry.size().min(65536) as usize);
        if entry.read_to_end(&mut bytes).is_err() {
            continue;
        }
        // Skip obvious binary payloads quickly.
        if bytes.contains(&0) {
            continue;
        }
        let text = decode_utf8_or_cp1252(&bytes);
        let file_name = path.rsplit('/').next().unwrap_or(&path);
        let Ok(mut song) = parse_opensong_xml(&text, file_name) else {
            continue;
        };

        let folder_categories = extract_archive_folder_categories(&path);
        if !folder_categories.is_empty() {
            song.metadata.categories.extend(folder_categories);
            song.metadata.categories = deduplicate_categories(&song.metadata.categories);
        }
        songs.push(song);
    }

    if songs.is_empty() {
        return Err(OpenSongError::EmptyArchive);
    }

    Ok(songs)
}

fn should_skip_archive_entry(normalized_path: &str) -> bool {
    let segments: Vec<&str> = normalized_path
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        return true;
    }

    // Skip macOS archive metadata and hidden dotfiles/directories.
    if segments
        .iter()
        .any(|seg| seg.eq_ignore_ascii_case("__MACOSX") || seg.starts_with('.'))
    {
        return true;
    }

    // Skip known non-song OpenSongApp backup folders.
    const NON_SONG_DIRS: &[&str] = &[
        "sets",
        "backgrounds",
        "settings",
        "media",
        "pads",
        "highlighter",
        "scripture",
        "slides",
        "profiles",
        "backups",
        "cache",
        "fonts",
        "images",
    ];
    if segments.len() >= 2
        && NON_SONG_DIRS
            .iter()
            .any(|dir| segments[0].eq_ignore_ascii_case(dir))
    {
        return true;
    }

    // Skip obvious non-song binary/config file extensions.
    let file_name = segments.last().copied().unwrap_or_default();
    if let Some((_, ext)) = file_name.rsplit_once('.') {
        const SKIP_EXTS: &[&str] = &[
            "jpg", "jpeg", "png", "gif", "bmp", "webp", "svg", "ico", "pdf", "mp3", "wav", "ogg",
            "m4a", "flac", "mp4", "mov", "webm", "avi", "db", "sqlite", "sqlite3", "json", "prefs",
            "ini", "cfg", "ttf", "otf", "woff", "woff2", "zip",
        ];
        if SKIP_EXTS.iter().any(|s| ext.eq_ignore_ascii_case(s)) {
            return true;
        }
    }

    false
}

/// Derives optional ProjectorCraft categories from subfolder names inside an `.osb` archive
/// (e.g. `Songs/Worship/Morning Song` -> `["Worship"]`), ignoring generic root folder names.
fn extract_archive_folder_categories(normalized_path: &str) -> Vec<String> {
    let segments: Vec<&str> = normalized_path
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segments.len() < 2 {
        return Vec::new();
    }

    const IGNORED_FOLDERS: &[&str] = &[
        "songs",
        "main",
        "main library",
        "default",
        "opensong",
        "opensongapp",
    ];

    let mut categories = Vec::new();
    for dir in &segments[..segments.len() - 1] {
        let trimmed = dir.trim();
        if trimmed.is_empty()
            || IGNORED_FOLDERS
                .iter()
                .any(|ignored| trimmed.eq_ignore_ascii_case(ignored))
        {
            continue;
        }
        categories.push(trimmed.to_owned());
    }
    categories
}

/// Parses an OpenSong XML string into a ProjectorCraft [`Song`].
pub fn parse_opensong_xml(xml: &str, filename: &str) -> Result<Song, OpenSongError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() || !trimmed.contains('<') {
        return Err(OpenSongError::NotOpenSong);
    }

    let sanitized_storage: String;
    let doc = match Document::parse(trimmed) {
        Ok(doc) => doc,
        Err(first_err) => {
            sanitized_storage = escape_bare_ampersands(trimmed);
            match Document::parse(&sanitized_storage) {
                Ok(doc) => doc,
                Err(_) => return Err(OpenSongError::XmlParse(first_err)),
            }
        }
    };

    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("song") {
        return Err(OpenSongError::NotOpenSong);
    }

    // Explicitly reject OpenLyrics XML documents (namespaced or structured with <properties>/<verse>).
    if let Some(ns) = root.tag_name().namespace() {
        if ns.to_ascii_lowercase().contains("openlyrics.info") {
            return Err(OpenSongError::NotOpenSong);
        }
    }
    if child_by_name_ci(root, "properties").is_some() {
        return Err(OpenSongError::NotOpenSong);
    }

    let lyrics_node = child_by_name_ci(root, "lyrics");
    if let Some(node) = lyrics_node {
        if node
            .children()
            .any(|child| child.is_element() && child.tag_name().name().eq_ignore_ascii_case("verse"))
        {
            return Err(OpenSongError::NotOpenSong);
        }
    }

    let has_opensong_child = [
        "lyrics",
        "title",
        "presentation",
        "author",
        "key",
        "aka",
        "ccli",
        "copyright",
        "tempo",
        "timesig",
        "time_sig",
        "theme",
        "themes",
        "hymn_number",
    ]
    .iter()
    .any(|name| child_by_name_ci(root, name).is_some());

    if !has_opensong_child {
        return Err(OpenSongError::NotOpenSong);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut custom_fields: BTreeMap<String, String> = BTreeMap::new();
    let mut title = String::new();
    let mut subtitle = String::new();
    let mut alt_titles: Vec<String> = Vec::new();
    let mut notes = String::new();
    let mut presentation_raw = String::new();
    let mut explicit_language: Option<String> = None;

    for child in root.children().filter(Node::is_element) {
        let tag = child.tag_name().name().to_ascii_lowercase();
        let text = collect_element_text(child);
        let value = text.trim();
        if value.is_empty() && tag != "lyrics" {
            continue;
        }

        match tag.as_str() {
            "title" => title = value.to_owned(),
            "subtitle" => subtitle = value.to_owned(),
            "aka" => {
                for item in value.split([',', ';']) {
                    let cleaned = item.trim();
                    if !cleaned.is_empty()
                        && !alt_titles
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(cleaned))
                    {
                        alt_titles.push(cleaned.to_owned());
                    }
                }
            }
            "author" => {
                for author in split_authors(value) {
                    push_credit(&mut metadata.credits, "author", &author);
                }
            }
            "copyright" => metadata.copyright = strip_leading_copyright_symbol(value),
            "presentation" => presentation_raw = value.to_owned(),
            "hymn_number" => {
                metadata.references.push(Reference {
                    source: "HymnBook".to_owned(),
                    value: value.to_owned(),
                });
            }
            "ccli" => {
                let ccli = extract_ccli_number(value);
                if !ccli.is_empty() {
                    metadata.legal_refs.push(LegalRef {
                        scheme: "CCLI".to_owned(),
                        value: ccli,
                    });
                }
            }
            "capo" => {
                let capo = normalize_capo(value);
                if !capo.is_empty() {
                    musical.capo = capo;
                }
            }
            "tempo" => {
                if let Some(bpm) = extract_numeric_bpm(value) {
                    musical.bpm = bpm;
                } else {
                    musical.feel = value.to_owned();
                }
            }
            "timesig" | "time_sig" => musical.time_signature = value.to_owned(),
            "key" => musical.original_key = value.to_owned(),
            "key_line" => {
                custom_fields.insert("key_line".to_owned(), value.to_owned());
            }
            "theme" | "themes" | "alttheme" => {
                for part in value.split([';', ',']) {
                    let cleaned = part.trim();
                    if !cleaned.is_empty() {
                        metadata.categories.push(cleaned.to_owned());
                    }
                }
            }
            "user1" | "user2" | "user3" => {
                custom_fields.insert(tag, value.to_owned());
            }
            "notes" => {
                if !notes.is_empty() {
                    notes.push('\n');
                }
                notes.push_str(value);
            }
            "language" | "lang" => {
                explicit_language = Some(normalize_lang_code(value));
            }
            "uuid" => {
                metadata.external_refs.push(Reference {
                    source: "OpenSong".to_owned(),
                    value: value.to_owned(),
                });
            }
            // Visual/layout/media-specific OpenSong tags are intentionally ignored.
            "lyrics" | "backgrounds" | "style" | "linked_songs" | "pad_file" | "midi"
            | "midi_index" | "abcnotation" => {}
            _ => {}
        }
    }

    metadata.categories = deduplicate_categories(&metadata.categories);

    let raw_lyrics = lyrics_node
        .map(collect_element_text)
        .unwrap_or_default();

    let parsed_lyrics = parse_opensong_lyrics(&raw_lyrics);

    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    let arrangement = resolve_presentation(&presentation_raw, &parsed_lyrics.entries);
    musical.default_arrangement = arrangement;

    let sections: Vec<Section> = parsed_lyrics
        .entries
        .into_iter()
        .map(|entry| entry.section)
        .collect();

    if sections.is_empty() && title.is_empty() {
        return Err(OpenSongError::NotOpenSong);
    }

    let lang_sample = format!(
        "{title}\n{}",
        sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let default_language = explicit_language.unwrap_or_else(|| detect_language(&lang_sample));
    let slug = sanitize_slug(&title);

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle,
            alt_titles,
            notes,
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

struct ParsedLyrics {
    entries: Vec<ParsedSectionEntry>,
}

struct ParsedSectionEntry {
    section: Section,
    /// OpenSong tag aliases (e.g. `V1`, `C1`, `V3`, `Chorus`) for `<presentation>` resolution.
    aliases: Vec<String>,
}

struct RawSectionBlock {
    raw_tag: String,
    section_type: String,
    label: String,
    aliases: Vec<String>,
    /// Raw lines belonging to this section (after stripping common XML indent).
    lines: Vec<String>,
}

fn parse_opensong_lyrics(raw: &str) -> ParsedLyrics {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let raw_lines: Vec<&str> = normalized.lines().collect();
    let base_indent = detect_xml_base_indent(&raw_lines);

    let lines: Vec<String> = raw_lines
        .iter()
        .map(|line| strip_leading_spaces(line, base_indent).to_owned())
        .collect();

    // Detect if a real-world exporter consistently prepended an extra space after `.` on every
    // chord line (e.g. `. D   A` over ` Herr, ich suche`) so chord alignment snaps back by -1.
    let chord_col_shift = detect_spurious_chord_space_shift(&lines);

    let mut blocks: Vec<RawSectionBlock> = Vec::new();
    let mut current: Option<RawSectionBlock> = None;

    for line in lines {
        let trimmed = line.trim();

        // Column-0 `[SectionTag]` opens a new OpenSong section.
        if !line.starts_with(char::is_whitespace) && trimmed.starts_with('[') && trimmed.ends_with(']') {
            let inner = &trimmed[1..trimmed.len() - 1];
            if !inner.is_empty() && !inner.contains('[') && !inner.contains(']') {
                if let Some(prev) = current.take() {
                    blocks.push(prev);
                }
                let (sec_type, label) = classify_opensong_section_tag(inner);
                current = Some(RawSectionBlock {
                    raw_tag: inner.trim().to_owned(),
                    section_type: sec_type,
                    label,
                    aliases: vec![inner.trim().to_owned()],
                    lines: Vec::new(),
                });
                continue;
            }
        }

        if current.is_none() {
            if trimmed.is_empty() || trimmed == "---" || trimmed == "-!!" {
                continue;
            }
            current = Some(RawSectionBlock {
                raw_tag: "V1".to_owned(),
                section_type: "verse".to_owned(),
                label: "Verse 1".to_owned(),
                aliases: vec!["V1".to_owned()],
                lines: Vec::new(),
            });
        }

        if let Some(block) = current.as_mut() {
            block.lines.push(line);
        }
    }

    if let Some(last) = current.take() {
        blocks.push(last);
    }

    let mut entries: Vec<ParsedSectionEntry> = Vec::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for mut block in blocks {
        let has_numbered_verses = block.lines.iter().any(|l| is_numbered_verse_line(l));
        if has_numbered_verses {
            let multi_entries = finalize_numbered_verse_block(
                &block,
                chord_col_shift,
                &mut type_counters,
            );
            entries.extend(multi_entries);
            continue;
        }

        // Real-world quirk: some exporters put `[V1]`, `[V2]`, `[V3]` on every block and embed
        // the real heading as the first lyric line (` [Intro]`, ` [Verse 1]`, ` [Chorus]`).
        let mut start_idx = 0usize;
        while start_idx < block.lines.len() && block.lines[start_idx].trim().is_empty() {
            start_idx += 1;
        }
        if start_idx < block.lines.len() {
            let first_trimmed = block.lines[start_idx].trim();
            if let Some((embedded_type, embedded_label, embedded_raw)) =
                parse_embedded_bracket_heading(first_trimmed)
            {
                block.section_type = embedded_type;
                block.label = embedded_label;
                if !block
                    .aliases
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(&embedded_raw))
                {
                    block.aliases.push(embedded_raw);
                }
                start_idx += 1;
            }
        }

        let body_lines = convert_single_track_lines(&block.lines[start_idx..], chord_col_shift);
        let chordpro = body_lines.join("\n").trim().to_owned();
        if chordpro.is_empty() {
            continue;
        }

        let id = next_section_id(&block.section_type, &mut type_counters);
        let section = Section {
            id: id.clone(),
            section_type: block.section_type,
            label: block.label.clone(),
            chordpro,
        };

        let mut aliases = block.aliases;
        aliases.push(id.clone());
        aliases.push(block.label.clone());
        entries.push(ParsedSectionEntry { section, aliases });
    }

    ParsedLyrics { entries }
}

fn finalize_numbered_verse_block(
    block: &RawSectionBlock,
    chord_col_shift: usize,
    type_counters: &mut BTreeMap<String, usize>,
) -> Vec<ParsedSectionEntry> {
    let mut tracks: BTreeMap<u8, Vec<String>> = BTreeMap::new();
    let mut shared_prefix_comments: Vec<String> = Vec::new();
    let mut pending_chord: Option<String> = None;

    for raw_line in &block.lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if let Some(chords) = pending_chord.take() {
                let formatted = format_standalone_chord_line(&chords);
                if !formatted.is_empty() {
                    for lines in tracks.values_mut() {
                        lines.push(formatted.clone());
                    }
                }
            }
            continue;
        }
        if trimmed == "---" || trimmed == "-!!" {
            pending_chord = None;
            continue;
        }
        if let Some(comment_rest) = raw_line.strip_prefix(';') {
            pending_chord = None;
            let comment = comment_rest.trim();
            if !comment.is_empty() {
                let directive = format!("{{comment: {comment}}}");
                if tracks.is_empty() {
                    shared_prefix_comments.push(directive);
                } else {
                    for lines in tracks.values_mut() {
                        lines.push(directive.clone());
                    }
                }
            }
            continue;
        }
        if let Some(chord_rest) = raw_line.strip_prefix('.') {
            if let Some(prev) = pending_chord.take() {
                let formatted = format_standalone_chord_line(&prev);
                if !formatted.is_empty() {
                    for lines in tracks.values_mut() {
                        lines.push(formatted.clone());
                    }
                }
            }
            pending_chord = Some(chord_rest.to_owned());
            continue;
        }
        if is_numbered_verse_line(raw_line) {
            let digit = raw_line.as_bytes()[0] - b'0';
            let lyric_rest = &raw_line[1..];
            let merged = merge_and_clean_opensong_line(
                pending_chord.as_deref(),
                lyric_rest,
                chord_col_shift,
            );
            let entry = tracks.entry(digit).or_insert_with(|| shared_prefix_comments.clone());
            push_opensong_formatted_lines(entry, merged);
            continue;
        }

        // Unnumbered lyric line inside a numbered block: apply to all existing tracks or track 1.
        let lyric_rest = raw_line.strip_prefix(' ').unwrap_or(raw_line);
        let merged = merge_and_clean_opensong_line(
            pending_chord.take().as_deref(),
            lyric_rest,
            chord_col_shift,
        );
        if tracks.is_empty() {
            let entry = tracks.entry(1).or_insert_with(|| shared_prefix_comments.clone());
            push_opensong_formatted_lines(entry, merged);
        } else {
            for lines in tracks.values_mut() {
                push_opensong_formatted_lines(lines, merged.clone());
            }
        }
    }

    if let Some(chords) = pending_chord.take() {
        let formatted = format_standalone_chord_line(&chords);
        if !formatted.is_empty() {
            for lines in tracks.values_mut() {
                lines.push(formatted.clone());
            }
        }
    }

    let base_prefix = block
        .raw_tag
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>();
    let base_tag = if base_prefix.is_empty() {
        "V".to_owned()
    } else {
        base_prefix.to_ascii_uppercase()
    };

    let mut result = Vec::new();
    for (num, lines) in tracks {
        let chordpro = lines.join("\n").trim().to_owned();
        if chordpro.is_empty() {
            continue;
        }
        let sec_type = if block.section_type.is_empty() {
            "verse".to_owned()
        } else {
            block.section_type.clone()
        };
        let label = format!("{} {num}", base_label_for_type(&sec_type));
        let id = next_section_id(&sec_type, type_counters);
        let section = Section {
            id: id.clone(),
            section_type: sec_type,
            label: label.clone(),
            chordpro,
        };

        let mut aliases = vec![
            format!("{base_tag}{num}"),
            block.raw_tag.clone(),
            id.clone(),
            label.clone(),
        ];
        if base_tag != "V" {
            aliases.push(format!("V{num}"));
        }
        result.push(ParsedSectionEntry { section, aliases });
    }
    result
}

fn convert_single_track_lines(lines: &[String], chord_col_shift: usize) -> Vec<String> {
    let mut output: Vec<String> = Vec::new();
    let mut pending_chord: Option<String> = None;

    for raw_line in lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if let Some(chords) = pending_chord.take() {
                let formatted = format_standalone_chord_line(&chords);
                if !formatted.is_empty() {
                    output.push(formatted);
                }
            }
            if !output.is_empty() && !output.last().is_some_and(|l| l.is_empty()) {
                output.push(String::new());
            }
            continue;
        }

        if trimmed == "---" || trimmed == "-!!" {
            if let Some(chords) = pending_chord.take() {
                let formatted = format_standalone_chord_line(&chords);
                if !formatted.is_empty() {
                    output.push(formatted);
                }
            }
            continue;
        }

        if let Some(comment_rest) = raw_line.strip_prefix(';') {
            if let Some(chords) = pending_chord.take() {
                let formatted = format_standalone_chord_line(&chords);
                if !formatted.is_empty() {
                    output.push(formatted);
                }
            }
            let comment = comment_rest.trim();
            if !comment.is_empty() {
                output.push(format!("{{comment: {comment}}}"));
            }
            continue;
        }

        if let Some(chord_rest) = raw_line.strip_prefix('.') {
            if let Some(prev) = pending_chord.take() {
                let formatted = format_standalone_chord_line(&prev);
                if !formatted.is_empty() {
                    output.push(formatted);
                }
            }
            pending_chord = Some(chord_rest.to_owned());
            continue;
        }

        let lyric_rest = raw_line.strip_prefix(' ').unwrap_or(raw_line);

        // Quirk: some exporters duplicate an instrumental chord line as an identical lyric line
        // (e.g. `.D A G G` followed by ` D A G G`). Emit it once as `[D] [A] [G] [G]`.
        if let Some(chords) = pending_chord.as_deref() {
            if is_duplicate_chord_only_line(chords, lyric_rest) {
                let formatted = format_standalone_chord_line(chords);
                pending_chord = None;
                if !formatted.is_empty() {
                    output.push(formatted);
                }
                continue;
            }
        }

        let merged = merge_and_clean_opensong_line(
            pending_chord.take().as_deref(),
            lyric_rest,
            chord_col_shift,
        );
        push_opensong_formatted_lines(&mut output, merged);
    }

    if let Some(chords) = pending_chord.take() {
        let formatted = format_standalone_chord_line(&chords);
        if !formatted.is_empty() {
            output.push(formatted);
        }
    }

    while output.last().is_some_and(|l| l.is_empty()) {
        output.pop();
    }
    output
}

#[derive(Clone)]
struct FormattedLineResult {
    lines: Vec<String>,
    trailing_slide_break: bool,
}

fn push_opensong_formatted_lines(target: &mut Vec<String>, formatted: FormattedLineResult) {
    for line in formatted.lines {
        if line.is_empty() && target.last().is_some_and(|prev| prev.is_empty()) {
            continue;
        }
        target.push(line);
    }
    if formatted.trailing_slide_break
        && !target.is_empty()
        && !target.last().is_some_and(|prev| prev.is_empty())
    {
        target.push(String::new());
    }
}

fn merge_and_clean_opensong_line(
    chord_rest: Option<&str>,
    lyric_rest: &str,
    chord_col_shift: usize,
) -> FormattedLineResult {
    let raw_merged = if let Some(chords) = chord_rest {
        merge_chord_and_lyric_line(chords, lyric_rest, chord_col_shift)
    } else {
        lyric_rest.to_owned()
    };

    let without_underscores = strip_opensong_underscores(&raw_merged);
    let trimmed = without_underscores.trim();
    let trailing_slide_break = trimmed.ends_with("||");
    let body = trimmed.strip_suffix("||").unwrap_or(trimmed);

    let mut out_lines = Vec::new();
    let slide_parts: Vec<&str> = body.split("||").collect();
    for (slide_idx, slide_part) in slide_parts.iter().enumerate() {
        if slide_idx > 0 && !out_lines.is_empty() && !out_lines.last().is_some_and(String::is_empty)
        {
            out_lines.push(String::new());
        }
        for line_part in slide_part.split('|') {
            let cleaned = line_part.trim();
            if !cleaned.is_empty() {
                out_lines.push(cleaned.to_owned());
            }
        }
    }

    FormattedLineResult {
        lines: out_lines,
        trailing_slide_break,
    }
}

/// Inserts positioned chords from an OpenSong `.` chord line into the matching lyric line
/// using character column indices (before stripping `_` alignment fillers or leading spaces).
fn merge_chord_and_lyric_line(
    chord_rest: &str,
    lyric_rest: &str,
    chord_col_shift: usize,
) -> String {
    let positioned = extract_positioned_chords(chord_rest, chord_col_shift);
    if positioned.is_empty() {
        return lyric_rest.to_owned();
    }

    let lyric_chars: Vec<char> = lyric_rest.chars().collect();
    let mut out = String::with_capacity(lyric_rest.len() + positioned.len() * 6);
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
            if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('_') {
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

    out
}

/// Strips OpenSong `_` melisma/alignment filler characters outside `[Chord]` brackets.
/// When underscores separate two adjacent chords (`[A2]_[A]`), replaces them with a single space
/// so adjacent chords remain readable as `[A2] [A]`.
fn strip_opensong_underscores(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut in_bracket = false;
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '[' {
            in_bracket = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ']' {
            in_bracket = false;
            out.push(ch);
            i += 1;
            continue;
        }
        if !in_bracket && ch == '_' {
            let prev_is_close_bracket = out.ends_with(']');
            while i < chars.len() && chars[i] == '_' {
                i += 1;
            }
            let next_is_open_bracket = chars.get(i).copied() == Some('[');
            if prev_is_close_bracket && next_is_open_bracket {
                out.push(' ');
            }
            continue;
        }
        out.push(ch);
        i += 1;
    }

    out
}

fn extract_positioned_chords(chord_rest: &str, col_shift: usize) -> Vec<(usize, String)> {
    let chars: Vec<char> = chord_rest.chars().collect();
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
        let cleaned = raw.trim_matches(|c: char| matches!(c, '|' | ',' | '.'));
        if !cleaned.is_empty() && is_opensong_chord_token(cleaned) {
            result.push((start.saturating_sub(col_shift), cleaned.to_owned()));
        }
    }
    result
}

fn format_standalone_chord_line(chord_rest: &str) -> String {
    chord_rest
        .split_whitespace()
        .filter_map(|token| {
            let cleaned = token.trim_matches(|c: char| matches!(c, '|' | ',' | '.'));
            if cleaned.is_empty() {
                None
            } else if is_opensong_chord_token(cleaned) {
                Some(format!("[{cleaned}]"))
            } else {
                Some(token.to_owned())
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_duplicate_chord_only_line(chord_rest: &str, lyric_rest: &str) -> bool {
    let chord_tokens: Vec<&str> = chord_rest
        .split_whitespace()
        .map(|t| t.trim_matches(|c: char| matches!(c, '|' | ',' | '.')))
        .filter(|t| !t.is_empty())
        .collect();
    let lyric_tokens: Vec<&str> = lyric_rest
        .split_whitespace()
        .map(|t| t.trim_matches(|c: char| matches!(c, '|' | ',' | '.')))
        .filter(|t| !t.is_empty())
        .collect();

    !chord_tokens.is_empty()
        && chord_tokens == lyric_tokens
        && chord_tokens.iter().all(|t| is_opensong_chord_token(t))
}

fn is_opensong_chord_token(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    if token.eq_ignore_ascii_case("N.C.") || token.eq_ignore_ascii_case("NC") {
        return true;
    }
    let first = token.chars().next().unwrap_or_default();
    if !matches!(first, 'A'..='G' | 'H') {
        return false;
    }
    if is_chord_token(token) {
        return true;
    }
    // OpenSong charts commonly use shorthand like `A4`, `D2`, `G2`, `Bm7/F#`, `Cadd9`.
    let base = token.split('/').next().unwrap_or(token);
    let mut chars = base.chars();
    let Some(root) = chars.next() else {
        return false;
    };
    if !matches!(root, 'A'..='G' | 'H') {
        return false;
    }
    let rest: String = chars.collect();
    let rest = rest
        .strip_prefix('#')
        .or_else(|| rest.strip_prefix('b'))
        .unwrap_or(&rest);
    matches!(
        rest,
        "2" | "4" | "5" | "6" | "7" | "9" | "11" | "13" | "m2" | "m4" | "m6" | "m7" | "m9"
            | "sus2" | "sus4" | "sus" | "add2" | "add4" | "add9" | "maj7" | "maj9" | "dim"
            | "dim7" | "aug" | "7sus4"
    )
}

/// Detects whether a dirty exporter added a spurious extra space after `.` on EVERY chord line
/// (e.g. `. D   A` over ` Herr, ich suche`), causing every chord in the song to be shifted right
/// by 1 column off word boundaries.
fn detect_spurious_chord_space_shift(lines: &[String]) -> usize {
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    let mut pending_chord: Option<&str> = None;

    for line in lines {
        if let Some(chord_rest) = line.strip_prefix('.') {
            pending_chord = Some(chord_rest);
            continue;
        }
        if let Some(chord_rest) = pending_chord.take() {
            if let Some(lyric_rest) = line.strip_prefix(' ') {
                if !lyric_rest.trim().is_empty() && !is_duplicate_chord_only_line(chord_rest, lyric_rest) {
                    pairs.push((chord_rest, lyric_rest));
                }
            }
        }
    }

    if pairs.len() < 2 {
        return 0;
    }

    // Only consider -1 shift if EVERY chord line has a leading space after `.` and at least one
    // lyric line starts directly at column 0 (no extra indentation matching the chord line).
    if !pairs.iter().all(|(chords, _)| chords.starts_with(' ')) {
        return 0;
    }
    if !pairs
        .iter()
        .any(|(_, lyrics)| !lyrics.starts_with(' ') && !lyrics.is_empty())
    {
        return 0;
    }

    let mut hits_unshifted = 0usize;
    let mut hits_shifted = 0usize;
    let mut total_chords = 0usize;

    for &(chord_rest, lyric_rest) in &pairs {
        let lyric_chars: Vec<char> = lyric_rest.chars().collect();
        for (col, _) in extract_positioned_chords(chord_rest, 0) {
            total_chords += 1;
            if is_word_start_at(&lyric_chars, col) {
                hits_unshifted += 1;
            }
            if col > 0 && is_word_start_at(&lyric_chars, col - 1) {
                hits_shifted += 1;
            }
        }
    }

    if total_chords >= 4 && hits_shifted >= hits_unshifted.saturating_mul(2) && hits_shifted >= 4 {
        1
    } else {
        0
    }
}

fn is_word_start_at(chars: &[char], idx: usize) -> bool {
    let Some(&ch) = chars.get(idx) else {
        return false;
    };
    if !ch.is_alphabetic() {
        return false;
    }
    if idx == 0 {
        return true;
    }
    let prev = chars[idx - 1];
    prev.is_whitespace() || matches!(prev, ',' | '.' | ';' | ':' | '!' | '?' | '(' | '"' | '\'')
}

fn detect_xml_base_indent(lines: &[&str]) -> usize {
    let mut min_indent: Option<usize> = None;
    for &line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Only measure structural markers (`[Section]`, `.Chords`, `;Comment`) that belong at col 0.
        if trimmed.starts_with('[') || trimmed.starts_with('.') || trimmed.starts_with(';') {
            let leading = line.chars().take_while(|&c| c == ' ').count();
            // Do NOT count leading spaces on embedded headings like ` [Intro]` when other `[V1]`
            // lines already sit at column 0.
            if leading == 0 {
                return 0;
            }
            min_indent = Some(min_indent.map_or(leading, |cur| cur.min(leading)));
        }
    }
    min_indent.unwrap_or(0)
}

fn strip_leading_spaces(line: &str, count: usize) -> &str {
    if count == 0 {
        return line;
    }
    let mut byte_idx = 0usize;
    let mut stripped = 0usize;
    for ch in line.chars() {
        if stripped >= count || ch != ' ' {
            break;
        }
        byte_idx += ch.len_utf8();
        stripped += 1;
    }
    &line[byte_idx..]
}

fn is_numbered_verse_line(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() >= 2 && matches!(bytes[0], b'1'..=b'9')
}

fn parse_embedded_bracket_heading(trimmed: &str) -> Option<(String, String, String)> {
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    if inner.is_empty()
        || inner.contains('[')
        || inner.contains(']')
        || is_opensong_chord_token(inner.trim())
    {
        return None;
    }
    let (sec_type, label) = classify_longhand_heading(inner)?;
    Some((sec_type, label, inner.trim().to_owned()))
}

fn classify_opensong_section_tag(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(longhand) = classify_longhand_heading(trimmed) {
        return longhand;
    }

    // Official OpenSong shorthand tags: V, V1, V2, C, C1, B, B1, P, P1, T, T1, E, I, O, R, M.
    let upper = trimmed.to_ascii_uppercase();
    let mut chars = upper.chars();
    let Some(first) = chars.next() else {
        return ("other".to_owned(), "Section".to_owned());
    };
    let rest: String = chars.collect();
    let is_short_suffix = rest.is_empty()
        || rest.chars().all(|c| c.is_ascii_digit())
        || (rest.ends_with('L') && rest[..rest.len() - 1].chars().all(|c| c.is_ascii_digit()));

    if is_short_suffix {
        let (sec_type, base_label) = match first {
            'V' => ("verse", "Verse"),
            'C' => ("chorus", "Chorus"),
            'B' => ("bridge", "Bridge"),
            'P' => ("pre_chorus", "Pre-Chorus"),
            'T' => ("tag", "Tag"),
            'E' => ("ending", "Ending"),
            'I' => ("intro", "Intro"),
            'O' => ("outro", "Outro"),
            'R' => ("refrain", "Refrain"),
            _ => ("other", trimmed),
        };
        let label = if rest.is_empty() {
            base_label.to_owned()
        } else {
            format!("{base_label} {rest}")
        };
        return (sec_type.to_owned(), label);
    }

    ("other".to_owned(), trimmed.to_owned())
}

fn classify_longhand_heading(raw: &str) -> Option<(String, String)> {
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
                if suffix.split_whitespace().count() > 2 {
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
    None
}

fn base_label_for_type(section_type: &str) -> &'static str {
    match section_type {
        "verse" => "Verse",
        "chorus" => "Chorus",
        "refrain" => "Refrain",
        "pre_chorus" => "Pre-Chorus",
        "post_chorus" => "Post-Chorus",
        "bridge" => "Bridge",
        "intro" => "Intro",
        "outro" => "Outro",
        "ending" => "Ending",
        "coda" => "Coda",
        "tag" => "Tag",
        "instrumental" => "Instrumental",
        _ => "Section",
    }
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
        "instrumental" => "inst",
        _ => "s",
    };
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    format!("{prefix}{count}")
}

fn resolve_presentation(presentation_raw: &str, entries: &[ParsedSectionEntry]) -> Vec<String> {
    if presentation_raw.trim().is_empty() {
        return entries.iter().map(|e| e.section.id.clone()).collect();
    }

    let mut resolved = Vec::new();
    for token in presentation_raw.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';'));
        if cleaned.is_empty() {
            continue;
        }

        // 1. Exact alias match (may match multiple sections when `[V]` expanded into V1/V2/V3).
        let exact_matches: Vec<&ParsedSectionEntry> = entries
            .iter()
            .filter(|entry| {
                entry
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(cleaned))
            })
            .collect();
        if !exact_matches.is_empty() {
            for entry in exact_matches {
                resolved.push(entry.section.id.clone());
            }
            continue;
        }

        // 2. Shorthand type fallback (e.g. `C` -> first `chorus` even if tagged `[C1]`).
        let (target_type, target_label) = classify_opensong_section_tag(cleaned);
        if let Some(entry) = entries.iter().find(|entry| {
            entry.section.label.eq_ignore_ascii_case(&target_label)
                || entry.section.section_type == target_type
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

/// Escapes bare `&` characters that are not already part of a valid XML entity reference.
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
    for part in raw.split([';', '/', '|']) {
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

fn extract_numeric_bpm(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let without_unit = trimmed
        .strip_suffix("BPM")
        .or_else(|| trimmed.strip_suffix("bpm"))
        .unwrap_or(trimmed)
        .trim();
    if !without_unit.is_empty() && without_unit.chars().all(|c| c.is_ascii_digit()) {
        Some(without_unit.to_owned())
    } else {
        None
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
    use crate::chordpro::strip_chord_tags;

    #[test]
    fn imports_full_official_opensong_xml_with_all_metadata_and_lyrics_features() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<song>
  <title>Morning River Song</title>
  <aka>River of Dawn, Golden Light</aka>
  <author>Alex Sample; Jamie Demo</author>
  <copyright>© 2026 Synthetic Music Press</copyright>
  <presentation>V1 C1 V2 C1 B1 C1</presentation>
  <hymn_number>412</hymn_number>
  <capo print="true">2</capo>
  <tempo>88</tempo>
  <timesig>3/4</timesig>
  <ccli>9876543</ccli>
  <theme>Worship: Gratitude; Nature</theme>
  <alttheme>Morning</alttheme>
  <key>G</key>
  <key_line>Clear waters run across the stone</key_line>
  <user1>Acoustic Set</user1>
  <user2>Key of G</user2>
  <user3>Slow Build</user3>
  <notes>Start gently with fingerpicked guitar.</notes>
  <lyrics>[V1]
;Acoustic guitar only
.G           C         G
 Clear waters run across the stone,
.Em7                 D4    D
 Bright sunlight wakes the va_lley floor. ||
.C           G         D
 We lift our voices to the sky.
---
[C1]
.  G         D
   Singing in the morning light, | holding on to hope tonight
.  Em7             C
   Every shadow fades away.
-!!
[V2]
.G           C         G
 New melodies begin to rise,
.Em7         D         G
 Beneath the wide and open skies.

[B1]
.C           D
 Carry us across the stream,
.Em7         C
 Into the quiet morning gleam.</lyrics>
</song>"#;

        let songs = import_bytes(xml.as_bytes(), "Morning River Song").expect("parse OpenSong XML");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.slug, "morning-river-song");
        let layer = &song.languages["en"];
        assert_eq!(layer.title, "Morning River Song");
        assert_eq!(layer.alt_titles, vec!["River of Dawn", "Golden Light"]);
        assert_eq!(layer.notes, "Start gently with fingerpicked guitar.");

        assert_eq!(song.metadata.copyright, "2026 Synthetic Music Press");
        assert_eq!(song.metadata.credits.len(), 2);
        assert_eq!(song.metadata.credits[0].name, "Alex Sample");
        assert_eq!(song.metadata.credits[1].name, "Jamie Demo");
        assert_eq!(song.metadata.legal_refs.len(), 1);
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "9876543");
        assert_eq!(song.metadata.references.len(), 1);
        assert_eq!(song.metadata.references[0].source, "HymnBook");
        assert_eq!(song.metadata.references[0].value, "412");
        assert_eq!(
            song.metadata.categories,
            vec!["Worship: Gratitude", "Nature", "Morning"]
        );

        assert_eq!(song.musical.original_key, "G");
        assert_eq!(song.musical.capo, "2");
        assert_eq!(song.musical.bpm, "88");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(
            song.musical.default_arrangement,
            vec!["v1", "c1", "v2", "c1", "b1", "c1"]
        );

        let custom = song.custom_fields.as_ref().expect("custom fields");
        assert_eq!(custom["key_line"], "Clear waters run across the stone");
        assert_eq!(custom["user1"], "Acoustic Set");
        assert_eq!(custom["user2"], "Key of G");
        assert_eq!(custom["user3"], "Slow Build");

        // V1: comment converted, underscore stripped, || became a blank line separator, --- ignored
        assert_eq!(layer.sections.len(), 4);
        let v1 = &layer.sections[0];
        assert_eq!(v1.id, "v1");
        assert_eq!(v1.section_type, "verse");
        assert!(v1.chordpro.contains("{comment: Acoustic guitar only}"));
        assert!(v1.chordpro.contains("[G]Clear waters[C] run acros[G]s the stone,"));
        assert!(v1.chordpro.contains("valley floor."));
        assert!(!v1.chordpro.contains('_'));
        assert!(!v1.chordpro.contains("||"));
        assert!(!v1.chordpro.contains("---"));
        assert!(v1.chordpro.contains("\n\n[C]We lift our"));

        // C1: indented chorus aligns cleanly, single | splits line, -!! ignored
        let c1 = &layer.sections[1];
        assert_eq!(c1.id, "c1");
        assert_eq!(c1.section_type, "chorus");
        assert!(c1.chordpro.contains("[G]Singing in[D] the morning light,"));
        assert!(c1.chordpro.contains("\nholding on to hope tonight\n"));
        assert!(!c1.chordpro.contains("-!!"));
    }

    #[test]
    fn expands_official_numbered_multiverse_block_sharing_chord_lines() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<song>
  <title>Lantern Walk</title>
  <presentation>V1 C V2 C</presentation>
  <key>D</key>
  <lyrics>[V]
.D          G          D
1Lanterns shine along the quiet lane
2Footsteps echo gently in the rain
.Bm7        A4         A
1Guiding travelers toward the home
2Calling wanderers no more to roam

[C]
.G          A          D
 Hold the flame against the night</lyrics>
</song>"#;

        let songs = import_bytes(xml.as_bytes(), "Lantern Walk").expect("parse multi-verse");
        let song = &songs[0];
        let sections = &song.languages["en"].sections;

        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(sections[0].label, "Verse 1");
        assert_eq!(sections[1].id, "v2");
        assert_eq!(sections[1].label, "Verse 2");
        assert_eq!(sections[2].id, "c1");
        assert_eq!(sections[2].label, "Chorus");

        assert!(sections[0].chordpro.contains("[D]Lanterns sh[G]ine along t[D]he quiet lane"));
        assert!(sections[1].chordpro.contains("[D]Footsteps e[G]cho gently [D]in the rain"));
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn handles_dirty_real_world_exporter_quirks_cleanly() {
        // Synthetic German sample reproducing real-world exporter patterns:
        // - Blind `[V1]`/`[V2]`/`[V3]` tags with embedded ` [Intro]`/` [Verse 1]`/` [Chorus]`
        // - Duplicate chord-only lyric line in Intro
        // - Spurious extra space after `.` on every chord line (`. D ...` over ` Heute ...`)
        // - Trailing `__` chord alignment fillers and unescaped `&` in `<author>`
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><song><title>Morgenlicht im Tal</title>\r\n",
            "<author>Clara Muster & Jonas Beispiel</author>\r\n",
            "<aka>Licht am Berg, Ruhiger Pfad</aka>\r\n",
            "<key>D</key>\r\n",
            "<lyrics>[V1]\r\n",
            " [Intro]\r\n",
            ".D A G G\r\n",
            " D A G G\r\n",
            "\r\n",
            "[V2]\r\n",
            " [Verse 1]\r\n",
            ". D     A              G\r\n",
            " Heute suchen wir die Stille\r\n",
            ".     Em                A2  A\r\n",
            " und gehen weiter bis ans Ziel__\r\n",
            "\r\n",
            "[V3]\r\n",
            " [Chorus]\r\n",
            ".             D       A       G\r\n",
            " Du bist ein starker Fels im Sturm,\r\n",
            ".     Em       A      D\r\n",
            " wir finden Ruhe hier bei dir.</lyrics>\r\n",
            "</song>"
        );

        let songs =
            import_bytes(xml.as_bytes(), "morgenlicht im tal i100001").expect("parse dirty OpenSong");
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.metadata.credits[0].name, "Clara Muster & Jonas Beispiel");
        let layer = &song.languages["de"];
        assert_eq!(layer.alt_titles, vec!["Licht am Berg", "Ruhiger Pfad"]);
        assert_eq!(layer.sections.len(), 3);

        // Intro upgraded from [V1] + deduplicated chord line
        assert_eq!(layer.sections[0].section_type, "intro");
        assert_eq!(layer.sections[0].label, "Intro");
        assert_eq!(layer.sections[0].chordpro, "[D] [A] [G] [G]");

        // Verse 1 upgraded from [V2], +1 shift auto-corrected so `[D]` lands on `Heute`
        assert_eq!(layer.sections[1].section_type, "verse");
        assert_eq!(layer.sections[1].label, "Verse 1");
        assert!(
            layer.sections[1]
                .chordpro
                .starts_with("[D]Heute [A]suchen wir die [G]Stille"),
            "got: {}",
            layer.sections[1].chordpro
        );
        assert!(
            layer.sections[1].chordpro.contains("und [Em]gehen"),
            "got: {}",
            layer.sections[1].chordpro
        );
        assert!(!layer.sections[1].chordpro.contains('_'));
        assert_eq!(
            strip_chord_tags(layer.sections[1].chordpro.lines().nth(1).unwrap()),
            "und gehen weiter bis ans Ziel"
        );

        // Chorus upgraded from [V3]
        assert_eq!(layer.sections[2].section_type, "chorus");
        assert_eq!(layer.sections[2].label, "Chorus");
        assert!(!layer.sections[2].chordpro.contains("[Chorus]"));
        assert!(
            layer.sections[2].chordpro.contains("[D]starker"),
            "got: {}",
            layer.sections[2].chordpro
        );
    }

    #[test]
    fn rejects_openlyrics_xml_and_non_opensong_inputs() {
        let openlyrics = r#"<?xml version="1.0" encoding="UTF-8"?>
<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.9">
  <properties><titles><title>Test</title></titles></properties>
  <lyrics><verse name="v1"><lines>Hello</lines></verse></lyrics>
</song>"#;
        assert!(matches!(
            import_bytes(openlyrics.as_bytes(), "test.xml"),
            Err(OpenSongError::NotOpenSong)
        ));

        assert!(matches!(
            import_bytes(br#"{"title":"Not XML"}"#, "song.json"),
            Err(OpenSongError::NotOpenSong)
        ));
    }

    #[test]
    fn imports_opensongapp_osb_zip_archive_with_folder_categories_and_skips_non_songs() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();

            zip.start_file("Songs/Worship/Morning Song", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<song><title>Morning Song</title><key>G</key><lyrics>[V1]
.G     C
 Morning light awakens
</lyrics></song>"#,
            )
            .unwrap();

            zip.start_file("Songs/MAIN/Quiet Hymn", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<song><title>Quiet Hymn</title><key>D</key><lyrics>[V1]
.D     A
 Still waters flow
</lyrics></song>"#,
            )
            .unwrap();

            zip.start_file("Songs/Christmas/Winter Star.xml", opts)
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<song><title>Winter Star</title><theme>Advent</theme><lyrics>[V1]
.C     F
 Bright star shines above
</lyrics></song>"#,
            )
            .unwrap();

            // Non-song entries that must be skipped silently
            zip.start_file("Sets/Sunday Set", opts).unwrap();
            zip.write_all(br#"<?xml version="1.0"?><set name="Sunday"></set>"#)
                .unwrap();
            zip.start_file("Backgrounds/sky.jpg", opts).unwrap();
            zip.write_all(&[0xFF, 0xD8, 0xFF, 0x00, 0x10]).unwrap();
            zip.start_file("__MACOSX/Songs/._Morning Song", opts)
                .unwrap();
            zip.write_all(b"appledouble").unwrap();
            zip.start_file("Settings/preferences.json", opts).unwrap();
            zip.write_all(br#"{"theme":"dark"}"#).unwrap();

            zip.finish().unwrap();
        }

        let songs = import_bytes(buf.get_ref(), "OpenSongBackup.osb").expect("import .osb archive");
        assert_eq!(songs.len(), 3);

        // Sorted deterministically by archive path: Christmas, MAIN, Worship
        assert_eq!(songs[0].languages["en"].title, "Winter Star");
        assert_eq!(songs[0].metadata.categories, vec!["Advent", "Christmas"]);

        assert_eq!(songs[1].languages["en"].title, "Quiet Hymn");
        assert!(songs[1].metadata.categories.is_empty());

        assert_eq!(songs[2].languages["en"].title, "Morning Song");
        assert_eq!(songs[2].metadata.categories, vec!["Worship"]);
    }

    #[test]
    fn rejects_empty_or_songless_osb_zip_archive() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();
            zip.start_file("Backgrounds/note.txt", opts).unwrap();
            zip.write_all(b"not a song").unwrap();
            zip.finish().unwrap();
        }

        assert!(matches!(
            import_bytes(buf.get_ref(), "empty.osb"),
            Err(OpenSongError::EmptyArchive)
        ));
    }
}
