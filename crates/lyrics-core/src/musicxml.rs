use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use thiserror::Error;
use uuid::Uuid;
use zip::ZipArchive;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

const MAX_MXL_XML_BYTES: u64 = 32 * 1024 * 1024;
const MEASURES_PER_LINE_FALLBACK: usize = 4;

#[derive(Debug, Error)]
pub enum MusicXmlError {
    #[error("Invalid MusicXML syntax: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("Could not read compressed MusicXML (.mxl) archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Input is not a MusicXML (<score-partwise> / <score-timewise>) document")]
    NotMusicXml,
    #[error("MusicXML score contains no embedded lyrics")]
    NoLyricsFound,
}

/// Imports a **MusicXML** score (`.musicxml`, `.xml`, or compressed `.mxl` ZIP container).
///
/// Follows the W3C MusicXML 3.1 / 4.0 specification:
/// - Validates `<score-partwise>` (and `<score-timewise>`) root elements.
/// - Extracts metadata from `<work-title>`, `<movement-title>`, `<identification>` (`<creator>`,
///   `<rights>`), and `<credit>`.
/// - Extracts musical attributes: `<key>` (`fifths` + `mode`), `<time>` (`beats`/`beat-type`),
///   and `<sound tempo="..."/>` / `<metronome><per-minute>`.
/// - Joins `<lyric number="...">` syllables accurately using `<syllabic>` (`single`, `begin`,
///   `middle`, `end`) and separates multi-verse lyric lines (`number="1"`, `"2"`, …) into distinct
///   sections.
/// - Decodes `<harmony>` chord symbols (`<root>`, `<kind>`, `<degree>`, `<bass>`) across parts
///   and aligns them by `(measure, beat)` directly into inline ChordPro `[Chord]` tags.
/// - Honors `<rehearsal>` section marks and `<print new-system="yes"/>` line breaks.
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, MusicXmlError> {
    let xml = if input.starts_with(b"PK\x03\x04") || input.starts_with(b"PK\x05\x06") {
        extract_mxl_root_xml(input)?
    } else {
        decode_utf8_or_cp1252(input)
    };
    let song = parse_musicxml(&xml, filename)?;
    Ok(vec![song])
}

fn extract_mxl_root_xml(input: &[u8]) -> Result<String, MusicXmlError> {
    let mut archive = ZipArchive::new(Cursor::new(input))?;

    // Check official `META-INF/container.xml` for `<rootfile full-path="..."/>`.
    let mut root_path: Option<String> = None;
    if let Ok(mut entry) = archive.by_name("META-INF/container.xml") {
        let mut buf = String::new();
        if entry.read_to_string(&mut buf).is_ok() {
            if let Ok(doc) = Document::parse(&buf) {
                for node in doc
                    .descendants()
                    .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("rootfile"))
                {
                    if let Some(full_path) = node.attribute("full-path") {
                        let cleaned = full_path.trim();
                        if !cleaned.is_empty() {
                            root_path = Some(cleaned.to_owned());
                            break;
                        }
                    }
                }
            }
        }
    }

    if let Some(path) = root_path {
        if let Ok(mut entry) = archive.by_name(&path) {
            if entry.size() <= MAX_MXL_XML_BYTES {
                let mut bytes = Vec::new();
                if entry.read_to_end(&mut bytes).is_ok() {
                    return Ok(decode_utf8_or_cp1252(&bytes));
                }
            }
        }
    }

    // Fallback: first `.musicxml` or `.xml` outside `META-INF/`.
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() || entry.size() > MAX_MXL_XML_BYTES {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name.to_ascii_uppercase().starts_with("META-INF/") {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".musicxml") || lower.ends_with(".xml") {
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_ok() {
                return Ok(decode_utf8_or_cp1252(&bytes));
            }
        }
    }

    Err(MusicXmlError::NotMusicXml)
}

#[derive(Clone, Debug)]
struct LyricSyllable {
    measure_idx: usize,
    beat_thousandths: i64,
    order: usize,
    verse_num: String,
    text: String,
    syllabic: String,
    rehearsal: Option<String>,
    new_line_before: bool,
}

#[derive(Clone, Debug)]
struct HarmonyEvent {
    measure_idx: usize,
    beat_thousandths: i64,
    order: usize,
    chord: String,
}

/// Parses a MusicXML document string into a ProjectorCraft [`Song`].
pub fn parse_musicxml(xml: &str, filename: &str) -> Result<Song, MusicXmlError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() || !trimmed.contains('<') {
        return Err(MusicXmlError::NotMusicXml);
    }

    let doc = Document::parse(trimmed)?;
    let root = doc.root_element();
    let root_name = root.tag_name().name();
    let is_partwise = root_name.eq_ignore_ascii_case("score-partwise");
    let is_timewise = root_name.eq_ignore_ascii_case("score-timewise");
    if !is_partwise && !is_timewise {
        return Err(MusicXmlError::NotMusicXml);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut title = String::new();
    let mut subtitle = String::new();

    // 1. Metadata: <work><work-title>, <movement-title>, <identification>, <credit>
    if let Some(work) = child_by_name_ci(root, "work") {
        if let Some(wt) = child_text_trimmed(work, "work-title") {
            title = wt;
        }
    }
    if title.is_empty() {
        if let Some(mt) = child_text_trimmed(root, "movement-title") {
            title = mt;
        }
    }

    if let Some(ident) = child_by_name_ci(root, "identification") {
        for child in ident.children().filter(Node::is_element) {
            let name = child.tag_name().name().to_ascii_lowercase();
            let val = collect_element_text(child).trim().to_owned();
            if val.is_empty() {
                continue;
            }
            if name == "creator" {
                let raw_type = child.attribute("type").unwrap_or("author").trim().to_ascii_lowercase();
                let role = match raw_type.as_str() {
                    "composer" | "music" => "composer",
                    "lyricist" | "words" => "lyricist",
                    "arranger" => "arranger",
                    "translator" => "translator",
                    _ => "author",
                };
                push_credit(&mut metadata.credits, role, &val);
            } else if name == "rights" && metadata.copyright.is_empty() {
                metadata.copyright = strip_leading_copyright_symbol(&val);
            }
        }
    }

    for credit_node in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("credit"))
    {
        let credit_type = child_text_trimmed(credit_node, "credit-type")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let words = credit_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("credit-words"))
            .map(collect_element_text)
            .collect::<Vec<_>>()
            .join(" ");
        let words = words.trim();
        if words.is_empty() {
            continue;
        }
        match credit_type.as_str() {
            "title" if title.is_empty() => title = words.to_owned(),
            "subtitle" if subtitle.is_empty() => subtitle = words.to_owned(),
            "composer" => push_credit(&mut metadata.credits, "composer", words),
            "lyricist" => push_credit(&mut metadata.credits, "lyricist", words),
            "rights" if metadata.copyright.is_empty() => {
                metadata.copyright = strip_leading_copyright_symbol(words);
            }
            _ => {}
        }
    }

    // 2. Traverse parts & measures to extract musical metadata, harmony chords, and vocal lyrics.
    let mut all_harmonies: Vec<HarmonyEvent> = Vec::new();
    let mut part_lyrics: Vec<Vec<LyricSyllable>> = Vec::new();
    let mut has_any_system_breaks = false;
    let mut global_order = 0usize;

    if is_partwise {
        for part_node in root
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("part"))
        {
            let mut divisions: i64 = 1;
            let mut syllables: Vec<LyricSyllable> = Vec::new();

            for (measure_idx, measure_node) in part_node
                .children()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("measure"))
                .enumerate()
            {
                let mut cursor_pos: i64 = 0;
                let mut prev_note_pos: i64 = 0;
                let mut pending_rehearsal: Option<String> = None;
                let mut measure_new_line = false;

                for elem in measure_node.children().filter(Node::is_element) {
                    let tag = elem.tag_name().name().to_ascii_lowercase();
                    match tag.as_str() {
                        "print" => {
                            let new_sys = elem
                                .attribute("new-system")
                                .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                            let new_page = elem
                                .attribute("new-page")
                                .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                            if (new_sys || new_page) && measure_idx > 0 {
                                measure_new_line = true;
                                has_any_system_breaks = true;
                            }
                        }
                        "attributes" => {
                            if let Some(div_str) = child_text_trimmed(elem, "divisions") {
                                if let Ok(d) = div_str.parse::<i64>() {
                                    if d > 0 {
                                        divisions = d;
                                    }
                                }
                            }
                            extract_musical_attributes(elem, &mut musical);
                        }
                        "direction" => {
                            extract_direction_info(elem, &mut musical, &mut pending_rehearsal);
                        }
                        "sound" => {
                            extract_sound_tempo(elem, &mut musical);
                        }
                        "backup" => {
                            if let Some(dur) = child_i64(elem, "duration") {
                                cursor_pos = (cursor_pos - dur).max(0);
                            }
                        }
                        "forward" => {
                            if let Some(dur) = child_i64(elem, "duration") {
                                cursor_pos = cursor_pos.saturating_add(dur);
                            }
                        }
                        "harmony" => {
                            if let Some(chord) = decode_musicxml_harmony(elem) {
                                let offset = child_i64(elem, "offset").unwrap_or(0);
                                let beat_thousandths =
                                    ((cursor_pos + offset) * 1000) / divisions.max(1);
                                all_harmonies.push(HarmonyEvent {
                                    measure_idx,
                                    beat_thousandths,
                                    order: global_order,
                                    chord,
                                });
                                global_order += 1;
                            }
                        }
                        "note" => {
                            let is_chord_tone = child_by_name_ci(elem, "chord").is_some();
                            let is_grace = child_by_name_ci(elem, "grace").is_some();
                            let note_pos = if is_chord_tone { prev_note_pos } else { cursor_pos };
                            let beat_thousandths = (note_pos * 1000) / divisions.max(1);

                            let lyric_nodes: Vec<Node<'_, '_>> = elem
                                .children()
                                .filter(|n| {
                                    n.is_element()
                                        && n.tag_name().name().eq_ignore_ascii_case("lyric")
                                })
                                .collect();
                            if !lyric_nodes.is_empty() {
                                let mut note_rehearsal = pending_rehearsal.take();
                                let note_new_line = measure_new_line;
                                measure_new_line = false;
                                for lyric_node in lyric_nodes {
                                    if let Some((text, syllabic)) =
                                        extract_lyric_element(lyric_node)
                                    {
                                        let verse_num = lyric_node
                                            .attribute("number")
                                            .map(|s| s.trim().to_owned())
                                            .filter(|s| !s.is_empty())
                                            .unwrap_or_else(|| "1".to_owned());
                                        syllables.push(LyricSyllable {
                                            measure_idx,
                                            beat_thousandths,
                                            order: global_order,
                                            verse_num,
                                            text,
                                            syllabic,
                                            rehearsal: note_rehearsal.take(),
                                            new_line_before: note_new_line,
                                        });
                                        global_order += 1;
                                    }
                                }
                            }

                            if !is_chord_tone && !is_grace {
                                prev_note_pos = cursor_pos;
                                if let Some(dur) = child_i64(elem, "duration") {
                                    cursor_pos = cursor_pos.saturating_add(dur);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            if !syllables.is_empty() {
                part_lyrics.push(syllables);
            }
        }
    } else {
        // `<score-timewise>`: measures are direct children of root, containing `<part>` children.
        let mut divisions_by_part: HashMap<String, i64> = HashMap::new();
        let mut lyrics_by_part: BTreeMap<String, Vec<LyricSyllable>> = BTreeMap::new();

        for (measure_idx, measure_node) in root
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("measure"))
            .enumerate()
        {
            for part_node in measure_node
                .children()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("part"))
            {
                let part_id = part_node.attribute("id").unwrap_or("P1").to_owned();
                let divisions = divisions_by_part.entry(part_id.clone()).or_insert(1);
                let mut cursor_pos: i64 = 0;
                let mut prev_note_pos: i64 = 0;
                let mut pending_rehearsal: Option<String> = None;
                let mut measure_new_line = false;

                for elem in part_node.children().filter(Node::is_element) {
                    let tag = elem.tag_name().name().to_ascii_lowercase();
                    match tag.as_str() {
                        "print" => {
                            let new_sys = elem
                                .attribute("new-system")
                                .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                            if new_sys && measure_idx > 0 {
                                measure_new_line = true;
                                has_any_system_breaks = true;
                            }
                        }
                        "attributes" => {
                            if let Some(div_str) = child_text_trimmed(elem, "divisions") {
                                if let Ok(d) = div_str.parse::<i64>() {
                                    if d > 0 {
                                        *divisions = d;
                                    }
                                }
                            }
                            extract_musical_attributes(elem, &mut musical);
                        }
                        "direction" => {
                            extract_direction_info(elem, &mut musical, &mut pending_rehearsal);
                        }
                        "sound" => extract_sound_tempo(elem, &mut musical),
                        "backup" => {
                            if let Some(dur) = child_i64(elem, "duration") {
                                cursor_pos = (cursor_pos - dur).max(0);
                            }
                        }
                        "forward" => {
                            if let Some(dur) = child_i64(elem, "duration") {
                                cursor_pos = cursor_pos.saturating_add(dur);
                            }
                        }
                        "harmony" => {
                            if let Some(chord) = decode_musicxml_harmony(elem) {
                                let offset = child_i64(elem, "offset").unwrap_or(0);
                                let beat_thousandths =
                                    ((cursor_pos + offset) * 1000) / (*divisions).max(1);
                                all_harmonies.push(HarmonyEvent {
                                    measure_idx,
                                    beat_thousandths,
                                    order: global_order,
                                    chord,
                                });
                                global_order += 1;
                            }
                        }
                        "note" => {
                            let is_chord_tone = child_by_name_ci(elem, "chord").is_some();
                            let is_grace = child_by_name_ci(elem, "grace").is_some();
                            let note_pos = if is_chord_tone { prev_note_pos } else { cursor_pos };
                            let beat_thousandths = (note_pos * 1000) / (*divisions).max(1);

                            let lyric_nodes: Vec<Node<'_, '_>> = elem
                                .children()
                                .filter(|n| {
                                    n.is_element()
                                        && n.tag_name().name().eq_ignore_ascii_case("lyric")
                                })
                                .collect();
                            if !lyric_nodes.is_empty() {
                                let mut note_rehearsal = pending_rehearsal.take();
                                let note_new_line = measure_new_line;
                                measure_new_line = false;
                                for lyric_node in lyric_nodes {
                                    if let Some((text, syllabic)) =
                                        extract_lyric_element(lyric_node)
                                    {
                                        let verse_num = lyric_node
                                            .attribute("number")
                                            .map(|s| s.trim().to_owned())
                                            .filter(|s| !s.is_empty())
                                            .unwrap_or_else(|| "1".to_owned());
                                        lyrics_by_part.entry(part_id.clone()).or_default().push(
                                            LyricSyllable {
                                                measure_idx,
                                                beat_thousandths,
                                                order: global_order,
                                                verse_num,
                                                text,
                                                syllabic,
                                                rehearsal: note_rehearsal.take(),
                                                new_line_before: note_new_line,
                                            },
                                        );
                                        global_order += 1;
                                    }
                                }
                            }

                            if !is_chord_tone && !is_grace {
                                prev_note_pos = cursor_pos;
                                if let Some(dur) = child_i64(elem, "duration") {
                                    cursor_pos = cursor_pos.saturating_add(dur);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        for (_, list) in lyrics_by_part {
            if !list.is_empty() {
                part_lyrics.push(list);
            }
        }
    }

    // Choose the primary vocal part (the part with the most lyric syllables).
    let Some(vocal_syllables) = part_lyrics.into_iter().max_by_key(|v| v.len()) else {
        return Err(MusicXmlError::NoLyricsFound);
    };

    all_harmonies.sort_by_key(|h| (h.measure_idx, h.beat_thousandths, h.order));

    // Split vocal syllables into rehearsal blocks, and within each block separate by verse number (`1`, `2`, ...).
    let sections = build_sections_from_syllables(
        &vocal_syllables,
        &all_harmonies,
        has_any_system_breaks,
    );
    if sections.is_empty() {
        return Err(MusicXmlError::NoLyricsFound);
    }

    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    musical.default_arrangement = sections.iter().map(|s| s.id.clone()).collect();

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

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle,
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
        custom_fields: None,
        technical: Technical::default(),
    })
}

fn build_sections_from_syllables(
    syllables: &[LyricSyllable],
    harmonies: &[HarmonyEvent],
    has_system_breaks: bool,
) -> Vec<Section> {
    struct RehearsalBlock<'a> {
        rehearsal_label: Option<String>,
        syllables: Vec<&'a LyricSyllable>,
    }

    let mut blocks: Vec<RehearsalBlock<'_>> = Vec::new();
    let mut current = RehearsalBlock {
        rehearsal_label: None,
        syllables: Vec::new(),
    };

    for syl in syllables {
        if let Some(ref reh) = syl.rehearsal {
            if !current.syllables.is_empty() {
                blocks.push(current);
                current = RehearsalBlock {
                    rehearsal_label: Some(reh.clone()),
                    syllables: Vec::new(),
                };
            } else if current.rehearsal_label.is_none() {
                current.rehearsal_label = Some(reh.clone());
            }
        }
        current.syllables.push(syl);
    }
    if !current.syllables.is_empty() {
        blocks.push(current);
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for block in blocks {
        // Group syllables in this rehearsal block by `verse_num` (preserving numeric order: "1", "2", "3").
        let mut by_verse: BTreeMap<(usize, String), Vec<&LyricSyllable>> = BTreeMap::new();
        for &syl in &block.syllables {
            let numeric_rank = syl.verse_num.parse::<usize>().unwrap_or(usize::MAX);
            by_verse
                .entry((numeric_rank, syl.verse_num.clone()))
                .or_default()
                .push(syl);
        }

        let verse_count = by_verse.len();
        for ((_, verse_num), mut verse_syllables) in by_verse {
            verse_syllables.sort_by_key(|s| (s.measure_idx, s.beat_thousandths, s.order));
            let chordpro = render_syllables_with_chords(
                &verse_syllables,
                harmonies,
                has_system_breaks,
            );
            if chordpro.is_empty() {
                continue;
            }

            let (sec_type, label) = if let Some(ref reh) = block.rehearsal_label {
                let (t, base_label) = classify_rehearsal_mark(reh);
                if verse_count > 1 && t == "verse" {
                    (t, format!("Verse {verse_num}"))
                } else {
                    (t, base_label)
                }
            } else if verse_count > 1 {
                ("verse".to_owned(), format!("Verse {verse_num}"))
            } else {
                let next_v = type_counters.get("v").copied().unwrap_or(0) + 1;
                ("verse".to_owned(), format!("Verse {next_v}"))
            };

            let id = next_section_id(&sec_type, &mut type_counters);
            sections.push(Section {
                id,
                section_type: sec_type,
                label,
                chordpro,
            });
        }
    }

    sections
}

fn render_syllables_with_chords(
    syllables: &[&LyricSyllable],
    harmonies: &[HarmonyEvent],
    has_system_breaks: bool,
) -> String {
    if syllables.is_empty() {
        return String::new();
    }

    let min_measure = syllables[0].measure_idx;
    let max_measure = syllables.last().map(|s| s.measure_idx).unwrap_or(min_measure);

    // Filter harmonies relevant to this block's measure range.
    let block_harmonies: Vec<&HarmonyEvent> = harmonies
        .iter()
        .filter(|h| h.measure_idx >= min_measure && h.measure_idx <= max_measure)
        .collect();

    let mut out = String::new();
    let mut harm_idx = 0usize;
    let mut last_emitted_chord: Option<&str> = None;
    let mut line_start_measure = min_measure;

    for (idx, syl) in syllables.iter().enumerate() {
        let should_break = if has_system_breaks {
            idx > 0 && syl.new_line_before
        } else {
            idx > 0
                && syl.measure_idx >= line_start_measure + MEASURES_PER_LINE_FALLBACK
                && !matches!(syl.syllabic.as_str(), "middle" | "end")
        };

        if should_break {
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            line_start_measure = syl.measure_idx;
        }

        // Emit any harmony chords at or before this syllable's `(measure_idx, beat_thousandths)`.
        while harm_idx < block_harmonies.len() {
            let h = block_harmonies[harm_idx];
            if (h.measure_idx, h.beat_thousandths) <= (syl.measure_idx, syl.beat_thousandths) {
                if last_emitted_chord != Some(h.chord.as_str()) {
                    out.push('[');
                    out.push_str(&h.chord);
                    out.push(']');
                    last_emitted_chord = Some(h.chord.as_str());
                }
                harm_idx += 1;
            } else {
                break;
            }
        }

        out.push_str(&syl.text);

        // Append word-separating space after `single` or `end` syllables (not after `begin`/`middle`).
        if matches!(syl.syllabic.as_str(), "single" | "end" | "") {
            out.push(' ');
        }
    }

    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_lyric_element(lyric_node: Node<'_, '_>) -> Option<(String, String)> {
    let mut text = String::new();
    for child in lyric_node.children().filter(Node::is_element) {
        let name = child.tag_name().name().to_ascii_lowercase();
        if name == "text" {
            text.push_str(&collect_element_text(child));
        } else if name == "elision" {
            text.push(' ');
        }
    }
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return None;
    }
    let syllabic = child_text_trimmed(lyric_node, "syllabic")
        .unwrap_or_else(|| "single".to_owned())
        .to_ascii_lowercase();
    Some((cleaned.to_owned(), syllabic))
}

fn extract_musical_attributes(attr_node: Node<'_, '_>, musical: &mut Musical) {
    if musical.original_key.is_empty() {
        if let Some(key_node) = child_by_name_ci(attr_node, "key") {
            if let Some(fifths) = child_i64(key_node, "fifths") {
                let mode = child_text_trimmed(key_node, "mode")
                    .unwrap_or_else(|| "major".to_owned())
                    .to_ascii_lowercase();
                let minor = mode == "minor";
                if let Some(name) = fifths_to_key_name(fifths as i8, minor) {
                    musical.original_key = name.to_owned();
                }
            }
        }
    }

    if musical.time_signature.is_empty() {
        if let Some(time_node) = child_by_name_ci(attr_node, "time") {
            if let (Some(beats), Some(beat_type)) = (
                child_text_trimmed(time_node, "beats"),
                child_text_trimmed(time_node, "beat-type"),
            ) {
                musical.time_signature = format!("{beats}/{beat_type}");
            }
        }
    }
}

fn extract_direction_info(
    dir_node: Node<'_, '_>,
    musical: &mut Musical,
    pending_rehearsal: &mut Option<String>,
) {
    if let Some(sound) = child_by_name_ci(dir_node, "sound") {
        extract_sound_tempo(sound, musical);
    }

    for dt in dir_node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("direction-type"))
    {
        if let Some(reh) = child_text_trimmed(dt, "rehearsal") {
            *pending_rehearsal = Some(reh);
        }
        if musical.bpm.is_empty() {
            if let Some(metro) = child_by_name_ci(dt, "metronome") {
                if let Some(pm) = child_text_trimmed(metro, "per-minute") {
                    let digits: String = pm.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if !digits.is_empty() {
                        musical.bpm = digits;
                    }
                }
            }
        }
    }
}

fn extract_sound_tempo(sound_node: Node<'_, '_>, musical: &mut Musical) {
    if !musical.bpm.is_empty() {
        return;
    }
    if let Some(tempo_raw) = sound_node.attribute("tempo") {
        if let Ok(val) = tempo_raw.trim().parse::<f64>() {
            let rounded = val.round() as u32;
            if (20..=300).contains(&rounded) {
                musical.bpm = rounded.to_string();
            }
        }
    }
}

/// Decodes a MusicXML `<harmony>` element into a ChordPro symbol (e.g. `D/F#`, `Em7`, `Csus4`).
fn decode_musicxml_harmony(harmony_node: Node<'_, '_>) -> Option<String> {
    let root_node = child_by_name_ci(harmony_node, "root")?;
    let root_step = child_text_trimmed(root_node, "root-step")?;
    let root_alter = child_i64(root_node, "root-alter").unwrap_or(0);
    let root = format!("{root_step}{}", alter_suffix(root_alter));

    let kind_node = child_by_name_ci(harmony_node, "kind");
    let kind_text_attr = kind_node
        .and_then(|k| k.attribute("text"))
        .map(str::trim);
    let kind_val = kind_node
        .map(collect_element_text)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();

    if kind_val == "none" {
        return Some("N.C.".to_owned());
    }

    let quality = if let Some(explicit) = kind_text_attr {
        explicit.to_owned()
    } else {
        let mut q = map_musicxml_kind(&kind_val).to_owned();
        // Append explicit `<degree>` alterations/additions when `kind@text` is not specified.
        for deg in harmony_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("degree"))
        {
            let deg_val = child_text_trimmed(deg, "degree-value").unwrap_or_default();
            let deg_alter = child_i64(deg, "degree-alter").unwrap_or(0);
            let deg_type = child_text_trimmed(deg, "degree-type")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if deg_val.is_empty() {
                continue;
            }
            match deg_type.as_str() {
                "add" => {
                    q.push_str("add");
                    q.push_str(alter_suffix(deg_alter));
                    q.push_str(&deg_val);
                }
                "alter" => {
                    q.push_str(alter_suffix(deg_alter));
                    q.push_str(&deg_val);
                }
                _ => {}
            }
        }
        q
    };

    let mut symbol = format!("{root}{quality}");
    if let Some(bass_node) = child_by_name_ci(harmony_node, "bass") {
        if let Some(bass_step) = child_text_trimmed(bass_node, "bass-step") {
            let bass_alter = child_i64(bass_node, "bass-alter").unwrap_or(0);
            symbol.push('/');
            symbol.push_str(&bass_step);
            symbol.push_str(alter_suffix(bass_alter));
        }
    }

    Some(symbol)
}

fn alter_suffix(alter: i64) -> &'static str {
    match alter {
        -2 => "bb",
        -1 => "b",
        1 => "#",
        2 => "##",
        _ => "",
    }
}

fn map_musicxml_kind(kind: &str) -> &'static str {
    match kind {
        "" | "major" => "",
        "minor" => "m",
        "augmented" => "aug",
        "diminished" => "dim",
        "dominant" => "7",
        "major-seventh" => "maj7",
        "minor-seventh" => "m7",
        "diminished-seventh" => "dim7",
        "augmented-seventh" => "aug7",
        "half-diminished" => "m7b5",
        "major-minor" => "mMaj7",
        "major-sixth" => "6",
        "minor-sixth" => "m6",
        "dominant-ninth" => "9",
        "major-ninth" => "maj9",
        "minor-ninth" => "m9",
        "dominant-11th" => "11",
        "major-11th" => "maj11",
        "minor-11th" => "m11",
        "dominant-13th" => "13",
        "major-13th" => "maj13",
        "minor-13th" => "m13",
        "suspended-second" => "sus2",
        "suspended-fourth" => "sus4",
        "power" => "5",
        _ => "",
    }
}

fn fifths_to_key_name(fifths: i8, minor: bool) -> Option<&'static str> {
    match (fifths, minor) {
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

fn classify_rehearsal_mark(raw: &str) -> (String, String) {
    let normalized = raw.trim().to_ascii_lowercase();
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
                return (sec_type.to_owned(), label);
            }
        }
    }
    ("verse".to_owned(), raw.trim().to_owned())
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
        _ => "s",
    };
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    format!("{prefix}{count}")
}

fn child_by_name_ci<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name().eq_ignore_ascii_case(name))
}

fn child_text_trimmed(node: Node<'_, '_>, name: &str) -> Option<String> {
    let child = child_by_name_ci(node, name)?;
    let text = collect_element_text(child);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn child_i64(node: Node<'_, '_>, name: &str) -> Option<i64> {
    child_text_trimmed(node, name)?.parse::<i64>().ok()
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
        .filter(|(base, ext)| !base.is_empty() && ext.len() <= 10)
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
    fn imports_musicxml_score_partwise_with_harmony_chords_multiverse_lyrics_and_rehearsals() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <work>
    <work-title>Valley Dawn</work-title>
  </work>
  <identification>
    <creator type="composer">Alex Sample</creator>
    <creator type="lyricist">Clara Demo</creator>
    <rights>© 2026 Synthetic Music Press</rights>
  </identification>
  <part-list>
    <score-part id="P1"><part-name>Voice</part-name></score-part>
  </part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <key><fifths>1</fifths><mode>major</mode></key>
        <time><beats>3</beats><beat-type>4</beat-type></time>
      </attributes>
      <direction>
        <direction-type><rehearsal>Verse</rehearsal></direction-type>
        <sound tempo="96"/>
      </direction>
      <harmony>
        <root><root-step>G</root-step></root>
        <kind>major</kind>
      </harmony>
      <note>
        <duration>2</duration>
        <lyric number="1"><syllabic>begin</syllabic><text>Mor</text></lyric>
        <lyric number="2"><syllabic>begin</syllabic><text>Ev</text></lyric>
      </note>
      <note>
        <duration>2</duration>
        <lyric number="1"><syllabic>end</syllabic><text>ning</text></lyric>
        <lyric number="2"><syllabic>middle</syllabic><text>e</text></lyric>
      </note>
      <harmony>
        <root><root-step>D</root-step></root>
        <kind>major</kind>
        <bass><bass-step>F</bass-step><bass-alter>1</bass-alter></bass>
      </harmony>
      <note>
        <duration>2</duration>
        <lyric number="1"><syllabic>single</syllabic><text>light</text></lyric>
        <lyric number="2"><syllabic>end</syllabic><text>ning</text></lyric>
      </note>
    </measure>
    <measure number="2">
      <print new-system="yes"/>
      <harmony>
        <root><root-step>E</root-step></root>
        <kind>minor-seventh</kind>
      </harmony>
      <note>
        <duration>4</duration>
        <lyric number="1"><syllabic>single</syllabic><text>wakes</text></lyric>
        <lyric number="2"><syllabic>single</syllabic><text>stars</text></lyric>
      </note>
      <note>
        <duration>2</duration>
        <lyric number="1"><syllabic>single</syllabic><text>all</text></lyric>
        <lyric number="2"><syllabic>single</syllabic><text>shine</text></lyric>
      </note>
    </measure>
    <measure number="3">
      <direction>
        <direction-type><rehearsal>Chorus</rehearsal></direction-type>
      </direction>
      <harmony>
        <root><root-step>C</root-step></root>
        <kind>major</kind>
        <degree><degree-value>9</degree-value><degree-type>add</degree-type></degree>
      </harmony>
      <note>
        <duration>3</duration>
        <lyric number="1"><syllabic>single</syllabic><text>Sing</text></lyric>
      </note>
      <note>
        <duration>3</duration>
        <lyric number="1"><syllabic>single</syllabic><text>aloud</text></lyric>
      </note>
    </measure>
  </part>
</score-partwise>"#;

        let songs = import_bytes(xml.as_bytes(), "valley_dawn.musicxml").expect("parse MusicXML");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Valley Dawn");
        assert_eq!(song.musical.original_key, "G");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(song.musical.bpm, "96");
        assert_eq!(song.metadata.copyright, "2026 Synthetic Music Press");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "composer" && c.name == "Alex Sample"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "lyricist" && c.name == "Clara Demo"));

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(sections[0].label, "Verse 1");
        assert_eq!(sections[0].chordpro, "[G]Morning [D/F#]light\n[Em7]wakes all");

        assert_eq!(sections[1].id, "v2");
        assert_eq!(sections[1].label, "Verse 2");
        assert_eq!(sections[1].chordpro, "[G]Eve[D/F#]ning\n[Em7]stars shine");

        assert_eq!(sections[2].id, "c1");
        assert_eq!(sections[2].section_type, "chorus");
        assert_eq!(sections[2].chordpro, "[Cadd9]Sing aloud");
    }

    #[test]
    fn rejects_non_musicxml_and_instrumental_scores_without_lyrics() {
        assert!(matches!(
            import_bytes(b"<song><title>OpenSong</title></song>", "song.xml"),
            Err(MusicXmlError::NotMusicXml)
        ));

        let instrumental = r#"<?xml version="1.0"?>
<score-partwise version="3.1">
  <part id="P1"><measure number="1"><note><duration>4</duration></note></measure></part>
</score-partwise>"#;
        assert!(matches!(
            import_bytes(instrumental.as_bytes(), "etude.musicxml"),
            Err(MusicXmlError::NoLyricsFound)
        ));
    }
}
