use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;
use zip::ZipArchive;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

const MAX_SLIDE_XML_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum PptxError {
    #[error("Could not read PowerPoint (.pptx) archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Invalid PowerPoint XML syntax: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("Input is not a valid PowerPoint / DeckCraft (.pptx) presentation")]
    NotPptx,
    #[error("PowerPoint presentation contains no readable text slides")]
    EmptyPresentation,
}

/// Controls how the first slide of a `.pptx` presentation is treated during import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PptxFirstSlideMode {
    /// Ask the user interactively on each `.pptx` import.
    #[default]
    Ask,
    /// Use the first slide as the song title (and optional subtitle) instead of a lyric section.
    UseAsTitle,
    /// Import the first slide as a regular song section/component.
    ImportAsSection,
}

/// Imports a PowerPoint / DeckCraft `.pptx` file using default non-interactive behavior
/// (imports all non-empty slides as sections).
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, PptxError> {
    import_bytes_with_mode(input, filename, PptxFirstSlideMode::ImportAsSection)
}

/// Imports a PowerPoint / DeckCraft `.pptx` file with explicit handling for the first slide:
/// - Reads true slide order from `ppt/presentation.xml` + `ppt/_rels/presentation.xml.rels`
///   (falling back to numeric `ppt/slides/slideN.xml` order).
/// - Extracts plain text only (`<a:p>`, `<a:r><a:t>`, `<a:br/>`, tables); ignores images,
///   animations, sounds, formatting, and slide-number/date/footer placeholders (`sldNum`, `dt`, `ftr`).
/// - Reads optional metadata from `docProps/core.xml` (`dc:title`, `dc:creator`, `dc:description`, `cp:keywords`).
/// - Classifies repeated slides (≥ 2 occurrences) as deduplicated `chorus` sections and unique
///   slides as `verse` sections, preserving the exact sequence in `musical.default_arrangement`.
pub fn import_bytes_with_mode(
    input: &[u8],
    filename: &str,
    mode: PptxFirstSlideMode,
) -> Result<Vec<Song>, PptxError> {
    let extracted = extract_pptx_content(input)?;
    if extracted.slides.is_empty() {
        return Err(PptxError::EmptyPresentation);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut title = extracted.core_title.clone();
    let mut subtitle = String::new();
    let mut notes = extracted.core_description.clone();

    if !extracted.core_creator.is_empty() {
        for author in split_authors(&extracted.core_creator) {
            push_credit(&mut metadata.credits, "author", &author);
        }
    }
    for kw in extracted.core_keywords {
        if !metadata.tags.iter().any(|t| t.eq_ignore_ascii_case(&kw)) {
            metadata.tags.push(kw);
        }
    }

    // Apply first-slide mode when there is at least one remaining lyric slide after slide 1.
    let lyric_slides: &[ExtractedSlide] =
        if mode == PptxFirstSlideMode::UseAsTitle && extracted.slides.len() >= 2 {
            let first = &extracted.slides[0];
            if !first.title_text.is_empty() {
                title = first.title_text.clone();
                if !first.subtitle_text.is_empty() {
                    subtitle = first.subtitle_text.clone();
                }
            } else {
                let mut lines = first.full_text.lines().map(str::trim).filter(|l| !l.is_empty());
                if let Some(first_line) = lines.next() {
                    title = first_line.to_owned();
                }
                let rest: Vec<&str> = lines.collect();
                if !rest.is_empty() && subtitle.is_empty() {
                    subtitle = rest.join(" — ");
                }
            }
            &extracted.slides[1..]
        } else {
            &extracted.slides[..]
        };

    if title.trim().is_empty() {
        title = fallback_title_from_filename(filename);
    }

    // Count normalized occurrences across lyric slides to detect repetitive Choruses.
    let prepared_slides: Vec<(Option<(String, String)>, String, String)> = lyric_slides
        .iter()
        .filter_map(|slide| {
            let trimmed = slide.full_text.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (explicit_heading, body) = split_optional_slide_heading(trimmed);
            let body_trimmed = body.trim().to_owned();
            if body_trimmed.is_empty() {
                return None;
            }
            let norm_key = normalize_comparison_key(&body_trimmed);
            Some((explicit_heading, body_trimmed, norm_key))
        })
        .collect();

    if prepared_slides.is_empty() {
        return Err(PptxError::EmptyPresentation);
    }

    let mut occurrence_counts: HashMap<String, usize> = HashMap::new();
    for (_, _, norm_key) in &prepared_slides {
        *occurrence_counts.entry(norm_key.clone()).or_insert(0) += 1;
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut seen_by_key: HashMap<(String, String), String> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for (explicit_heading, body, norm_key) in prepared_slides {
        let repeated = occurrence_counts.get(&norm_key).copied().unwrap_or(0) >= 2;

        let (section_type, explicit_label) = if let Some((sec_type, label)) = explicit_heading {
            (sec_type, Some(label))
        } else if repeated {
            ("chorus".to_owned(), None)
        } else {
            ("verse".to_owned(), None)
        };

        let dedup_key = (section_type.clone(), norm_key);
        if let Some(existing_id) = seen_by_key.get(&dedup_key) {
            arrangement.push(existing_id.clone());
            continue;
        }

        let (id, ordinal) = next_section_id_and_ordinal(&section_type, &mut type_counters);
        let label = explicit_label.unwrap_or_else(|| match section_type.as_str() {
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

        seen_by_key.insert(dedup_key, id.clone());
        arrangement.push(id.clone());
        sections.push(Section {
            id,
            section_type,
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
    let default_language = detect_language(&sample);
    let slug = sanitize_slug(&title);

    notes = notes.trim().to_owned();

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle,
            alt_titles: Vec::new(),
            notes,
            copyright: String::new(),
            sections,
        },
    );

    Ok(vec![Song {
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
    }])
}

/// Returns a short preview of the first non-empty slide of a `.pptx` presentation so the UI can
/// show the user what is on Slide 1 when asking how to handle it.
pub fn preview_first_slide(input: &[u8]) -> Result<Option<String>, PptxError> {
    let extracted = extract_pptx_content(input)?;
    let Some(first) = extracted.slides.first() else {
        return Ok(None);
    };
    let preview = first
        .full_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join("\n");
    if preview.is_empty() {
        Ok(None)
    } else {
        Ok(Some(preview))
    }
}

struct ExtractedSlide {
    full_text: String,
    title_text: String,
    subtitle_text: String,
}

struct ExtractedPptx {
    core_title: String,
    core_creator: String,
    core_description: String,
    core_keywords: Vec<String>,
    slides: Vec<ExtractedSlide>,
}

fn extract_pptx_content(input: &[u8]) -> Result<ExtractedPptx, PptxError> {
    if !input.starts_with(b"PK\x03\x04") && !input.starts_with(b"PK\x05\x06") {
        return Err(PptxError::NotPptx);
    }

    let mut archive = ZipArchive::new(Cursor::new(input))?;
    let mut entry_names: HashMap<String, String> = HashMap::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if !entry.is_dir() {
            let raw = entry.name().to_owned();
            let norm = raw.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase();
            entry_names.insert(norm, raw);
        }
    }

    let has_presentation = entry_names.contains_key("ppt/presentation.xml");
    let has_any_slide = entry_names
        .keys()
        .any(|k| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"));
    if !has_presentation && !has_any_slide {
        return Err(PptxError::NotPptx);
    }

    // Optional core Dublin Core metadata (`docProps/core.xml`).
    let mut core_title = String::new();
    let mut core_creator = String::new();
    let mut core_description = String::new();
    let mut core_keywords = Vec::new();
    if let Some(core_xml) = read_zip_text(&mut archive, &entry_names, "docprops/core.xml") {
        if let Ok(doc) = Document::parse(&core_xml) {
            for child in doc.root_element().children().filter(Node::is_element) {
                let local = child.tag_name().name().to_ascii_lowercase();
                let val = collect_element_text(child).trim().to_owned();
                if val.is_empty() {
                    continue;
                }
                match local.as_str() {
                    "title" => core_title = val,
                    "creator" => core_creator = val,
                    "description" => core_description = val,
                    "keywords" => {
                        for kw in val.split([',', ';']) {
                            let cleaned = kw.trim();
                            if !cleaned.is_empty() {
                                core_keywords.push(cleaned.to_owned());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // Resolve ordered slide paths via `ppt/presentation.xml` + `ppt/_rels/presentation.xml.rels`.
    let slide_paths = resolve_slide_order(&mut archive, &entry_names);

    let mut slides = Vec::new();
    for slide_path in slide_paths {
        let Some(xml) = read_zip_text(&mut archive, &entry_names, &slide_path) else {
            continue;
        };
        if let Ok(extracted) = extract_slide_from_xml(&xml) {
            if !extracted.full_text.trim().is_empty() {
                slides.push(extracted);
            }
        }
    }

    Ok(ExtractedPptx {
        core_title,
        core_creator,
        core_description,
        core_keywords,
        slides,
    })
}

fn resolve_slide_order(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entry_names: &HashMap<String, String>,
) -> Vec<String> {
    let mut rel_targets: HashMap<String, String> = HashMap::new();
    if let Some(rels_xml) =
        read_zip_text(archive, entry_names, "ppt/_rels/presentation.xml.rels")
    {
        if let Ok(doc) = Document::parse(&rels_xml) {
            for rel in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Relationship"))
            {
                if let (Some(id), Some(target)) = (rel.attribute("Id"), rel.attribute("Target")) {
                    let resolved = normalize_ppt_target(target);
                    rel_targets.insert(id.to_owned(), resolved);
                }
            }
        }
    }

    let mut ordered = Vec::new();
    if let Some(pres_xml) = read_zip_text(archive, entry_names, "ppt/presentation.xml") {
        if let Ok(doc) = Document::parse(&pres_xml) {
            for sld_id in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("sldId"))
            {
                // `r:id` attribute carries the relationship ID in OOXML Relationships namespace.
                let rid = sld_id
                    .attributes()
                    .find(|attr| attr.name().eq_ignore_ascii_case("id") && attr.namespace().is_some())
                    .or_else(|| {
                        sld_id
                            .attributes()
                            .find(|attr| attr.name().eq_ignore_ascii_case("r:id"))
                    })
                    .map(|attr| attr.value());
                if let Some(rid) = rid {
                    if let Some(target) = rel_targets.get(rid) {
                        if entry_names.contains_key(target) {
                            ordered.push(target.clone());
                        }
                    }
                }
            }
        }
    }

    if !ordered.is_empty() {
        return ordered;
    }

    // Fallback: sort `ppt/slides/slideN.xml` numerically by slide number.
    let mut fallback: Vec<(u32, String)> = entry_names
        .keys()
        .filter(|k| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"))
        .map(|k| {
            let num = k
                .trim_start_matches("ppt/slides/slide")
                .trim_end_matches(".xml")
                .parse::<u32>()
                .unwrap_or(u32::MAX);
            (num, k.clone())
        })
        .collect();
    fallback.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    fallback.into_iter().map(|(_, p)| p).collect()
}

fn normalize_ppt_target(target: &str) -> String {
    let cleaned = target.replace('\\', "/");
    if let Some(abs) = cleaned.strip_prefix('/') {
        return abs.to_ascii_lowercase();
    }
    let rel = cleaned.trim_start_matches("./");
    if let Some(up) = rel.strip_prefix("../") {
        up.to_ascii_lowercase()
    } else if rel.to_ascii_lowercase().starts_with("ppt/") {
        rel.to_ascii_lowercase()
    } else {
        format!("ppt/{}", rel.to_ascii_lowercase())
    }
}

fn read_zip_text(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entry_names: &HashMap<String, String>,
    normalized_key: &str,
) -> Option<String> {
    let actual_name = entry_names.get(normalized_key)?;
    let mut entry = archive.by_name(actual_name).ok()?;
    if entry.size() > MAX_SLIDE_XML_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(entry.size().min(65536) as usize);
    entry.read_to_end(&mut bytes).ok()?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    Some(String::from_utf8_lossy(bytes).into_owned())
}

fn extract_slide_from_xml(xml: &str) -> Result<ExtractedSlide, PptxError> {
    let doc = Document::parse(xml)?;
    let mut full_blocks: Vec<String> = Vec::new();
    let mut title_blocks: Vec<String> = Vec::new();
    let mut subtitle_blocks: Vec<String> = Vec::new();

    // Traverse `<p:sp>` shapes (skipping slide numbers, dates, footers, headers) and `<a:tbl>` tables.
    for node in doc.descendants().filter(Node::is_element) {
        let local = node.tag_name().name();
        if local.eq_ignore_ascii_case("sp") {
            let ph_type = find_placeholder_type(node);
            if matches!(
                ph_type.as_deref(),
                Some("sldNum" | "dt" | "ftr" | "hdr")
            ) {
                continue;
            }
            let Some(tx_body) = node
                .children()
                .find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("txBody"))
            else {
                continue;
            };
            let text = extract_paragraphs_text(tx_body);
            if text.is_empty() {
                continue;
            }
            match ph_type.as_deref() {
                Some("ctrTitle" | "title") => title_blocks.push(text.clone()),
                Some("subTitle") => subtitle_blocks.push(text.clone()),
                _ => {}
            }
            full_blocks.push(text);
        } else if local.eq_ignore_ascii_case("tbl") {
            for cell in node
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("tc"))
            {
                let text = extract_paragraphs_text(cell);
                if !text.is_empty() {
                    full_blocks.push(text);
                }
            }
        }
    }

    Ok(ExtractedSlide {
        full_text: full_blocks.join("\n"),
        title_text: title_blocks.join(" "),
        subtitle_text: subtitle_blocks.join(" — "),
    })
}

fn find_placeholder_type(shape_node: Node<'_, '_>) -> Option<String> {
    let nv_sp_pr = shape_node
        .children()
        .find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("nvSpPr"))?;
    let nv_pr = nv_sp_pr
        .children()
        .find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("nvPr"))?;
    let ph = nv_pr
        .children()
        .find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("ph"))?;
    ph.attribute("type").map(|t| t.trim().to_owned())
}

fn extract_paragraphs_text(container: Node<'_, '_>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for p in container
        .children()
        .filter(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("p"))
    {
        let mut line = String::new();
        for child in p.children().filter(Node::is_element) {
            let local = child.tag_name().name();
            if local.eq_ignore_ascii_case("r") || local.eq_ignore_ascii_case("fld") {
                for t in child
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("t"))
                {
                    if let Some(txt) = t.text() {
                        line.push_str(txt);
                    }
                }
            } else if local.eq_ignore_ascii_case("br") {
                line.push('\n');
            } else if local.eq_ignore_ascii_case("tab") {
                line.push(' ');
            }
        }
        let cleaned = line
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n");
        if !cleaned.trim().is_empty() {
            lines.push(cleaned);
        }
    }
    lines.join("\n")
}

fn split_optional_slide_heading(slide_text: &str) -> (Option<(String, String)>, String) {
    let mut lines = slide_text.lines();
    let Some(first_line) = lines.next() else {
        return (None, String::new());
    };
    let rest: Vec<&str> = lines.collect();
    if rest.is_empty() {
        return (None, slide_text.to_owned());
    }
    if let Some(classified) = classify_explicit_heading_line(first_line.trim()) {
        return (Some(classified), rest.join("\n"));
    }
    (None, slide_text.to_owned())
}

fn classify_explicit_heading_line(line: &str) -> Option<(String, String)> {
    let candidate = if let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        inner.trim()
    } else if let Some(before) = line.strip_suffix(':') {
        before.trim()
    } else {
        return None;
    };

    let normalized = candidate.to_ascii_lowercase();
    const PREFIXES: &[(&str, &str, &str)] = &[
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("prechorus", "pre_chorus", "Pre-Chorus"),
        ("pre chorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("postchorus", "post_chorus", "Post-Chorus"),
        ("post chorus", "post_chorus", "Post-Chorus"),
        ("strophe", "verse", "Verse"),
        ("refrain", "refrain", "Refrain"),
        ("chorus", "chorus", "Chorus"),
        ("bridge", "bridge", "Bridge"),
        ("brücke", "bridge", "Bridge"),
        ("verse", "verse", "Verse"),
        ("vers", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
        ("ending", "ending", "Ending"),
        ("coda", "coda", "Coda"),
        ("tag", "tag", "Tag"),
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

fn collect_element_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for descendant in node.descendants().filter(Node::is_text) {
        if let Some(text) = descendant.text() {
            out.push_str(text);
        }
    }
    out
}

fn split_authors(raw: &str) -> Vec<String> {
    let mut result = Vec::new();
    for part in raw.split([';', '/']) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn slide_xml(shapes: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>{shapes}</p:spTree></p:cSld>
</p:sld>"#
        )
    }

    fn text_shape(ph_type: Option<&str>, paragraphs: &[&str]) -> String {
        let ph = ph_type
            .map(|t| format!(r#"<p:ph type="{t}"/>"#))
            .unwrap_or_default();
        let paras = paragraphs
            .iter()
            .map(|p| format!(r#"<a:p><a:r><a:t>{p}</a:t></a:r></a:p>"#))
            .collect::<String>();
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Text"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:txBody><a:bodyPr/>{paras}</p:txBody></p:sp>"#
        )
    }

    fn build_synthetic_pptx() -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();

            // Presentation order intentionally puts slide1, slide3, slide2, slide4, slide2 (reordered!)
            zip.start_file("ppt/presentation.xml", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId3"/>
    <p:sldId id="258" r:id="rId2"/>
    <p:sldId id="259" r:id="rId4"/>
    <p:sldId id="260" r:id="rId5"/>
    <p:sldId id="261" r:id="rId6"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            zip.start_file("ppt/_rels/presentation.xml.rels", opts)
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Target="slides/slide2.xml"/>
  <Relationship Id="rId3" Target="slides/slide3.xml"/>
  <Relationship Id="rId4" Target="slides/slide4.xml"/>
  <Relationship Id="rId5" Target="slides/slide5.xml"/>
  <Relationship Id="rId6" Target="slides/slide6.xml"/>
</Relationships>"#,
            )
            .unwrap();

            zip.start_file("docProps/core.xml", opts).unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"
                   xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>Core Fallback Title</dc:title>
  <dc:creator>Clara Muster</dc:creator>
  <dc:description>Ruhiges Lied am Morgen.</dc:description>
  <cp:keywords>Morgen, Lob</cp:keywords>
</cp:coreProperties>"#,
            )
            .unwrap();

            // Slide 1: Title slide
            zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
            zip.write_all(
                slide_xml(&format!(
                    "{}{}{}",
                    text_shape(Some("ctrTitle"), &["Morgenlicht am See"]),
                    text_shape(Some("subTitle"), &["Melodie im Tal"]),
                    text_shape(Some("sldNum"), &["1"]),
                ))
                .as_bytes(),
            )
            .unwrap();

            // Slide 3 (comes 2nd in presentation.xml!): Verse 1 + footer/date to ignore
            zip.start_file("ppt/slides/slide3.xml", opts).unwrap();
            zip.write_all(
                slide_xml(&format!(
                    "{}{}{}",
                    text_shape(None, &["Helles Licht am frühen Morgen,", "Frieden liegt auf diesem Land."]),
                    text_shape(Some("ftr"), &["Gemeinde Musterstadt"]),
                    text_shape(Some("dt"), &["29.12.2026"]),
                ))
                .as_bytes(),
            )
            .unwrap();

            // Slide 2 (comes 3rd): Chorus (repeated on slide 5!)
            zip.start_file("ppt/slides/slide2.xml", opts).unwrap();
            zip.write_all(
                slide_xml(&text_shape(
                    None,
                    &["Wir erheben unsre Stimme,", "singen froh im hellen Tag."],
                ))
                .as_bytes(),
            )
            .unwrap();

            // Slide 4: Verse 2
            zip.start_file("ppt/slides/slide4.xml", opts).unwrap();
            zip.write_all(
                slide_xml(&text_shape(
                    None,
                    &["Neue Wege liegen offen,", "Hoffnung leuchtet überall."],
                ))
                .as_bytes(),
            )
            .unwrap();

            // Slide 5: Chorus repeated
            zip.start_file("ppt/slides/slide5.xml", opts).unwrap();
            zip.write_all(
                slide_xml(&text_shape(
                    None,
                    &["Wir erheben unsre Stimme,", "singen froh im hellen Tag."],
                ))
                .as_bytes(),
            )
            .unwrap();

            // Slide 6: Blank divider slide (must be skipped)
            zip.start_file("ppt/slides/slide6.xml", opts).unwrap();
            zip.write_all(slide_xml("").as_bytes()).unwrap();

            zip.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn imports_pptx_using_first_slide_as_title_and_deduplicates_chorus() {
        let pptx = build_synthetic_pptx();

        let preview = preview_first_slide(&pptx)
            .expect("preview")
            .expect("first slide text");
        assert!(preview.contains("Morgenlicht am See"));

        let songs = import_bytes_with_mode(&pptx, "lied_04.pptx", PptxFirstSlideMode::UseAsTitle)
            .expect("import pptx");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        let layer = &song.languages["de"];
        assert_eq!(layer.title, "Morgenlicht am See");
        assert_eq!(layer.subtitle, "Melodie im Tal");
        assert_eq!(layer.notes, "Ruhiges Lied am Morgen.");
        assert_eq!(song.metadata.credits[0].name, "Clara Muster");
        assert_eq!(song.metadata.tags, vec!["Morgen", "Lob"]);

        // 3 unique sections: Verse 1, Chorus (deduplicated!), Verse 2
        assert_eq!(layer.sections.len(), 3);
        assert_eq!(layer.sections[0].id, "v1");
        assert_eq!(layer.sections[0].section_type, "verse");
        assert!(layer.sections[0]
            .chordpro
            .starts_with("Helles Licht am frühen Morgen,"));
        // Footer, date, and slide number must NOT appear
        assert!(!layer.sections[0].chordpro.contains("Gemeinde Musterstadt"));
        assert!(!layer.sections[0].chordpro.contains("29.12.2026"));

        assert_eq!(layer.sections[1].id, "c1");
        assert_eq!(layer.sections[1].section_type, "chorus");
        assert_eq!(layer.sections[1].label, "Chorus");

        assert_eq!(layer.sections[2].id, "v2");
        assert_eq!(layer.sections[2].section_type, "verse");

        // Exact order from presentation.xml: v1, c1, v2, c1
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn imports_pptx_with_first_slide_as_song_section() {
        let pptx = build_synthetic_pptx();
        let songs =
            import_bytes_with_mode(&pptx, "lied_04.pptx", PptxFirstSlideMode::ImportAsSection)
                .expect("import pptx with slide 1");
        let song = &songs[0];
        let layer = &song.languages["de"];

        // Title falls back to docProps/core.xml since Slide 1 is kept as Verse 1
        assert_eq!(layer.title, "Core Fallback Title");
        assert_eq!(layer.sections.len(), 4);
        assert!(layer.sections[0].chordpro.contains("Morgenlicht am See"));
        assert_eq!(
            song.musical.default_arrangement,
            vec!["v1", "v2", "c1", "v3", "c1"]
        );
    }

    #[test]
    fn rejects_non_pptx_inputs() {
        assert!(matches!(
            import_bytes(b"plain text", "notes.pptx"),
            Err(PptxError::NotPptx)
        ));
    }
}
