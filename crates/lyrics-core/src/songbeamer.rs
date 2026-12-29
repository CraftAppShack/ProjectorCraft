use std::collections::BTreeMap;

use thiserror::Error;
use uuid::Uuid;

use crate::chordpro::create_section;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, deduplicate_categories, sanitize_slug,
};

#[derive(Debug, Error)]
pub enum SongBeamerError {
    #[error("Input is not a valid SongBeamer (.sng) song file")]
    NotSongBeamer,
}

/// Imports a SongBeamer `.sng` song file (UTF-8 with/without BOM or legacy Windows-1252).
///
/// Follows the SongBeamer `.sng` specification:
/// - Decodes Base64-encoded `#Comments` and `#Chords` (`<col>,<row>,<chord>` coordinates,
///   supporting both integer and fractional column offsets).
/// - Separates 1..N multilingual tracks (`#LangCount`, `#TitleLang2..N`, explicit `#k`/`##k`
///   prefixes, and implicit alternating lines) into distinct ProjectorCraft `LanguageLayer`s
///   sharing identical section IDs.
/// - Ignores font, layout, and color directives (`#Font`, `#Color`, `<c:...>`, `<b>`, etc.).
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, SongBeamerError> {
    let text = decode_utf8_or_cp1252(input);
    let song = parse_songbeamer_sng(&text, filename)?;
    Ok(vec![song])
}

/// Parses decoded SongBeamer `.sng` text into a ProjectorCraft [`Song`].
pub fn parse_songbeamer_sng(text: &str, filename: &str) -> Result<Song, SongBeamerError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_start = normalized.trim_start();
    if trimmed_start.is_empty()
        || trimmed_start.starts_with("<?xml")
        || trimmed_start.starts_with("<song")
        || trimmed_start.starts_with('{')
    {
        return Err(SongBeamerError::NotSongBeamer);
    }

    let all_lines: Vec<&str> = normalized.lines().collect();

    // Split header (#Key=Value lines) from body at the first "---" separator.
    let mut header_lines: Vec<&str> = Vec::new();
    let mut body_start_idx: Option<usize> = None;
    for (idx, &line) in all_lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == "---" {
            body_start_idx = Some(idx + 1);
            break;
        }
        if trimmed.starts_with('#') && trimmed.contains('=') {
            header_lines.push(trimmed);
        } else if !trimmed.is_empty() && !header_lines.is_empty() {
            // Body started without explicit "---" separator (rare legacy export).
            body_start_idx = Some(idx);
            break;
        }
    }

    if header_lines.is_empty() && body_start_idx.is_none() {
        return Err(SongBeamerError::NotSongBeamer);
    }

    let mut lang_count: usize = 1;
    let mut titles_by_slot: BTreeMap<usize, String> = BTreeMap::new();
    let mut original_title: Option<String> = None;
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut verse_order_raw: Vec<String> = Vec::new();
    let mut comments_decoded = String::new();
    let mut chords_by_row: BTreeMap<usize, Vec<SongBeamerChord>> = BTreeMap::new();
    let mut add_copyright: Option<String> = None;
    let mut ccli_number: Option<String> = None;
    let mut church_song_id: Option<String> = None;

    for header in header_lines {
        let Some((raw_key, raw_value)) = header.strip_prefix('#').and_then(|s| s.split_once('='))
        else {
            continue;
        };
        let key = raw_key.trim();
        let value = raw_value.trim();
        let lower_key = key.to_ascii_lowercase();

        if lower_key == "langcount" {
            if let Ok(n) = value.parse::<usize>() {
                lang_count = n.clamp(1, 16);
            }
            continue;
        }
        if lower_key == "title" || lower_key == "titlelang1" {
            if !value.is_empty() {
                titles_by_slot.insert(1, value.to_owned());
            }
            continue;
        }
        if let Some(slot_str) = lower_key.strip_prefix("titlelang") {
            if let Ok(slot) = slot_str.parse::<usize>() {
                if slot >= 1 && !value.is_empty() {
                    titles_by_slot.insert(slot, value.to_owned());
                    if slot > lang_count {
                        lang_count = slot;
                    }
                }
            }
            continue;
        }

        match lower_key.as_str() {
            "otitle" => {
                if !value.is_empty() {
                    original_title = Some(value.to_owned());
                }
            }
            "author" => push_credit(&mut metadata.credits, "lyricist", value, None),
            "melody" | "music" => push_credit(&mut metadata.credits, "composer", value, None),
            "translation" => push_credit(&mut metadata.credits, "translator", value, None),
            "rights" | "publisher" => push_credit(&mut metadata.credits, "publisher", value, None),
            "(c)" | "copyright" => {
                if !value.is_empty() {
                    metadata.copyright = value.to_owned();
                }
            }
            "addcopyrightinfo" => {
                if !value.is_empty() {
                    add_copyright = Some(value.to_owned());
                }
            }
            "ccli" => {
                let cleaned = extract_digits_or_trimmed(value);
                if !cleaned.is_empty() {
                    ccli_number = Some(cleaned.clone());
                    metadata.legal_refs.push(LegalRef {
                        scheme: "CCLI".to_owned(),
                        value: cleaned,
                    });
                }
            }
            "churchsongid" => {
                if !value.is_empty() {
                    church_song_id = Some(value.to_owned());
                    metadata.references.push(Reference {
                        source: "ChurchSongID".to_owned(),
                        value: value.to_owned(),
                    });
                }
            }
            "songbook" => {
                for entry in value.split(['/', ';']) {
                    let trimmed = entry.trim();
                    if !trimmed.is_empty() {
                        metadata.references.push(Reference {
                            source: "Songbook".to_owned(),
                            value: trimmed.to_owned(),
                        });
                    }
                }
            }
            "bible" => {
                if !value.is_empty() {
                    metadata.references.push(Reference {
                        source: "Bible".to_owned(),
                        value: value.to_owned(),
                    });
                }
            }
            "categories" | "category" => {
                for cat in value.split([',', ';']) {
                    let trimmed = cat.trim();
                    if !trimmed.is_empty() {
                        metadata.categories.push(trimmed.to_owned());
                    }
                }
            }
            "keywords" => {
                let parts: Vec<&str> = if value.contains(',') || value.contains(';') {
                    value.split([',', ';']).collect()
                } else {
                    value.split_whitespace().collect()
                };
                for tag in parts {
                    let trimmed = tag.trim();
                    if !trimmed.is_empty() {
                        push_unique_ci(&mut metadata.tags, trimmed.to_owned());
                    }
                }
            }
            "key" => {
                if !value.is_empty() {
                    musical.original_key = value.to_owned();
                }
            }
            "tempo" => {
                if !value.is_empty() {
                    musical.bpm = value.to_owned();
                }
            }
            "timesignature" => {
                if !value.is_empty() {
                    musical.time_signature = value.to_owned();
                }
            }
            "verseorder" => {
                verse_order_raw = value
                    .split(',')
                    .map(|part| part.trim().to_owned())
                    .filter(|part| !part.is_empty())
                    .collect();
            }
            "comments" => {
                if !value.is_empty() {
                    comments_decoded = decode_songbeamer_comments(value);
                }
            }
            "chords" => {
                if !value.is_empty() {
                    for (row, mut entries) in decode_songbeamer_chords(value) {
                        chords_by_row.entry(row).or_default().append(&mut entries);
                    }
                }
            }
            // Explicitly ignore all SongBeamer font, color, alignment, and background settings
            // (ProjectorCraft keeps styling strictly in themes and display profiles).
            _ => {}
        }
    }

    if let Some(extra) = add_copyright {
        if metadata.copyright.is_empty() {
            metadata.copyright = extra;
        } else if !metadata
            .copyright
            .to_ascii_lowercase()
            .contains(&extra.to_ascii_lowercase())
        {
            metadata.copyright = format!("{} | {}", metadata.copyright, extra);
        }
    }

    let body_lines: &[&str] = body_start_idx
        .map(|start| &all_lines[start..])
        .unwrap_or(&[]);

    // Parse slides, resolve chord row indices against the official SongBeamer body layout
    // (with fallback if an exporter numbered only lyric/non-blank rows), attach row/col chords
    // BEFORE stripping prefixes/inline style tags, and split multilingual lines cleanly across 1..=N.
    let resolved_chords = resolve_chord_row_mapping(body_lines, &chords_by_row);
    let parsed_body = parse_songbeamer_body(body_lines, lang_count, &resolved_chords);
    let max_slot = parsed_body
        .max_slot
        .max(titles_by_slot.keys().copied().max().unwrap_or(1))
        .max(1);

    // Infer distinct ISO language codes for each language slot 1..=max_slot.
    let slot_lang_codes = infer_language_codes_for_slots(max_slot, &titles_by_slot, &parsed_body);
    let default_language = slot_lang_codes
        .get(&1)
        .cloned()
        .unwrap_or_else(|| "de".to_owned());

    // Bind #Translation credit to language 2 if present and bilingual/multilingual.
    if let Some(lang2_code) = slot_lang_codes.get(&2) {
        for credit in &mut metadata.credits {
            if credit.role == "translator" && credit.language.is_none() {
                credit.language = Some(lang2_code.clone());
            }
        }
    }

    let fallback_title = filename_stem(filename).to_owned();
    let primary_title = titles_by_slot
        .get(&1)
        .cloned()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(fallback_title);

    let mut languages: BTreeMap<String, LanguageLayer> = BTreeMap::new();
    for slot in 1..=max_slot {
        let Some(lang_code) = slot_lang_codes.get(&slot) else {
            continue;
        };
        let slot_sections = parsed_body.sections_for_slot(slot);
        let slot_title = titles_by_slot.get(&slot).cloned().unwrap_or_else(|| {
            if slot == 1 {
                primary_title.clone()
            } else {
                String::new()
            }
        });
        if slot > 1 && slot_title.trim().is_empty() && slot_sections.is_empty() {
            continue;
        }
        let mut alt_titles = Vec::new();
        if slot == 1 {
            if let Some(ref orig) = original_title {
                if !orig.eq_ignore_ascii_case(&slot_title) {
                    alt_titles.push(orig.clone());
                }
            }
        }
        languages.insert(
            lang_code.clone(),
            LanguageLayer {
                title: if slot_title.trim().is_empty() {
                    primary_title.clone()
                } else {
                    slot_title
                },
                subtitle: String::new(),
                alt_titles,
                notes: if slot == 1 {
                    comments_decoded.clone()
                } else {
                    String::new()
                },
                copyright: String::new(),
                sections: slot_sections,
            },
        );
    }

    // Resolve #VerseOrder names to canonical section IDs.
    musical.default_arrangement =
        resolve_verse_order(&verse_order_raw, &parsed_body.section_metas);

    // External reference for duplicate/update reconciliation on re-import.
    if let Some(ref ccli) = ccli_number {
        metadata.external_refs.push(Reference {
            source: "songbeamer_ccli".to_owned(),
            value: ccli.clone(),
        });
    } else if let Some(ref church_id) = church_song_id {
        metadata.external_refs.push(Reference {
            source: "songbeamer_id".to_owned(),
            value: church_id.clone(),
        });
    } else if !filename.trim().is_empty() {
        metadata.external_refs.push(Reference {
            source: "songbeamer_file".to_owned(),
            value: filename.trim().to_owned(),
        });
    }

    metadata.categories = deduplicate_categories(&metadata.categories);

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug: sanitize_slug(&primary_title),
        data_type: "song".to_owned(),
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: None,
        technical: Technical::default(),
    })
}

#[derive(Clone, Debug, PartialEq)]
struct SongBeamerChord {
    col: f32,
    row: usize,
    chord: String,
}

#[derive(Clone, Debug)]
struct ParsedSectionMeta {
    id: String,
    section_type: String,
    label: String,
    raw_heading: String,
    lines_by_slot: BTreeMap<usize, Vec<String>>,
}

struct ParsedSongBeamerBody {
    section_metas: Vec<ParsedSectionMeta>,
    max_slot: usize,
}

impl ParsedSongBeamerBody {
    fn sections_for_slot(&self, slot: usize) -> Vec<Section> {
        self.section_metas
            .iter()
            .filter_map(|meta| {
                let lines = meta.lines_by_slot.get(&slot)?;
                let body = trim_blank_lines(lines).join("\n");
                if body.is_empty() && meta.section_type != "instrumental" {
                    return None;
                }
                Some(Section {
                    id: meta.id.clone(),
                    section_type: meta.section_type.clone(),
                    label: meta.label.clone(),
                    chordpro: body,
                })
            })
            .collect()
    }
}

/// Resolves SongBeamer `#Chords` row indices onto physical `body_lines` indices.
///
/// Official SongBeamer `.sng` files index rows 0-based across all lines after the first `---`
/// (including headings, blank lines, and `---` separators). When every chord row lands cleanly
/// on an actual lyric line under the official raw index, that mapping is used verbatim.
///
/// If some chords would be dropped on headings, `---` separators, or blank lines (which occurs
/// in some third-party/handcrafted `.sng` files that omit blanks/separators/headings when
/// numbering rows), falls back to the compact row mapping that places strictly more chords
/// onto valid lyric lines.
fn resolve_chord_row_mapping(
    body_lines: &[&str],
    chords_by_row: &BTreeMap<usize, Vec<SongBeamerChord>>,
) -> BTreeMap<usize, Vec<SongBeamerChord>> {
    if chords_by_row.is_empty() || body_lines.is_empty() {
        return chords_by_row.clone();
    }

    // Identify which raw body rows are headings, separators, blank lines, or actual lyric lines.
    let mut is_lyric_row = vec![false; body_lines.len()];
    let mut is_heading_row = vec![false; body_lines.len()];
    let mut at_slide_start = true;
    let mut after_soft_break = false;

    for (idx, &line) in body_lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "--" {
            at_slide_start = true;
            after_soft_break = trimmed == "--";
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if at_slide_start {
            at_slide_start = false;
            let has_prefix = parse_line_prefix(trimmed).is_some();
            if !has_prefix && !after_soft_break && classify_songbeamer_heading(trimmed).is_some() {
                is_heading_row[idx] = true;
                continue;
            }
        }
        let stripped = strip_inline_style_tags(strip_prefix_text(trimmed));
        let is_stage_cue = stripped.starts_with('(') && stripped.ends_with(')');
        if !is_stage_cue {
            is_lyric_row[idx] = true;
        }
    }

    let total_chord_rows = chords_by_row.len();

    // Strategy 1 (Official SongBeamer spec): raw 0-based row index after first "---".
    let raw_hits = chords_by_row
        .keys()
        .filter(|&&row| row < body_lines.len() && is_lyric_row[row])
        .count();
    if raw_hits == total_chord_rows {
        return chords_by_row.clone();
    }

    // Strategy 2: compact non-blank/non-separator lines keeping only the initial heading at 0
    // (matches exporters that drop blank lines, "---", and later headings from row counts).
    let mut compact_with_first_heading: Vec<usize> = Vec::new();
    let mut saw_first_heading = false;
    for (idx, &line) in body_lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "--" {
            continue;
        }
        if is_heading_row[idx] {
            if !saw_first_heading && compact_with_first_heading.is_empty() {
                saw_first_heading = true;
                compact_with_first_heading.push(idx);
            }
            continue;
        }
        if is_lyric_row[idx] {
            compact_with_first_heading.push(idx);
        }
    }

    // Strategy 3: lyric-only 0-based index (skips all headings, stage cues, blanks, and "---").
    let lyric_only_rows: Vec<usize> = (0..body_lines.len())
        .filter(|&idx| is_lyric_row[idx])
        .collect();

    let count_hits = |table: &[usize]| -> usize {
        chords_by_row
            .keys()
            .filter(|&&row| row < table.len() && is_lyric_row[table[row]])
            .count()
    };

    let compact_hits = count_hits(&compact_with_first_heading);
    let lyric_only_hits = count_hits(&lyric_only_rows);

    let best_table: Option<&[usize]> = if compact_hits > raw_hits && compact_hits >= lyric_only_hits
    {
        Some(&compact_with_first_heading)
    } else if lyric_only_hits > raw_hits {
        Some(&lyric_only_rows)
    } else {
        None
    };

    let Some(table) = best_table else {
        return chords_by_row.clone();
    };

    let mut remapped: BTreeMap<usize, Vec<SongBeamerChord>> = BTreeMap::new();
    for (&logical_row, entries) in chords_by_row {
        if let Some(&physical_row) = table.get(logical_row) {
            let shifted: Vec<SongBeamerChord> = entries
                .iter()
                .map(|c| SongBeamerChord {
                    col: c.col,
                    row: physical_row,
                    chord: c.chord.clone(),
                })
                .collect();
            remapped.entry(physical_row).or_default().extend(shifted);
        }
    }
    remapped
}

fn parse_songbeamer_body(
    body_lines: &[&str],
    lang_count: usize,
    chords_by_row: &BTreeMap<usize, Vec<SongBeamerChord>>,
) -> ParsedSongBeamerBody {
    // Split body into slides along "---" and soft breaks "--", keeping original 0-based row indices.
    #[derive(Debug)]
    struct RawSlide<'a> {
        is_soft_break: bool,
        lines: Vec<(usize, &'a str)>,
    }

    let mut slides: Vec<RawSlide<'_>> = Vec::new();
    let mut current_lines: Vec<(usize, &str)> = Vec::new();
    let mut current_soft = false;

    for (row_idx, &line) in body_lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "--" {
            if !current_lines.is_empty() {
                slides.push(RawSlide {
                    is_soft_break: current_soft,
                    lines: std::mem::take(&mut current_lines),
                });
            }
            current_soft = trimmed == "--";
            continue;
        }
        current_lines.push((row_idx, line));
    }
    if !current_lines.is_empty() {
        slides.push(RawSlide {
            is_soft_break: current_soft,
            lines: current_lines,
        });
    }

    let mut sections: Vec<ParsedSectionMeta> = Vec::new();
    let mut dummy_sections_for_ids: Vec<Section> = Vec::new();
    let mut max_slot = 1usize;

    for slide in slides {
        // Trim leading/trailing empty lines inside each slide.
        let start = slide
            .lines
            .iter()
            .position(|(_, line)| !line.trim().is_empty());
        let end = slide
            .lines
            .iter()
            .rposition(|(_, line)| !line.trim().is_empty());
        let (Some(start), Some(end)) = (start, end) else {
            continue;
        };
        let slice = &slide.lines[start..=end];

        // Check if the first non-empty line is a SongBeamer section heading (e.g. "Vers 1", "Strophe 1:", "Refrain (2x)").
        let first_line_trimmed = slice[0].1.trim();
        let has_explicit_lang_prefix = parse_line_prefix(first_line_trimmed).is_some();
        let heading_match = if !has_explicit_lang_prefix && !slide.is_soft_break {
            classify_songbeamer_heading(first_line_trimmed)
        } else {
            None
        };

        let content_slice = if let Some((section_type, label, raw_heading)) = heading_match {
            let created = create_section(&section_type, &label, "", &dummy_sections_for_ids);
            let id = created.section.id.clone();
            dummy_sections_for_ids.push(created.section);
            sections.push(ParsedSectionMeta {
                id,
                section_type,
                label,
                raw_heading,
                lines_by_slot: BTreeMap::new(),
            });
            &slice[1..]
        } else {
            if sections.is_empty() {
                let created = create_section("verse", "", "", &dummy_sections_for_ids);
                let id = created.section.id.clone();
                let label = created.section.label.clone();
                dummy_sections_for_ids.push(created.section);
                sections.push(ParsedSectionMeta {
                    id,
                    section_type: "verse".to_owned(),
                    label: label.clone(),
                    raw_heading: label,
                    lines_by_slot: BTreeMap::new(),
                });
            } else {
                // Continuation slide of previous section -> insert a blank-line slide break per active slot.
                if let Some(prev) = sections.last_mut() {
                    for slot_lines in prev.lines_by_slot.values_mut() {
                        if slot_lines.last().is_some_and(|l| !l.is_empty()) {
                            slot_lines.push(String::new());
                        }
                    }
                }
            }
            slice
        };

        let current_section = sections.last_mut().expect("section initialized");
        let slide_uses_explicit_lang = content_slice.iter().any(|(_, line)| {
            matches!(
                parse_line_prefix(line.trim()),
                Some(LinePrefix::LangAdvance(_) | LinePrefix::LangStay(_))
            )
        });

        let mut implicit_lang = 1usize;
        let mut last_lang = 1usize;

        for &(row_idx, raw_line) in content_slice {
            if raw_line.trim().is_empty() {
                continue;
            }

            // Inject chords using raw coordinates BEFORE removing prefixes and HTML/color tags.
            let line_with_chords = match chords_by_row.get(&row_idx) {
                Some(chords) if !chords.is_empty() => inject_chords_into_raw_line(raw_line, chords),
                _ => raw_line.to_owned(),
            };

            let trimmed_with_chords = line_with_chords.trim();
            match parse_line_prefix(trimmed_with_chords) {
                Some(LinePrefix::LangAdvance(slot)) => {
                    let body = strip_inline_style_tags(strip_prefix_text(trimmed_with_chords));
                    max_slot = max_slot.max(slot);
                    last_lang = slot;
                    implicit_lang = if lang_count > 1 {
                        (slot % lang_count) + 1
                    } else {
                        1
                    };
                    if !body.is_empty() {
                        current_section
                            .lines_by_slot
                            .entry(slot)
                            .or_default()
                            .push(body);
                    }
                }
                Some(LinePrefix::LangStay(slot)) => {
                    let body = strip_inline_style_tags(strip_prefix_text(trimmed_with_chords));
                    max_slot = max_slot.max(slot);
                    last_lang = slot;
                    if !body.is_empty() {
                        current_section
                            .lines_by_slot
                            .entry(slot)
                            .or_default()
                            .push(body);
                    }
                }
                Some(LinePrefix::HiddenComment) => {
                    let body = strip_inline_style_tags(strip_prefix_text(trimmed_with_chords));
                    if !body.is_empty() {
                        current_section
                            .lines_by_slot
                            .entry(last_lang)
                            .or_default()
                            .push(format!("{{comment: {body}}}"));
                    }
                }
                Some(LinePrefix::CenterModifier) => {
                    let body = strip_inline_style_tags(strip_prefix_text(trimmed_with_chords));
                    if !body.is_empty() {
                        current_section
                            .lines_by_slot
                            .entry(last_lang)
                            .or_default()
                            .push(body);
                    }
                }
                None => {
                    let body = strip_inline_style_tags(trimmed_with_chords);
                    if body.is_empty() {
                        continue;
                    }
                    let is_stage_cue = body.starts_with('(') && body.ends_with(')');
                    let target_slot = if slide_uses_explicit_lang || is_stage_cue || lang_count <= 1
                    {
                        if is_stage_cue { 1 } else { last_lang }
                    } else {
                        let slot = implicit_lang;
                        implicit_lang = (implicit_lang % lang_count) + 1;
                        last_lang = slot;
                        slot
                    };
                    max_slot = max_slot.max(target_slot);
                    current_section
                        .lines_by_slot
                        .entry(target_slot)
                        .or_default()
                        .push(body);
                }
            }
        }
    }

    ParsedSongBeamerBody {
        section_metas: sections,
        max_slot,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinePrefix {
    LangAdvance(usize),
    LangStay(usize),
    HiddenComment,
    CenterModifier,
}

fn parse_line_prefix(trimmed: &str) -> Option<LinePrefix> {
    if let Some(rest) = trimmed.strip_prefix("##") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let after = &rest[digits.len()..];
            if after.is_empty() || after.starts_with(char::is_whitespace) || after.starts_with('[') {
                if let Ok(slot) = digits.parse::<usize>() {
                    if slot >= 1 {
                        return Some(LinePrefix::LangStay(slot));
                    }
                }
            }
        }
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix('#') {
        if rest.starts_with('H') || rest.starts_with('h') {
            let after = &rest[1..];
            if after.is_empty() || after.starts_with(char::is_whitespace) {
                return Some(LinePrefix::HiddenComment);
            }
        }
        if rest.starts_with('C') || rest.starts_with('c') {
            let after = &rest[1..];
            if after.is_empty() || after.starts_with(char::is_whitespace) {
                return Some(LinePrefix::CenterModifier);
            }
        }
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let after = &rest[digits.len()..];
            if after.is_empty() || after.starts_with(char::is_whitespace) || after.starts_with('[') {
                if let Ok(slot) = digits.parse::<usize>() {
                    if slot >= 1 {
                        return Some(LinePrefix::LangAdvance(slot));
                    }
                }
            }
        }
    }
    None
}

fn strip_prefix_text(trimmed: &str) -> &str {
    if let Some(rest) = trimmed.strip_prefix("##") {
        let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        return rest[digit_len..].trim_start();
    }
    if let Some(rest) = trimmed.strip_prefix('#') {
        if rest.starts_with(['H', 'h', 'C', 'c']) {
            return rest[1..].trim_start();
        }
        let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        return rest[digit_len..].trim_start();
    }
    trimmed
}

/// Inserts SongBeamer `(col, chord)` entries into a raw line before prefixes/style tags are stripped.
///
/// Snaps insertions safely out of leading `#1 `/`##1 ` prefixes and out of inline `<...>` tags
/// so tags remain intact for subsequent stripping.
fn inject_chords_into_raw_line(raw_line: &str, chords: &[SongBeamerChord]) -> String {
    let chars: Vec<char> = raw_line.chars().collect();
    let prefix_char_len = leading_prefix_char_len(raw_line);

    let mut positioned: Vec<(usize, &str)> = chords
        .iter()
        .map(|entry| {
            let mut idx = (entry.col.max(0.0).round() as usize).min(chars.len());
            if idx < prefix_char_len {
                idx = prefix_char_len;
            }
            // If idx landed inside an inline tag like <c:$0000FFFF>, advance past '>'.
            idx = snap_out_of_angle_tag(&chars, idx);
            (idx, entry.chord.as_str())
        })
        .collect();

    // Stable sort by column ascending, then insert in reverse so earlier indices stay valid.
    positioned.sort_by_key(|(idx, _)| *idx);

    let mut result = chars;
    for (idx, chord) in positioned.into_iter().rev() {
        let tag = format!("[{chord}]");
        let insert_at = idx.min(result.len());
        result.splice(insert_at..insert_at, tag.chars());
    }
    result.into_iter().collect()
}

fn leading_prefix_char_len(raw_line: &str) -> usize {
    let leading_ws = raw_line
        .chars()
        .take_while(|c| c.is_whitespace())
        .count();
    let trimmed = raw_line.trim_start();
    if parse_line_prefix(trimmed).is_none() {
        return leading_ws;
    }
    let after_prefix = strip_prefix_text(trimmed);
    let stripped_bytes = trimmed.len().saturating_sub(after_prefix.len());
    leading_ws + trimmed[..stripped_bytes].chars().count()
}

fn snap_out_of_angle_tag(chars: &[char], idx: usize) -> usize {
    let mut in_tag = false;
    for (i, &ch) in chars.iter().enumerate() {
        if i == idx {
            if in_tag {
                // Advance to right after the closing '>'.
                for (j, &c2) in chars.iter().enumerate().skip(i) {
                    if c2 == '>' {
                        return j + 1;
                    }
                }
            }
            return idx;
        }
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        }
    }
    idx
}

/// Strips SongBeamer inline visual tags (`<b>`, `</b>`, `<i>`, `<u>`, `<s>`, `<c:$0000FFFF>`, `</c>`, `<h>`, etc.)
/// while preserving all lyric text and `[Chord]` tags.
fn strip_inline_style_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else {
            out.push_str(&rest[start..]);
            return out.trim().to_owned();
        };
        let tag_inner = after[..end].trim();
        let is_style_tag = is_songbeamer_style_tag(tag_inner);
        if !is_style_tag {
            out.push_str(&rest[start..start + end + 2]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out.trim().to_owned()
}

fn is_songbeamer_style_tag(inner: &str) -> bool {
    let lower = inner.trim_start_matches('/').to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "b" | "i" | "u" | "s" | "c" | "h" | "p" | "sub" | "sup" | "br"
    ) || lower.starts_with("c:")
        || lower.starts_with("s:")
        || lower.starts_with("f:")
        || lower.starts_with("color:")
}

fn classify_songbeamer_heading(raw: &str) -> Option<(String, String, String)> {
    let original = raw.trim().to_owned();
    let cleaned = raw.trim().trim_end_matches(':').trim();
    if cleaned.is_empty() || cleaned.contains('[') {
        return None;
    }

    // Separate optional trailing repeat annotation like "(2x)" from the heading core.
    let (core, repeat_suffix) = if let Some(paren_start) = cleaned.find('(') {
        if cleaned.ends_with(')') {
            (cleaned[..paren_start].trim(), cleaned[paren_start..].trim())
        } else {
            (cleaned, "")
        }
    } else {
        (cleaned, "")
    };

    let lower = core.to_ascii_lowercase();
    const PREFIXES: [(&str, &str, &str); 22] = [
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("pre-refrain", "pre_chorus", "Pre-Chorus"),
        ("prechorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("instrumental", "instrumental", "Instrumental"),
        ("zwischenspiel", "instrumental", "Instrumental"),
        ("interlude", "instrumental", "Instrumental"),
        ("unbekannt", "verse", "Verse"),
        ("unbenannt", "verse", "Verse"),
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
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.is_empty()
                || rest.starts_with([' ', '-', ':'])
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let suffix = rest.trim_start_matches([' ', '-', ':']).trim();
                // Reject full lyric sentences that just happen to start with e.g. "Tag für Tag".
                if !suffix.is_empty() {
                    let words = suffix.split_whitespace().count();
                    let valid_id = words <= 2
                        && suffix
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '&' | '/'));
                    if !valid_id {
                        continue;
                    }
                }
                let mut label = if suffix.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {}", suffix.to_ascii_uppercase())
                };
                if !repeat_suffix.is_empty() {
                    label = format!("{label} {repeat_suffix}");
                }
                return Some((section_type.to_owned(), label, original));
            }
        }
    }

    if lower == "tag" || lower.starts_with("tag ") {
        let suffix = lower.strip_prefix("tag").unwrap_or("").trim();
        if suffix.is_empty() || suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
            let label = if suffix.is_empty() {
                "Tag".to_owned()
            } else {
                format!("Tag {}", suffix.to_ascii_uppercase())
            };
            return Some(("tag".to_owned(), label, original));
        }
    }

    None
}

fn resolve_verse_order(
    verse_order_raw: &[String],
    section_metas: &[ParsedSectionMeta],
) -> Vec<String> {
    if verse_order_raw.is_empty() {
        return section_metas.iter().map(|m| m.id.clone()).collect();
    }

    let mut resolved = Vec::new();
    for entry in verse_order_raw {
        let target_norm = normalize_heading_key(entry);
        if let Some(found) = section_metas.iter().find(|meta| {
            normalize_heading_key(&meta.raw_heading) == target_norm
                || normalize_heading_key(&meta.label) == target_norm
                || meta.id.eq_ignore_ascii_case(entry.trim())
        }) {
            resolved.push(found.id.clone());
        } else if let Some((sec_type, label, _)) = classify_songbeamer_heading(entry) {
            let label_norm = normalize_heading_key(&label);
            if let Some(found) = section_metas.iter().find(|meta| {
                normalize_heading_key(&meta.label) == label_norm
                    || (meta.section_type == sec_type
                        && normalize_heading_key(&meta.label).starts_with(&label_norm))
            }) {
                resolved.push(found.id.clone());
            }
        }
    }

    if resolved.is_empty() {
        section_metas.iter().map(|m| m.id.clone()).collect()
    } else {
        resolved
    }
}

fn normalize_heading_key(raw: &str) -> String {
    let base = raw
        .split('(')
        .next()
        .unwrap_or(raw)
        .trim()
        .trim_end_matches(':')
        .trim();
    base.to_ascii_lowercase()
}

fn infer_language_codes_for_slots(
    max_slot: usize,
    titles: &BTreeMap<usize, String>,
    body: &ParsedSongBeamerBody,
) -> BTreeMap<usize, String> {
    let mut result = BTreeMap::new();
    let mut used: Vec<String> = Vec::new();

    for slot in 1..=max_slot {
        let mut sample = String::new();
        if let Some(title) = titles.get(&slot) {
            sample.push_str(title);
            sample.push(' ');
        }
        for meta in &body.section_metas {
            if let Some(lines) = meta.lines_by_slot.get(&slot) {
                for line in lines {
                    sample.push_str(line);
                    sample.push(' ');
                }
            }
        }

        let candidate = detect_language_code(&sample, slot);
        let code = if !used.contains(&candidate) {
            candidate
        } else {
            format!("lang{slot}")
        };
        used.push(code.clone());
        result.insert(slot, code);
    }
    result
}

fn detect_language_code(sample: &str, slot: usize) -> String {
    let trimmed = sample.trim();
    if trimmed.is_empty() {
        return if slot == 1 {
            "de".to_owned()
        } else {
            format!("lang{slot}")
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();

    let mut de_score = 0i32;
    let mut en_score = 0i32;
    let mut fr_score = 0i32;
    let mut es_score = 0i32;

    if trimmed
        .chars()
        .any(|c| matches!(c, 'ä' | 'ö' | 'ü' | 'ß' | 'Ä' | 'Ö' | 'Ü'))
    {
        de_score += 4;
    }
    if trimmed.chars().any(|c| matches!(c, 'ñ' | '¿' | '¡')) {
        es_score += 4;
    }
    if trimmed.chars().any(|c| matches!(c, 'ç' | 'œ' | 'è' | 'ê')) {
        fr_score += 3;
    }

    for word in words {
        match word {
            "und" | "der" | "die" | "das" | "wir" | "dich" | "deine" | "herr" | "gott" | "ist"
            | "bist" | "unser" | "vor" | "dir" | "groß" | "heilig" => de_score += 2,
            "the" | "and" | "you" | "your" | "we" | "our" | "lord" | "god" | "praise" | "holy"
            | "thy" | "thee" | "king" | "are" | "is" | "of" | "all" | "to" => en_score += 2,
            "le" | "la" | "les" | "nous" | "vous" | "seigneur" | "dieu" | "est" | "ton" => {
                fr_score += 2
            }
            "el" | "los" | "las" | "dios" | "señor" | "nosotros" | "eres" | "tu" | "rey" => {
                es_score += 2
            }
            _ => {}
        }
    }

    let scores = [
        ("de", de_score),
        ("en", en_score),
        ("fr", fr_score),
        ("es", es_score),
    ];
    if let Some((best_lang, best_score)) = scores.into_iter().max_by_key(|(_, score)| *score) {
        if best_score > 0 {
            return best_lang.to_owned();
        }
    }

    if slot == 1 {
        "de".to_owned()
    } else {
        format!("lang{slot}")
    }
}

fn decode_songbeamer_comments(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(bytes) = decode_base64(trimmed) {
        let decoded = decode_utf8_or_cp1252(&bytes);
        if decoded.chars().all(|c| !c.is_control() || matches!(c, '\r' | '\n' | '\t')) {
            return decoded
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .trim()
                .to_owned();
        }
    }
    trimmed.to_owned()
}

fn decode_songbeamer_chords(raw: &str) -> BTreeMap<usize, Vec<SongBeamerChord>> {
    let mut by_row: BTreeMap<usize, Vec<SongBeamerChord>> = BTreeMap::new();
    let Some(bytes) = decode_base64(raw.trim()) else {
        return by_row;
    };
    let decoded = decode_utf8_or_cp1252(&bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    for line in decoded.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(3, ',');
        let (Some(col_s), Some(row_s), Some(chord_s)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(col) = col_s.trim().parse::<f32>() else {
            continue;
        };
        let Ok(row) = row_s.trim().parse::<usize>() else {
            continue;
        };
        let chord = chord_s.trim();
        if chord.is_empty() {
            continue;
        }
        by_row.entry(row).or_default().push(SongBeamerChord {
            col,
            row,
            chord: chord.to_owned(),
        });
    }
    by_row
}

/// Decodes standard or URL-safe Base64 (ignoring embedded whitespace and accepting
/// optional/missing `=` padding as found in some SongBeamer exports).
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut filtered: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if filtered.is_empty() {
        return None;
    }
    match filtered.len() % 4 {
        0 => {}
        2 => filtered.extend_from_slice(b"=="),
        3 => filtered.push(b'='),
        _ => return None,
    }

    let mut out = Vec::with_capacity((filtered.len() / 4) * 3);
    for chunk in filtered.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                pad += 1;
                vals[i] = 0;
            } else {
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' | b'-' => 62,
                    b'/' | b'_' => 63,
                    _ => return None,
                };
            }
        }
        if pad > 2 {
            return None;
        }
        let triple = (u32::from(vals[0]) << 18)
            | (u32::from(vals[1]) << 12)
            | (u32::from(vals[2]) << 6)
            | u32::from(vals[3]);
        out.push(((triple >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if pad == 0 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Decodes UTF-8 (stripping optional UTF-8 BOM) with automatic fallback to Windows-1252 (CP1252)
/// for legacy SongBeamer `.sng` files.
fn decode_utf8_or_cp1252(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }

    // Windows-1252 mapping for 0x80..=0x9F; 0x00..=0x7F and 0xA0..=0xFF match Unicode code points.
    const CP1252_HIGH: [char; 32] = [
        '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}',
        '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
    ];

    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => CP1252_HIGH[(b - 0x80) as usize],
            other => char::from(other),
        })
        .collect()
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

fn push_credit(credits: &mut Vec<Credit>, role: &str, name: &str, language: Option<String>) {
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
            language,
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

fn extract_digits_or_trimmed(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        raw.trim().to_owned()
    } else {
        digits
    }
}

fn filename_stem(filename: &str) -> &str {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    base.strip_suffix(".sng")
        .or_else(|| base.strip_suffix(".SNG"))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_base64(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = chunk[0];
            let b1 = *chunk.get(1).unwrap_or(&0);
            let b2 = *chunk.get(2).unwrap_or(&0);
            let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(n & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    #[test]
    fn imports_bilingual_songbeamer_and_strips_visual_tags() {
        let comments_b64 = encode_base64(b"Synthetic comment line in Base64");
        let sng = format!(
            "\
#LangCount=2
#Title=Morgenlicht im Tal
#TitleLang2=Morning Light in the Valley
#TitleFormat=U
#Author=Example Lyricist
#Melody=Example Composer
#Translation=Example Translator
#(c)=2026 Example Publishing
#AddCopyrightInfo=Sample License Info
#CCLI=3000001
#ChurchSongID=42
#Songbook=Sample Book 1 / Hymnal 101
#Categories=Morning, Acoustic, Sample
#Keywords=Light Valley Morning Song
#Key=F
#Tempo=95
#TimeSignature=3/4
#VerseOrder=Intro,Vers 1,Refrain,Vers 2,Refrain,Bridge,Refrain
#BackgroundImage=sky_sample.jpg
#Font=Arial
#FontSize=32
#Color=$00FFFFFF
#OutlineColor=$00000000
#ShadowColor=$00000000
#ColorChords=$0000FFFF
#Align=Center
#VAlign=Middle
#Format=b
#Version=3
#Comments={comments_b64}
---
Intro
(Instrumental - 4 bars)
---
Vers 1
##1 Helles Licht scheint <b>über</b> uns,
##2 Brightest light shines <b>over</b> us;
##1 leise weht der Morgenwind.
##2 softly blows the morning breeze.
---
Refrain
##1 Klar und weit ist <c:$0000FFFF>dieser</c> Tag
##2 Clear and wide is this new day,
##1 alle Schatten weichen nun.
##2 all the shadows fade away.
---
Vers 2
##1 Hoch am Himmel steht das Licht,
##2 High above the golden sky,
##1 trägt uns durch die neue Zeit.
##2 guides us as the hours go by.
---
Bridge
##1 Singen wir gemeinsam nun!
(2x)"
        );

        let songs = import_bytes(sng.as_bytes(), "morning-light.sng")
            .expect("should import synthetic bilingual SongBeamer song");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Morgenlicht im Tal");
        assert_eq!(song.languages["en"].title, "Morning Light in the Valley");
        assert_eq!(song.musical.original_key, "F");
        assert_eq!(song.musical.bpm, "95");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "3000001");
        assert_eq!(
            song.metadata.categories,
            vec!["Morning", "Acoustic", "Sample"]
        );
        assert_eq!(
            song.metadata.tags,
            vec!["Light", "Valley", "Morning", "Song"]
        );
        assert_eq!(
            song.languages["de"].notes,
            "Synthetic comment line in Base64"
        );

        // VerseOrder mapped to canonical section IDs
        assert_eq!(
            song.musical.default_arrangement,
            vec!["i1", "v1", "r1", "v2", "r1", "b1", "r1"]
        );

        // German and English layers cleanly separated, visual tags (<b>, <c:...>) stripped
        let de_v1 = song.languages["de"]
            .sections
            .iter()
            .find(|s| s.id == "v1")
            .expect("de v1");
        assert_eq!(
            de_v1.chordpro,
            "Helles Licht scheint über uns,\nleise weht der Morgenwind."
        );
        let en_v1 = song.languages["en"]
            .sections
            .iter()
            .find(|s| s.id == "v1")
            .expect("en v1");
        assert_eq!(
            en_v1.chordpro,
            "Brightest light shines over us;\nsoftly blows the morning breeze."
        );

        let de_ref = song.languages["de"]
            .sections
            .iter()
            .find(|s| s.id == "r1")
            .expect("de refrain");
        assert!(!de_ref.chordpro.contains("<c:"));
        assert!(de_ref.chordpro.contains("Klar und weit ist dieser Tag"));
    }

    #[test]
    fn imports_songbeamer_base64_chords_multiline_comments_and_continuation_slide() {
        let comments_b64 = encode_base64(
            b"Stage instructions:\r\n- Verse 1 piano only\r\n- Chorus full ensemble",
        );
        // Body rows (0-indexed after first ---):
        // row 0: "Strophe 1:"
        // row 1: "##1 Sonne über <c:$0000FFFF>Bergen</c>, wir singen laut,"
        // row 2: "##2 Sunlight on the <b>mountains</b>, we sing aloud,"
        let chords_b64 = encode_base64(b"4,1,G\r\n20,1,D/F#\r\n4.5,2,Em7\r\n20,2,C\r\n");

        let sng = format!(
            "\
#LangCount=2
#Title=Sonnenschein am Berg
#TitleLang2=Sunlight on the Mountain
#Author=Sample Writer
#Melody=Sample Arranger
#(c)=2026 Synthetic Test
#CCLI=3000002
#Key=G
#Tempo=120
#TimeSignature=4/4
#VerseOrder=Strophe 1,Refrain,Bridge,Refrain
#Font=Example Sans
#Color=$00FF00FF
#BackgroundImage=color://$00FF0000
#Comments={comments_b64}
#Chords={chords_b64}
---
Strophe 1:
##1 Sonne über <c:$0000FFFF>Bergen</c>, wir singen laut,
##2 Sunlight on the <b>mountains</b>, we sing aloud,
##1 du bist der Anfang und das Ziel.
##2 you are the start and the horizon.


---
Refrain (2x)
##1 Laut erklingt das neue Lied!
##2 Loudly rings the brand new song!
(All together)
---
##1 Und wir erheben unsre Stimme!
##2 And we lift up every voice!
---
Bridge
##1 Ein heller Klang erfüllt den Raum!"
        );

        let songs = import_bytes(sng.as_bytes(), "sunlight-mountain.sng")
            .expect("should import synthetic SongBeamer with Base64 chords");
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Sonnenschein am Berg");
        assert_eq!(song.languages["en"].title, "Sunlight on the Mountain");
        assert_eq!(
            song.languages["de"].notes,
            "Stage instructions:\n- Verse 1 piano only\n- Chorus full ensemble"
        );
        assert_eq!(
            song.musical.default_arrangement,
            vec!["v1", "r1", "b1", "r1"]
        );

        // Base64 chords (including float column 4.5 and tag-snapping past <c:...>) injected cleanly
        let de_v1 = &song.languages["de"].sections[0];
        assert!(de_v1.chordpro.starts_with("[G]Sonne über "));
        assert!(de_v1.chordpro.contains("[D/F#]"));
        assert!(!de_v1.chordpro.contains("<c:"));

        let en_v1 = &song.languages["en"].sections[0];
        assert!(en_v1.chordpro.contains("[Em7]"));
        assert!(en_v1.chordpro.contains("[C]"));
        assert!(!en_v1.chordpro.contains("<b>"));

        // Headingless continuation slide merged into Refrain separated by blank line
        let de_ref = &song.languages["de"].sections[1];
        assert!(de_ref.chordpro.contains("Laut erklingt das neue Lied!"));
        assert!(de_ref
            .chordpro
            .contains("\n\nUnd wir erheben unsre Stimme!"));

        let en_ref = &song.languages["en"].sections[1];
        assert!(en_ref.chordpro.contains("Loudly rings the brand new song!"));
        assert!(en_ref
            .chordpro
            .contains("\n\nAnd we lift up every voice!"));
    }

    #[test]
    fn imports_trilingual_implicit_alternating_lines_and_cp1252_encoding() {
        // 3 languages without explicit #1/#2/#3 prefixes (official SongBeamer alternating rule)
        // plus Windows-1252 encoded umlauts (ü = 0xFC, ß = 0xDF).
        let mut raw = Vec::new();
        raw.extend_from_slice(b"#LangCount=3\r\n");
        raw.extend_from_slice(b"#Title=Wei\xDFes Licht\r\n");
        raw.extend_from_slice(b"#TitleLang2=White Light\r\n");
        raw.extend_from_slice(b"#TitleLang3=Lumi\xE8re Claire\r\n");
        raw.extend_from_slice(b"---\r\n");
        raw.extend_from_slice(b"Vers 1\r\n");
        raw.extend_from_slice(b"Wir singen f\xFCr die sch\xF6ne Zeit\r\n");
        raw.extend_from_slice(b"We sing about the bright new day\r\n");
        raw.extend_from_slice(b"Nous chantons pour le jour nouveau\r\n");
        raw.extend_from_slice(b"#H Play softly here\r\n");

        let songs = import_bytes(&raw, "trilingual.sng").expect("import CP1252 trilingual sng");
        let song = &songs[0];

        assert_eq!(song.languages.len(), 3);
        assert_eq!(song.languages["de"].title, "Weißes Licht");
        assert_eq!(song.languages["en"].title, "White Light");
        assert_eq!(song.languages["fr"].title, "Lumière Claire");

        assert!(song.languages["de"].sections[0]
            .chordpro
            .contains("Wir singen für die schöne Zeit"));
        assert_eq!(
            song.languages["en"].sections[0].chordpro,
            "We sing about the bright new day"
        );
        assert!(song.languages["fr"].sections[0]
            .chordpro
            .contains("Nous chantons pour le jour nouveau"));
        // Hidden #H line preserved as ChordPro comment, never leaked into other languages
        assert!(song.languages["fr"].sections[0]
            .chordpro
            .contains("{comment: Play softly here}"));
    }

    #[test]
    fn resolves_chords_for_raw_compact_and_unpadded_base64_variants() {
        // 1. Official SongBeamer raw row indices (counting blanks and "---")
        // row 0: "Vers 1", row 1: "##1 First line", row 2: "", row 3: "---", row 4: "Refrain", row 5: "##1 Second line"
        let chords_raw = encode_base64(b"4,1,C\r\n4,5,G\r\n").trim_end_matches('=').to_owned();
        let sng_raw = format!(
            "#LangCount=1\n#Title=Raw Row Test\n#Chords={chords_raw}\n---\nVers 1\n##1 First line\n\n---\nRefrain\n##1 Second line"
        );
        let song_raw = parse_songbeamer_sng(&sng_raw, "raw.sng").expect("raw rows");
        let raw_lang = &song_raw.default_language;
        assert_eq!(song_raw.languages[raw_lang].sections[0].chordpro, "[C]First line");
        assert_eq!(song_raw.languages[raw_lang].sections[1].chordpro, "[G]Second line");

        // 2. Compact row indices where blanks/"---"/later headings were omitted (rows 1, 2, 5, 6)
        let chords_compact = encode_base64(b"4,1,G\r\n4,2,Em7\r\n4,5,C\r\n15,6,D\r\n");
        let sng_compact = format!(
            "#LangCount=2\n#Title=Sonnenlicht\n#TitleLang2=Sunlight\n#Chords={chords_compact}\n---\nStrophe 1:\n##1 Sonne scheint heute,\n##2 Sun shines today,\n##1 der Tag ist hell.\n##2 the day is bright.\n\n\n---\nRefrain\n##1 Heller Klang erklingt!\n##2 Brightly rings the song!"
        );
        let song_compact = parse_songbeamer_sng(&sng_compact, "compact.sng").expect("compact rows");
        assert!(song_compact.languages["de"].sections[0].chordpro.starts_with("[G]Sonne"));
        assert!(song_compact.languages["en"].sections[0].chordpro.starts_with("[Em7]Sun"));
        assert!(song_compact.languages["de"].sections[1].chordpro.starts_with("[C]Heller"));
        assert!(song_compact.languages["en"].sections[1].chordpro.contains("[D]"));

        // 3. Lyric-only 0-based chord rows even when preceded by Intro heading + stage cue
        let chords_lyric_only = encode_base64(b"0,0,F\r\n11,0,C\r\n0,1,Dm\r\n");
        let sng_lyric = format!(
            "#LangCount=1\n#Title=Morgenlied\n#Chords={chords_lyric_only}\n---\nIntro\n(Instrumental - 4 Takte)\n---\nVers 1\n##1 Helles Licht scheint\n##1 über dem Tal"
        );
        let song_lyric = parse_songbeamer_sng(&sng_lyric, "lyric.sng").expect("lyric-only rows");
        let v1 = song_lyric.languages["de"]
            .sections
            .iter()
            .find(|s| s.id == "v1")
            .expect("v1");
        assert!(v1.chordpro.contains("[F]Helles"));
        assert!(v1.chordpro.contains("[C]"));
        assert!(v1.chordpro.contains("[Dm]über"));
    }

    #[test]
    fn rejects_non_songbeamer_inputs_cleanly() {
        assert!(matches!(
            parse_songbeamer_sng("<?xml version=\"1.0\"?><song/>", "x.xml"),
            Err(SongBeamerError::NotSongBeamer)
        ));
        assert!(matches!(
            parse_songbeamer_sng("{title: Song}\n[G]Hello", "x.cho"),
            Err(SongBeamerError::NotSongBeamer)
        ));
    }
}
