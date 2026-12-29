use std::collections::{HashMap, HashSet};

use crate::data::linguistics::{is_syllabic_character, is_vowel};
use crate::data::music::{CHORD_MODIFIERS, CHORD_ROOT_NOTES};
use crate::data::sections::{
    END_DIRECTIVES, HEADING_PREFIXES, METADATA_DIRECTIVES, SECTION_TYPE_METADATA, START_DIRECTIVES,
};
use crate::model::Section;

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedSections {
    pub sections: Vec<Section>,
    pub arrangement: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SectionDetectionOptions {
    pub allow_ai_bracket_headings: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreatedSection {
    pub section: Section,
    pub chordpro: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChordLyricSegment {
    pub chord: Option<String>,
    pub lyrics: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SongViewLine {
    Empty,
    Comment(String),
    Lyrics {
        has_chords: bool,
        segments: Vec<ChordLyricSegment>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongViewSection {
    pub label: Option<String>,
    pub section_type: String,
    pub lines: Vec<SongViewLine>,
}

pub fn build_song_view(text: &str) -> Vec<SongViewSection> {
    let parsed = parse_explicit_sections(text);
    parsed
        .sections
        .into_iter()
        .map(|section| {
            let label = if section.section_type == "raw" || section.label.trim().is_empty() {
                None
            } else {
                Some(section.label)
            };
            let lines = section
                .chordpro
                .lines()
                .filter(|line| !is_metadata_directive(line.trim()))
                .map(parse_chordpro_line)
                .collect();
            SongViewSection {
                label,
                section_type: section.section_type,
                lines,
            }
        })
        .collect()
}

pub fn parse_chordpro_line(line: &str) -> SongViewLine {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return SongViewLine::Empty;
    }
    if let Some(comment) = parse_comment_directive(trimmed) {
        return SongViewLine::Comment(comment);
    }

    let mut segments: Vec<ChordLyricSegment> = Vec::new();
    let mut current_chord: Option<String> = None;
    let mut current_lyrics = String::new();
    let mut has_chords = false;
    let mut remaining = line;

    while let Some(start) = remaining.find('[') {
        current_lyrics.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find(']') else {
            current_lyrics.push_str(&remaining[start..]);
            remaining = "";
            break;
        };
        let token = &after_start[..end];
        if is_chord_token(token) {
            if current_chord.is_some() || !current_lyrics.is_empty() {
                segments.push(ChordLyricSegment {
                    chord: current_chord.take(),
                    lyrics: std::mem::take(&mut current_lyrics),
                });
            }
            current_chord = Some(token.trim().to_owned());
            has_chords = true;
        } else {
            current_lyrics.push_str(&remaining[start..start + end + 2]);
        }
        remaining = &after_start[end + 1..];
    }

    current_lyrics.push_str(remaining);
    if current_chord.is_some() || !current_lyrics.is_empty() {
        segments.push(ChordLyricSegment {
            chord: current_chord,
            lyrics: current_lyrics,
        });
    }

    SongViewLine::Lyrics {
        has_chords,
        segments,
    }
}

fn is_metadata_directive(line: &str) -> bool {
    let Some(inner) = line
        .strip_prefix('{')
        .and_then(|line| line.strip_suffix('}'))
    else {
        return false;
    };
    let name = inner
        .trim()
        .split_once(':')
        .map_or(inner.trim(), |(name, _)| name.trim())
        .to_ascii_lowercase();
    METADATA_DIRECTIVES.contains(&name.as_str())
}

pub fn create_section(
    section_type: &str,
    label: &str,
    chordpro: &str,
    existing_sections: &[Section],
) -> CreatedSection {
    let section_type = normalize_type(section_type);
    let label = if label.trim().is_empty() {
        default_label(&section_type).to_owned()
    } else {
        label.trim().to_owned()
    };
    let id = generate_id(&section_type, &label, existing_sections);
    let section = Section {
        id: id.clone(),
        section_type: section_type.clone(),
        label: label.clone(),
        chordpro: chordpro.trim().to_owned(),
    };

    CreatedSection {
        chordpro: render_section(&section),
        section,
    }
}

pub fn raw_sections(text: &str) -> ParsedSections {
    if text.is_empty() {
        return ParsedSections {
            sections: Vec::new(),
            arrangement: Vec::new(),
        };
    }

    let sections = vec![Section {
        id: "raw".to_owned(),
        section_type: "raw".to_owned(),
        label: String::new(),
        chordpro: text.to_owned(),
    }];
    arrangement_from(&sections)
}

pub fn parse_explicit_sections(text: &str) -> ParsedSections {
    let has_explicit_directives = text
        .lines()
        .any(|line| parse_directive(line.trim()).is_some());

    if !has_explicit_directives {
        return raw_sections(text);
    }

    let mut sections = Vec::new();
    let mut current: Option<Section> = None;
    let mut raw_lines: Vec<&str> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((section_type, label)) = parse_directive(trimmed) {
            flush_raw_lines(&mut raw_lines, &mut sections);
            if let Some(mut section) = current.take() {
                section.chordpro = section.chordpro.trim().to_owned();
                sections.push(section);
            }
            current = Some(new_section(
                &section_type,
                label.as_deref(),
                &sections,
                String::new(),
            ));
        } else if is_end_directive(trimmed) {
            if let Some(mut section) = current.take() {
                section.chordpro = section.chordpro.trim().to_owned();
                sections.push(section);
            }
        } else if let Some(section) = current.as_mut() {
            if !section.chordpro.is_empty() {
                section.chordpro.push('\n');
            }
            section.chordpro.push_str(line);
        } else {
            raw_lines.push(line);
        }
    }

    if let Some(mut section) = current.take() {
        section.chordpro = section.chordpro.trim().to_owned();
        sections.push(section);
    }
    flush_raw_lines(&mut raw_lines, &mut sections);

    arrangement_from(&sections)
}

fn flush_raw_lines(raw_lines: &mut Vec<&str>, sections: &mut Vec<Section>) {
    if let (Some(start), Some(end)) = (
        raw_lines.iter().position(|line| !line.trim().is_empty()),
        raw_lines.iter().rposition(|line| !line.trim().is_empty()),
    ) {
        let chordpro = raw_lines[start..=end].join("\n");
        let used: HashSet<_> = sections.iter().map(|section| section.id.as_str()).collect();
        let id = unique_id("raw", &used);
        sections.push(Section {
            id,
            section_type: "raw".to_owned(),
            label: String::new(),
            chordpro,
        });
    }
    raw_lines.clear();
}

pub fn detect_ai_bracket_tags(text: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for line in text.lines() {
        if let Some(tag) = parse_standalone_bracket_tag(line.trim()) {
            let formatted = format!("[{tag}]");
            if !tags.contains(&formatted) {
                tags.push(formatted);
            }
        }
    }
    tags
}

pub fn parse_chordpro_sections(text: &str) -> ParsedSections {
    parse_chordpro_sections_with_options(text, SectionDetectionOptions::default())
}

pub fn parse_chordpro_sections_with_options(
    text: &str,
    options: SectionDetectionOptions,
) -> ParsedSections {
    let structured = text.lines().any(|line| {
        let trimmed = line.trim();
        parse_directive(trimmed).is_some()
            || parse_heading(trimmed, options.allow_ai_bracket_headings).is_some()
    });

    if structured {
        parse_structured(text, options.allow_ai_bracket_headings)
    } else {
        parse_paragraphs(text)
    }
}

pub fn render_sections(sections: &[Section]) -> String {
    sections
        .iter()
        .map(|section| render_section(section))
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn extract_chords(text: &str) -> Vec<String> {
    let mut chords = Vec::new();
    let mut remaining = text;

    while let Some(start) = remaining.find('[') {
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find(']') else {
            break;
        };
        let token = &after_start[..end];
        if is_chord_token(token) {
            let chord = format!("[{token}]");
            if !chords.contains(&chord) {
                chords.push(chord);
            }
        }
        remaining = &after_start[end + 1..];
    }

    chords
}

pub fn copy_chords_by_syllables(source: &str, target: &str) -> String {
    let source_lines = source.split('\n').collect::<Vec<_>>();
    let target_lines = target.split('\n').collect::<Vec<_>>();

    target_lines
        .iter()
        .enumerate()
        .map(|(index, target_line)| {
            let source_line = source_lines.get(index).copied().unwrap_or("");
            copy_chords_for_line(source_line, target_line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn copy_chords_for_line(source_line: &str, target_line: &str) -> String {
    let mut source_chords = chord_occurrences(source_line)
        .into_iter()
        .map(|(index, chord)| (count_syllables(&source_line[..index]), chord))
        .collect::<Vec<_>>();
    source_chords.sort_by_key(|(syllables, _)| *syllables);

    let mut target_line = strip_chord_tags(target_line);
    for (syllables, chord) in source_chords.into_iter().rev() {
        let insertion = target_insertion_index(&target_line, syllables);
        target_line.insert_str(insertion, &chord);
    }
    target_line
}

fn chord_occurrences(line: &str) -> Vec<(usize, String)> {
    let mut occurrences = Vec::new();
    let mut offset = 0;
    let mut remaining = line;
    while let Some(start) = remaining.find('[') {
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find(']') else {
            break;
        };
        let token = &after_start[..end];
        if is_chord_token(token) {
            occurrences.push((offset + start, format!("[{token}]")));
        }
        let consumed = start + end + 2;
        offset += consumed;
        remaining = &remaining[consumed..];
    }
    occurrences
}

pub(crate) fn strip_chord_tags(line: &str) -> String {
    let mut output = String::new();
    let mut remaining = line;
    while let Some(start) = remaining.find('[') {
        output.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find(']') else {
            output.push_str(remaining);
            return output;
        };
        let token = &after_start[..end];
        let after_chord = &after_start[end + 1..];
        if !is_chord_token(token) {
            output.push_str(&remaining[..start + end + 2]);
            remaining = after_chord;
        } else if output.ends_with(' ') && after_chord.starts_with(' ') {
            remaining = &after_chord[1..];
        } else {
            remaining = after_chord;
        }
    }
    output.push_str(remaining);
    output
}

fn target_insertion_index(line: &str, syllables: usize) -> usize {
    if syllables == 0 {
        return 0;
    }

    let mut count = 0;
    let mut in_vowel_run = false;
    let mut reached = false;
    for (index, character) in line.char_indices() {
        if is_syllabic_character(character) {
            count += 1;
            in_vowel_run = false;
        } else if is_vowel(character) {
            if !in_vowel_run {
                count += 1;
            }
            in_vowel_run = true;
        } else {
            in_vowel_run = false;
        }

        if count >= syllables {
            reached = true;
        }
        if reached && character.is_whitespace() {
            return index + character.len_utf8();
        }
    }

    line.len()
}

pub fn count_syllables(line: &str) -> usize {
    let mut count = 0;
    let mut in_vowel_run = false;
    let mut in_chordpro_tag = false;

    for character in line.chars() {
        match character {
            '[' => {
                in_chordpro_tag = true;
                continue;
            }
            ']' if in_chordpro_tag => {
                in_chordpro_tag = false;
                continue;
            }
            _ if in_chordpro_tag => continue,
            character if is_syllabic_character(character) => {
                count += 1;
                in_vowel_run = false;
            }
            character if is_vowel(character) => {
                if !in_vowel_run {
                    count += 1;
                }
                in_vowel_run = true;
            }
            _ => in_vowel_run = false,
        }
    }

    count
}

pub fn is_chord_tag(tag: &str) -> bool {
    let Some(token) = tag.strip_prefix('[').and_then(|tag| tag.strip_suffix(']')) else {
        return false;
    };
    is_chord_token(token)
}

fn parse_structured(text: &str, allow_ai_bracket_headings: bool) -> ParsedSections {
    let mut sections = Vec::new();
    let mut current: Option<Section> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((section_type, label)) = parse_directive(trimmed) {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            current = Some(new_section(
                &section_type,
                label.as_deref(),
                &sections,
                String::new(),
            ));
        } else if let Some((section_type, label)) = parse_heading(trimmed, allow_ai_bracket_headings)
        {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            current = Some(new_section(
                &section_type,
                Some(&label),
                &sections,
                String::new(),
            ));
        } else if is_end_directive(trimmed) {
            if let Some(section) = current.take() {
                sections.push(section);
            }
        } else if trimmed.is_empty() && current.is_none() {
            continue;
        } else if let Some(section) = current.as_mut() {
            if !section.chordpro.is_empty() {
                section.chordpro.push('\n');
            }
            section.chordpro.push_str(line);
        } else {
            current = Some(new_section("verse", None, &sections, format!("{line}\n")));
        }
    }

    if let Some(section) = current {
        sections.push(section);
    }

    for section in &mut sections {
        section.chordpro = section.chordpro.trim().to_owned();
    }
    if sections.is_empty() {
        sections.push(new_section("verse", None, &sections, String::new()));
    }

    arrangement_from(&sections)
}

fn parse_paragraphs(text: &str) -> ParsedSections {
    let mut paragraphs = Vec::new();
    let mut paragraph = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !paragraph.trim().is_empty() {
                paragraphs.push(std::mem::take(&mut paragraph).trim().to_owned());
            }
        } else {
            if !paragraph.is_empty() {
                paragraph.push('\n');
            }
            paragraph.push_str(line);
        }
    }
    if !paragraph.trim().is_empty() {
        paragraphs.push(paragraph.trim().to_owned());
    }

    let mut counts = HashMap::new();
    for paragraph in &paragraphs {
        *counts
            .entry(normalize_for_comparison(paragraph))
            .or_insert(0usize) += 1;
    }

    let mut sections = Vec::new();
    let mut chorus_ids = HashMap::new();
    let mut verse_index = 1;
    for paragraph in paragraphs {
        let key = normalize_for_comparison(&paragraph);
        let repeated = counts.get(&key).copied().unwrap_or_default() >= 2;
        let (section_type, label, id) = if repeated {
            let next_id = format!("c{}", chorus_ids.len() + 1);
            let id = chorus_ids.entry(key).or_insert(next_id).clone();
            ("chorus", "Chorus".to_owned(), id)
        } else {
            let id = format!("v{verse_index}");
            verse_index += 1;
            ("verse", format!("Verse {}", verse_index - 1), id)
        };

        sections.push(Section {
            id,
            section_type: section_type.to_owned(),
            label,
            chordpro: paragraph,
        });
    }

    if sections.is_empty() {
        sections.push(new_section("verse", None, &sections, String::new()));
    }
    arrangement_from(&sections)
}

fn arrangement_from(sections: &[Section]) -> ParsedSections {
    ParsedSections {
        sections: sections.to_vec(),
        arrangement: sections.iter().map(|section| section.id.clone()).collect(),
    }
}

fn new_section(
    section_type: &str,
    label: Option<&str>,
    existing_sections: &[Section],
    chordpro: String,
) -> Section {
    let section_type = normalize_type(section_type);
    let label = label
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| default_label(&section_type))
        .to_owned();
    let id = generate_id(&section_type, &label, existing_sections);
    Section {
        id,
        section_type,
        label,
        chordpro,
    }
}

fn generate_id(section_type: &str, label: &str, existing_sections: &[Section]) -> String {
    let used: HashSet<_> = existing_sections
        .iter()
        .map(|section| section.id.as_str())
        .collect();
    if let Some(meta) = SECTION_TYPE_METADATA
        .iter()
        .find(|meta| meta.section_type == section_type)
    {
        return unique_id(meta.id_prefix, &used);
    }
    let slug = slugify(label);
    if slug.is_empty() {
        unique_id("part", &used)
    } else {
        unique_id(&slug, &used)
    }
}

fn unique_id(prefix: &str, used: &HashSet<&str>) -> String {
    let mut index = 1;
    loop {
        let candidate = format!("{prefix}{index}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
        index += 1;
    }
}

fn slugify(label: &str) -> String {
    let mut slug = String::new();
    let mut separated = false;
    for character in label.chars() {
        if character.is_alphanumeric() {
            if separated && !slug.is_empty() {
                slug.push('-');
            }
            slug.extend(character.to_lowercase());
            separated = false;
        } else {
            separated = true;
        }
    }
    slug
}

fn normalize_type(section_type: &str) -> String {
    let normalized = section_type.trim().to_ascii_lowercase().replace('-', "_");
    SECTION_TYPE_METADATA
        .iter()
        .find(|meta| meta.section_type == normalized)
        .map_or("custom", |meta| meta.section_type)
        .to_owned()
}

fn default_label(section_type: &str) -> &'static str {
    SECTION_TYPE_METADATA
        .iter()
        .find(|meta| meta.section_type == section_type)
        .map_or("Part", |meta| meta.default_label)
}

fn parse_directive(line: &str) -> Option<(String, Option<String>)> {
    let inner = line.strip_prefix('{')?.strip_suffix('}')?.trim();
    let (name, label) = inner
        .split_once(':')
        .map(|(name, label)| (name.trim(), Some(label.trim().to_owned())))
        .unwrap_or((inner, None));
    let normalized = name.to_ascii_lowercase().replace(['-', '_'], "");

    START_DIRECTIVES
        .iter()
        .find(|(directive, _)| *directive == normalized)
        .map(|(_, section_type)| ((*section_type).to_owned(), label))
}

fn is_end_directive(line: &str) -> bool {
    let Some(inner) = line
        .strip_prefix('{')
        .and_then(|line| line.strip_suffix('}'))
    else {
        return false;
    };
    let normalized = inner.trim().to_ascii_lowercase().replace(['-', '_'], "");
    END_DIRECTIVES.contains(&normalized.as_str())
}

fn parse_comment_directive(line: &str) -> Option<String> {
    let inner = line.strip_prefix('{')?.strip_suffix('}')?.trim();
    let (name, value) = inner.split_once(':')?;
    let name = name.trim();
    if name.eq_ignore_ascii_case("c") || name.eq_ignore_ascii_case("comment") {
        Some(value.trim().to_owned())
    } else {
        None
    }
}

fn parse_standalone_bracket_tag(line: &str) -> Option<String> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains('[') || inner.contains(']') {
        return None;
    }
    let trimmed = inner.trim();
    if trimmed.is_empty() || is_chord_token(trimmed) {
        return None;
    }
    Some(trimmed.to_owned())
}

fn parse_heading(line: &str, allow_ai_bracket_headings: bool) -> Option<(String, String)> {
    if let Some(label) = parse_comment_directive(line) {
        return heading_type(&label).map(|section_type| (section_type, label));
    }

    if allow_ai_bracket_headings {
        if let Some(label) = parse_standalone_bracket_tag(line) {
            let section_type = heading_type(&label).unwrap_or_else(|| "custom".to_owned());
            return Some((section_type, label));
        }
    }

    let label = line.strip_suffix(':')?.trim().to_owned();
    heading_type(&label).map(|section_type| (section_type, label))
}

fn heading_type(label: &str) -> Option<String> {
    let normalized = label.to_ascii_lowercase();
    HEADING_PREFIXES
        .iter()
        .find(|(prefix, _)| normalized.starts_with(*prefix))
        .map(|(_, section_type)| (*section_type).to_owned())
}

pub(crate) fn is_chord_token(label: &str) -> bool {
    let normalized = label
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    if normalized.eq_ignore_ascii_case("N.C.") || normalized.eq_ignore_ascii_case("NC") {
        return true;
    }

    let (chord_part, bass_part) = match normalized.split_once('/') {
        Some((chord, bass)) => (chord, Some(bass)),
        None => (normalized.as_str(), None),
    };

    if let Some(bass) = bass_part {
        if bass.is_empty() {
            return false;
        }
        let valid_bass_note = is_note_token(bass);
        let valid_six_nine = bass.chars().all(|character| character.is_ascii_digit());
        if !valid_bass_note && !valid_six_nine {
            return false;
        }
    }

    let Some(mut rest) = strip_note_prefix(chord_part) else {
        return false;
    };

    while !rest.is_empty() {
        if let Some(next) = strip_chord_modifier(rest) {
            rest = next;
        } else if let Some(first) = rest.chars().next() {
            if first.is_ascii_digit() || matches!(first, '#' | 'b' | '+' | '-' | '°' | '(' | ')') {
                rest = &rest[first.len_utf8()..];
            } else {
                return false;
            }
        } else {
            break;
        }
    }

    true
}

fn is_note_token(token: &str) -> bool {
    strip_note_prefix(token).is_some_and(str::is_empty)
}

fn strip_note_prefix(token: &str) -> Option<&str> {
    let mut characters = token.chars();
    let root = characters.next()?;
    if !CHORD_ROOT_NOTES.contains(&root.to_ascii_uppercase()) {
        return None;
    }
    let rest = characters.as_str();
    if let Some(after) = rest.strip_prefix('#').or_else(|| rest.strip_prefix('b')) {
        Some(after)
    } else {
        Some(rest)
    }
}

fn strip_chord_modifier(token: &str) -> Option<&str> {
    CHORD_MODIFIERS
        .iter()
        .find_map(|modifier| token.strip_prefix(*modifier))
}

fn normalize_for_comparison(text: &str) -> String {
    let mut normalized = String::new();
    let mut in_chord = false;
    for character in text.chars() {
        match character {
            '[' => in_chord = true,
            ']' if in_chord => in_chord = false,
            _ if in_chord => {}
            character if character.is_alphanumeric() => {
                normalized.extend(character.to_lowercase());
            }
            _ => {}
        }
    }
    normalized
}

fn render_section(section: &Section) -> String {
    if section.section_type == "raw" {
        return section.chordpro.clone();
    }
    let (start, end) = match section.section_type.as_str() {
        "verse" => ("start_of_verse", "end_of_verse"),
        "chorus" => ("start_of_chorus", "end_of_chorus"),
        "refrain" => ("start_of_refrain", "end_of_refrain"),
        "pre_chorus" => ("start_of_pre_chorus", "end_of_pre_chorus"),
        "post_chorus" => ("start_of_post_chorus", "end_of_post_chorus"),
        "bridge" => ("start_of_bridge", "end_of_bridge"),
        "intro" => ("start_of_intro", "end_of_intro"),
        "outro" => ("start_of_outro", "end_of_outro"),
        "coda" => ("start_of_coda", "end_of_coda"),
        "interlude" => ("start_of_interlude", "end_of_interlude"),
        "break" => ("start_of_break", "end_of_break"),
        _ => ("start_of_part", "end_of_part"),
    };
    format!(
        "{{{start}: {}}}\n{}\n{{{end}}}",
        section.label, section.chordpro
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chordpro_directives() {
        let parsed = parse_chordpro_sections(
            "{start_of_verse: Verse 1}\nAmazing [C]grace\n{end_of_verse}\n\
             {start_of_chorus: Chorus}\nSing [G]praise\n{end_of_chorus}",
        );

        assert_eq!(parsed.sections.len(), 2);
        assert_eq!(parsed.sections[0].id, "v1");
        assert_eq!(parsed.sections[0].section_type, "verse");
        assert_eq!(parsed.sections[0].chordpro, "Amazing [C]grace");
        assert_eq!(parsed.arrangement, ["v1", "c1"]);
    }

    #[test]
    fn ignores_blank_lines_between_structured_sections() {
        let parsed = parse_chordpro_sections(
            "{start_of_verse: Verse 1}\nFirst\n{end_of_verse}\n\n\
             {start_of_chorus: Chorus}\nRepeated\n{end_of_chorus}\n\n\
             {start_of_verse: Verse 2}\nSecond\n{end_of_verse}",
        );

        assert_eq!(parsed.sections.len(), 3);
        assert_eq!(parsed.sections[0].section_type, "verse");
        assert_eq!(parsed.sections[1].section_type, "chorus");
        assert_eq!(parsed.sections[2].section_type, "verse");
        assert_eq!(parsed.arrangement, ["v1", "c1", "v2"]);
    }

    #[test]
    fn rendered_structured_text_does_not_add_empty_sections() {
        let original = parse_chordpro_sections(
            "{start_of_verse: Verse 1}\nFirst\n{end_of_verse}\n\n\
             {start_of_chorus: Chorus}\nRepeated\n{end_of_chorus}",
        );
        let rendered = render_sections(&original.sections);
        let parsed_again = parse_chordpro_sections(&rendered);

        assert_eq!(parsed_again.sections.len(), 2);
        assert_eq!(parsed_again.sections[0].chordpro, "First");
        assert_eq!(parsed_again.sections[1].chordpro, "Repeated");
    }

    #[test]
    fn parses_clear_section_headings() {
        let parsed = parse_chordpro_sections_with_options(
            "[Verse 1]\nFirst line\nVerse 2:\nSecond line",
            SectionDetectionOptions {
                allow_ai_bracket_headings: true,
            },
        );

        assert_eq!(parsed.sections.len(), 2);
        assert_eq!(parsed.sections[0].label, "Verse 1");
        assert_eq!(parsed.sections[1].label, "Verse 2");
        assert_eq!(parsed.arrangement, ["v1", "v2"]);
    }

    #[test]
    fn parses_ai_style_bracket_headings_when_enabled() {
        let text = "[chorus]\nFirst line\n\
             [epic guitar solo]\nSolo line\n\
             [instrumental intro]\nIntro line\n\
             [refrain]\nGerman refrain";

        assert_eq!(
            detect_ai_bracket_tags(text),
            [
                "[chorus]",
                "[epic guitar solo]",
                "[instrumental intro]",
                "[refrain]"
            ]
        );

        let parsed = parse_chordpro_sections_with_options(
            text,
            SectionDetectionOptions {
                allow_ai_bracket_headings: true,
            },
        );

        assert_eq!(parsed.sections.len(), 4);
        assert_eq!(parsed.sections[0].section_type, "chorus");
        assert_eq!(parsed.sections[0].label, "chorus");
        assert_eq!(parsed.sections[1].section_type, "custom");
        assert_eq!(parsed.sections[1].label, "epic guitar solo");
        assert_eq!(parsed.sections[2].section_type, "custom");
        assert_eq!(parsed.sections[2].label, "instrumental intro");
        assert_eq!(parsed.sections[3].section_type, "refrain");
        assert_eq!(parsed.sections[3].label, "refrain");
        assert_eq!(
            parsed.arrangement,
            ["c1", "epic-guitar-solo1", "instrumental-intro1", "r1"]
        );
    }

    #[test]
    fn supports_refrain_post_chorus_and_coda_sections() {
        let refrain = create_section("refrain", "", "[C]Refrain line", &[]);
        assert_eq!(refrain.section.section_type, "refrain");
        assert_eq!(refrain.section.id, "r1");
        assert_eq!(refrain.section.label, "Refrain");

        let post = create_section("post_chorus", "", "[G]Whoa oh", &[refrain.section.clone()]);
        assert_eq!(post.section.section_type, "post_chorus");
        assert_eq!(post.section.id, "poc1");
        assert_eq!(post.section.label, "Post-Chorus");

        let coda = create_section(
            "coda",
            "",
            "[C]Amen",
            &[refrain.section.clone(), post.section.clone()],
        );
        assert_eq!(coda.section.section_type, "coda");
        assert_eq!(coda.section.id, "co1");
        assert_eq!(coda.section.label, "Coda");

        let rendered = render_sections(&[refrain.section, post.section, coda.section]);
        let parsed = parse_explicit_sections(&rendered);
        assert_eq!(parsed.sections.len(), 3);
        assert_eq!(parsed.sections[0].section_type, "refrain");
        assert_eq!(parsed.sections[1].section_type, "post_chorus");
        assert_eq!(parsed.sections[2].section_type, "coda");
        assert_eq!(parsed.arrangement, ["r1", "poc1", "co1"]);
    }

    #[test]
    fn standard_detection_keeps_bracket_tags_untouched() {
        let text = "[verse]\n[C]First line\n\n[epic guitar solo]\n[G]Second line";
        let parsed = parse_chordpro_sections(text);

        assert_eq!(parsed.sections.len(), 2);
        assert_eq!(parsed.sections[0].chordpro, "[verse]\n[C]First line");
        assert_eq!(
            parsed.sections[1].chordpro,
            "[epic guitar solo]\n[G]Second line"
        );
    }

    #[test]
    fn does_not_treat_chords_or_chord_lines_as_section_headings() {
        assert!(parse_heading("[C]", true).is_none());
        assert!(parse_heading("[Am7]", true).is_none());
        assert!(parse_heading("[C/G]", true).is_none());
        assert!(parse_heading("[Hm7]", true).is_none());
        assert!(parse_heading("[G/H]", true).is_none());
        assert!(parse_heading("[N.C.]", true).is_none());
        assert!(parse_heading("[C] [G] [Am] [F]", true).is_none());
        assert!(parse_heading("[C]Hello [G]", true).is_none());

        let chord_song = "{c: Verse 1}\n[C] [G] [Am] [F]\n[C]Amazing [G]grace";
        assert!(detect_ai_bracket_tags(chord_song).is_empty());

        let parsed = parse_chordpro_sections_with_options(
            chord_song,
            SectionDetectionOptions {
                allow_ai_bracket_headings: true,
            },
        );
        assert_eq!(parsed.sections.len(), 1);
        assert_eq!(
            parsed.sections[0].chordpro,
            "[C] [G] [Am] [F]\n[C]Amazing [G]grace"
        );
    }

    #[test]
    fn extracts_unique_chord_tags() {
        assert_eq!(
            extract_chords("[Am]First [C7]line [Am] [Dmin]"),
            ["[Am]", "[C7]", "[Dmin]"]
        );
        assert!(is_chord_tag("[Am]"));
        assert!(!is_chord_tag("[epic guitar solo]"));
    }

    #[test]
    fn copies_chords_by_syllable_position() {
        let source = "[C]Freut euch\nDass [G]eure Sünden";
        let target = "Freut euch\nDass eure Sünden";

        assert_eq!(
            copy_chords_by_syllables(source, target),
            "[C]Freut euch\nDass [G]eure Sünden"
        );
    }

    #[test]
    fn parses_comment_section_headings() {
        let parsed = parse_chordpro_sections(
            "{c: Verse 1}\n[F]First [B]line\n\n\
             {c: Chorus}\n[F]Repeated [C]line\n\n\
             {c: Verse 2}\n[F]Second [B]line",
        );

        assert_eq!(parsed.sections.len(), 3);
        assert_eq!(parsed.sections[0].section_type, "verse");
        assert_eq!(parsed.sections[0].label, "Verse 1");
        assert_eq!(parsed.sections[0].chordpro, "[F]First [B]line");
        assert_eq!(parsed.sections[1].section_type, "chorus");
        assert_eq!(parsed.sections[1].label, "Chorus");
        assert_eq!(parsed.sections[2].section_type, "verse");
        assert_eq!(parsed.sections[2].label, "Verse 2");
        assert_eq!(parsed.arrangement, ["v1", "c1", "v2"]);
    }

    #[test]
    fn detects_repeated_paragraphs_as_chorus() {
        let parsed = parse_chordpro_sections("First [C]verse\n\nSing [G]praise!\n\nSing praise.");

        assert_eq!(parsed.sections.len(), 3);
        assert_eq!(parsed.sections[0].section_type, "verse");
        assert_eq!(parsed.sections[1].section_type, "chorus");
        assert_eq!(parsed.sections[2].section_type, "chorus");
        assert_eq!(parsed.sections[1].id, parsed.sections[2].id);
        assert_eq!(parsed.arrangement, ["v1", "c1", "c1"]);
    }

    #[test]
    fn creates_unique_section_and_directive() {
        let existing = vec![Section {
            id: "v1".to_owned(),
            section_type: "verse".to_owned(),
            label: "Verse 1".to_owned(),
            chordpro: String::new(),
        }];

        let created = create_section("verse", "Verse 2", "New text", &existing);

        assert_eq!(created.section.id, "v2");
        assert_eq!(created.section.section_type, "verse");
        assert_eq!(
            created.chordpro,
            "{start_of_verse: Verse 2}\nNew text\n{end_of_verse}"
        );
    }

    #[test]
    fn custom_section_uses_slugified_id() {
        let created = create_section("custom", "Acoustic Intro", "Text", &[]);

        assert_eq!(created.section.id, "acoustic-intro1");
        assert_eq!(created.section.section_type, "custom");
        assert_eq!(
            created.chordpro,
            "{start_of_part: Acoustic Intro}\nText\n{end_of_part}"
        );
    }

    #[test]
    fn raw_sections_and_render_preserve_content_verbatim() {
        let content = "{c: Verse 1}\n[C] [G] [Am] [F]\n[C]First line\n\nSecond paragraph";
        let parsed = raw_sections(content);

        assert_eq!(parsed.sections.len(), 1);
        assert_eq!(parsed.sections[0].section_type, "raw");
        assert_eq!(parsed.sections[0].chordpro, content);
        assert_eq!(parsed.arrangement, ["raw"]);
        assert_eq!(render_sections(&parsed.sections), content);
    }

    #[test]
    fn parse_explicit_sections_keeps_unstructured_text_raw() {
        let content = "{c: Verse 1}\n[C] [G]\nLine 1\n\nChorus:\nRepeated\n\nRepeated";
        let parsed = parse_explicit_sections(content);

        assert_eq!(parsed.sections.len(), 1);
        assert_eq!(parsed.sections[0].section_type, "raw");
        assert_eq!(parsed.sections[0].chordpro, content);
        assert_eq!(render_sections(&parsed.sections), content);
    }

    #[test]
    fn parse_explicit_sections_preserves_raw_text_around_explicit_directives() {
        let content = "{c: Intro}\n[C] [G]\n\n{start_of_chorus: Chorus}\n[F]Sing\n{end_of_chorus}\n\n{c: Outro}\n[C]End";
        let parsed = parse_explicit_sections(content);

        assert_eq!(parsed.sections.len(), 3);
        assert_eq!(parsed.sections[0].section_type, "raw");
        assert_eq!(parsed.sections[0].chordpro, "{c: Intro}\n[C] [G]");
        assert_eq!(parsed.sections[1].section_type, "chorus");
        assert_eq!(parsed.sections[1].label, "Chorus");
        assert_eq!(parsed.sections[1].chordpro, "[F]Sing");
        assert_eq!(parsed.sections[2].section_type, "raw");
        assert_eq!(parsed.sections[2].chordpro, "{c: Outro}\n[C]End");
        assert_eq!(render_sections(&parsed.sections), content);
    }

    #[test]
    fn parses_chords_over_lyrics_segments() {
        assert_eq!(
            parse_chordpro_line("Oh [C]Amazing [G/B]grace"),
            SongViewLine::Lyrics {
                has_chords: true,
                segments: vec![
                    ChordLyricSegment {
                        chord: None,
                        lyrics: "Oh ".to_owned(),
                    },
                    ChordLyricSegment {
                        chord: Some("C".to_owned()),
                        lyrics: "Amazing ".to_owned(),
                    },
                    ChordLyricSegment {
                        chord: Some("G/B".to_owned()),
                        lyrics: "grace".to_owned(),
                    },
                ],
            }
        );

        assert_eq!(
            parse_chordpro_line("{c: 2x leise}"),
            SongViewLine::Comment("2x leise".to_owned())
        );

        assert_eq!(
            parse_chordpro_line("Plain line without chords"),
            SongViewLine::Lyrics {
                has_chords: false,
                segments: vec![ChordLyricSegment {
                    chord: None,
                    lyrics: "Plain line without chords".to_owned(),
                }],
            }
        );
    }

    #[test]
    fn builds_song_view_for_structured_and_raw_songs() {
        let text = "{title: Ignored}\n{c: Intro}\n[C] [G]\n\n{start_of_chorus: Chorus}\n[F]Sing [C]praise\n{end_of_chorus}";
        let sections = build_song_view(text);

        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].label, None);
        assert_eq!(sections[0].lines.len(), 2);
        assert_eq!(
            sections[0].lines[0],
            SongViewLine::Comment("Intro".to_owned())
        );
        assert_eq!(sections[1].label.as_deref(), Some("Chorus"));
        assert_eq!(sections[1].section_type, "chorus");
    }
}
